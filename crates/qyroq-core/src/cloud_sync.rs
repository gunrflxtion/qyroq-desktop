use crate::{Message, Result, persistence::digest, store::Store};
use base64::{Engine, engine::general_purpose::STANDARD};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::Path,
    time::Duration,
};

const MAX_BYTES: usize = 750 * 1024;
const SETTINGS: &[&str] = &[
    "theme",
    "ui:left",
    "ui:right",
    "ui:window_transparency",
    "native:level",
];
const PROFILES: &str = "native:profiles";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    version: u32,
    settings: BTreeMap<String, String>,
    profiles: Vec<Profile>,
    chats: Vec<Chat>,
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    id: u64,
    service: String,
    endpoint: String,
    #[serde(default)]
    endpoints: Vec<String>,
    model: String,
    models: Vec<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Chat {
    key: String,
    title: String,
    profile: Option<u64>,
    messages: Vec<Message>,
}

#[derive(Default, Deserialize, Serialize)]
struct Stamp {
    sha: String,
    local_hash: String,
}

fn verify(snapshot: &Snapshot) -> Result<()> {
    if snapshot.version != 1
        || snapshot
            .settings
            .iter()
            .any(|(key, value)| !SETTINGS.contains(&key.as_str()) || value.len() > 64)
    {
        return Err("Unsupported Qyroq sync data.".into());
    }
    let mut ids = HashSet::new();
    for profile in &snapshot.profiles {
        if profile.id == 0
            || profile.id > i64::MAX as u64
            || !ids.insert(profile.id)
            || !matches!(
                profile.service.as_str(),
                "OpenAi" | "Anthropic" | "Gemini" | "Custom" | "Ollama" | "Subq"
            )
        {
            return Err("Invalid provider in sync data.".into());
        }
        for endpoint in std::iter::once(&profile.endpoint).chain(&profile.endpoints) {
            let url = reqwest::Url::parse(endpoint)?;
            if !matches!(url.scheme(), "http" | "https")
                || url.query().is_some()
                || !url.username().is_empty()
                || url.password().is_some()
                || url.fragment().is_some()
            {
                return Err("Provider URLs that contain query parameters or credentials are excluded from sync.".into());
            }
        }
    }
    let mut keys = HashSet::new();
    for chat in &snapshot.chats {
        if chat.key.len() != 36
            || !chat.key.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-')
            || !keys.insert(chat.key.as_str())
            || chat.title.len() > 1024
            || chat
                .messages
                .iter()
                .any(|message| !matches!(message.role.as_str(), "user" | "assistant"))
        {
            return Err("Invalid chat in sync data.".into());
        }
    }
    Ok(())
}

fn snapshot(store: &Store) -> Result<Vec<u8>> {
    let tx = store.0.unchecked_transaction()?;
    let mut settings = BTreeMap::new();
    for key in SETTINGS {
        let value = store.setting(key, "")?;
        if !value.is_empty() {
            settings.insert((*key).into(), value);
        }
    }
    let profiles = serde_json::from_str(&store.setting(PROFILES, "[]")?)?;
    let mut chats = Vec::new();
    for session in store.sessions()? {
        let messages = store.messages(session.id)?;
        if messages.is_empty() {
            continue;
        }
        let setting = format!("sync:chat:{}", session.id);
        let mut key = store.setting(&setting, "")?;
        if key.is_empty() {
            #[cfg(windows)]
            {
                key = store
                    .0
                    .query_row("SELECT lower(hex(randomblob(4))||'-'||hex(randomblob(2))||'-'||hex(randomblob(2))||'-'||hex(randomblob(2))||'-'||hex(randomblob(6)))", [], |row| row.get(0))?;
            }
            #[cfg(unix)]
            {
                key = std::fs::read_to_string("/proc/sys/kernel/random/uuid")?
                    .trim()
                    .into();
            }
            store.set_setting(&setting, &key)?;
        }
        chats.push(Chat {
            key,
            title: session.title,
            profile: session.profile_id,
            messages,
        });
    }
    chats.sort_by(|left, right| left.key.cmp(&right.key));
    let snapshot = Snapshot {
        version: 1,
        settings,
        profiles,
        chats,
    };
    verify(&snapshot)?;
    let bytes = serde_json::to_vec(&snapshot)?;
    if bytes.len() > MAX_BYTES {
        return Err("The Qyroq sync snapshot exceeds 750 KiB.".into());
    }
    tx.commit()?;
    Ok(bytes)
}

fn merge(store: &Store, bytes: &[u8]) -> Result<()> {
    if bytes.len() > MAX_BYTES {
        return Err("The Qyroq sync snapshot exceeds 750 KiB.".into());
    }
    let snapshot: Snapshot = serde_json::from_slice(bytes)?;
    verify(&snapshot)?;
    let tx = store.0.unchecked_transaction()?;
    let mut profiles: Vec<Profile> = serde_json::from_str(&store.setting(PROFILES, "[]")?)?;
    let mut next_id = profiles.iter().map(|p| p.id).max().unwrap_or(0);
    let mut remap = HashMap::new();
    for mut profile in snapshot.profiles {
        let cloud_id = profile.id;
        if let Some(local) = profiles.iter().find(|local| {
            local.service == profile.service
                && local.endpoint == profile.endpoint
                && local.endpoints == profile.endpoints
                && local.model == profile.model
                && local.models == profile.models
        }) {
            remap.insert(cloud_id, local.id);
        } else {
            next_id = next_id
                .checked_add(1)
                .filter(|id| *id <= i64::MAX as u64)
                .ok_or("Provider IDs exhausted.")?;
            profile.id = next_id;
            remap.insert(cloud_id, next_id);
            profiles.push(profile);
        }
    }
    store.set_setting(PROFILES, &serde_json::to_string(&profiles)?)?;
    for (key, value) in snapshot.settings {
        store.set_setting(&key, &value)?;
    }
    for chat in snapshot.chats {
        let local: Option<i64> = tx.query_row(
            "SELECT s.id FROM sessions s JOIN settings k ON k.key='sync:chat:'||s.id WHERE k.value=?",
            [&chat.key], |row| row.get(0),
        ).optional()?;
        let id = match local {
            Some(id) => id,
            None => {
                let id = store.create_session()?;
                store.set_setting(&format!("sync:chat:{id}"), &chat.key)?;
                id
            }
        };
        let previous = store.messages(id)?;
        let compatible = previous
            .iter()
            .zip(&chat.messages)
            .all(|(a, b)| a.role == b.role && a.content == b.content);
        if !compatible {
            return Err(
                "The same chat changed on both computers. Sync paused to preserve both histories."
                    .into(),
            );
        }
        if previous.len() <= chat.messages.len() {
            store.rename_session(id, &chat.title)?;
            store.set_session_profile(
                id,
                chat.profile
                    .and_then(|profile| remap.get(&profile).copied()),
            )?;
            for message in chat.messages.iter().skip(previous.len()) {
                tx.execute(
                    "INSERT INTO messages(session_id,role,content) VALUES (?,?,?)",
                    params![id, message.role, message.content],
                )?;
            }
        }
    }
    tx.commit()?;
    Ok(())
}

pub fn repository(value: &str) -> Result<String> {
    let value = value.trim();
    let (owner, repo) = value
        .split_once('/')
        .ok_or("Enter a GitHub repository as owner/name.")?;
    let valid = |part: &str| {
        !part.is_empty()
            && part.len() <= 100
            && !matches!(part, "." | "..")
            && part
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
    };
    if !valid(owner) || !valid(repo) {
        return Err("Enter a GitHub repository as owner/name.".into());
    }
    Ok(value.to_ascii_lowercase())
}

struct Github {
    client: reqwest::Client,
    token: String,
    repo: String,
}

impl Github {
    fn request(&self, method: reqwest::Method, suffix: &str) -> reqwest::RequestBuilder {
        self.client
            .request(
                method,
                format!("{}/{}", self.repo, suffix).trim_end_matches('/'),
            )
            .bearer_auth(&self.token)
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", "Qyroq-Desktop")
            .header("X-GitHub-Api-Version", "2022-11-28")
    }

    async fn read(&self) -> Result<Option<(String, Vec<u8>)>> {
        let response = self
            .request(reqwest::Method::GET, "contents/qyroq-sync.json")
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        let mut response = response.error_for_status()?;
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            if bytes.len() + chunk.len() > MAX_BYTES * 2 {
                return Err("GitHub sync response exceeds the size limit.".into());
            }
            bytes.extend_from_slice(&chunk);
        }
        let file: Value = serde_json::from_slice(&bytes)?;
        let sha = file["sha"].as_str().ok_or("Missing GitHub revision.")?;
        let content = file["content"]
            .as_str()
            .ok_or("Missing GitHub sync content.")?;
        let decoded = STANDARD.decode(content.split_ascii_whitespace().collect::<String>())?;
        if decoded.len() > MAX_BYTES {
            return Err("The Qyroq sync snapshot exceeds 750 KiB.".into());
        }
        Ok(Some((sha.to_owned(), decoded)))
    }

    async fn write(&self, bytes: &[u8], sha: &str) -> Result<String> {
        let mut body = json!({"message":"Update Qyroq snapshot","content":STANDARD.encode(bytes)});
        if !sha.is_empty() {
            body["sha"] = json!(sha);
        }
        let result: Value = self
            .request(reqwest::Method::PUT, "contents/qyroq-sync.json")
            .json(&body)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        Ok(result["content"]["sha"]
            .as_str()
            .ok_or("Missing GitHub revision.")?
            .to_owned())
    }
}

pub async fn sync(database: &Path, repo: &str, prefer_pull: bool) -> Result<String> {
    let repo = repository(repo)?;
    let github = Github {
        client: reqwest::Client::builder()
            .timeout(Duration::from_secs(25))
            .redirect(reqwest::redirect::Policy::none())
            .build()?,
        token: crate::hybrid::load_github_token()
            .await
            .map_err(|_| "Connect GitHub in Cloud Sync or Semi-Hybrid first.")?,
        repo: format!("https://api.github.com/repos/{repo}"),
    };
    sync_with(database, &repo, &github, prefer_pull).await
}

async fn sync_with(
    database: &Path,
    repo: &str,
    github: &Github,
    prefer_pull: bool,
) -> Result<String> {
    let metadata: Value = github
        .request(reqwest::Method::GET, "")
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    if metadata["private"].as_bool() != Some(true)
        || metadata["visibility"]
            .as_str()
            .is_some_and(|visibility| visibility != "private")
    {
        return Err("Choose a private GitHub repository.".into());
    }
    let remote = github.read().await?;
    let store = Store::open(database)?;
    let key = format!("sync:stamp:{repo}");
    let stamp: Stamp = serde_json::from_str(&store.setting(&key, "{}")?).unwrap_or_default();
    let local = snapshot(&store)?;
    let hash = digest(&local);
    let local_changed = hash != stamp.local_hash;
    let (sha, local_hash, status) = if let Some((sha, bytes)) = remote {
        if prefer_pull || stamp.sha.is_empty() || (sha != stamp.sha && !local_changed) {
            merge(&store, &bytes)?;
            // The next sync can publish any previously local-only chats or profiles.
            (sha, digest(&bytes), "Downloaded and merged GitHub data.")
        } else if sha != stamp.sha {
            return Err(
                "Both computers have changes. Use Pull & merge before syncing again.".into(),
            );
        } else if local_changed {
            (
                github.write(&local, &sha).await?,
                hash,
                "Uploaded to GitHub.",
            )
        } else {
            (sha, hash, "Already up to date.")
        }
    } else if prefer_pull || !stamp.sha.is_empty() {
        return Err("The GitHub repository has no Qyroq snapshot.".into());
    } else {
        (github.write(&local, "").await?, hash, "Uploaded to GitHub.")
    };
    store.set_setting(&key, &serde_json::to_string(&Stamp { sha, local_hash })?)?;
    Ok(status.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

    #[tokio::test]
    async fn github_round_trip_and_conflicts_preserve_local_data() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let mut cloud: Option<(String, String)> = None;
            let mut revision = 0;
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                let mut stream = BufReader::new(stream);
                let mut request = String::new();
                stream.read_line(&mut request).await.unwrap();
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    stream.read_line(&mut line).await.unwrap();
                    if line.trim().is_empty() {
                        break;
                    }
                    if let Some((name, value)) = line.split_once(':')
                        && name.eq_ignore_ascii_case("content-length")
                    {
                        length = value.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0; length];
                stream.read_exact(&mut body).await.unwrap();
                let (status, response) = if request.starts_with("GET /private ") {
                    ("200 OK", json!({"private":true,"visibility":"private"}))
                } else if request.starts_with("GET /public ") {
                    ("200 OK", json!({"private":false,"visibility":"public"}))
                } else if request.starts_with("GET /private/contents/") {
                    match &cloud {
                        Some((sha, content)) => ("200 OK", json!({"sha":sha,"content":content})),
                        None => ("404 Not Found", json!({})),
                    }
                } else {
                    assert!(request.starts_with("PUT /private/contents/"));
                    let body: Value = serde_json::from_slice(&body).unwrap();
                    assert_eq!(
                        body["sha"].as_str(),
                        cloud.as_ref().map(|(sha, _)| sha.as_str())
                    );
                    let encoded = body["content"].as_str().unwrap();
                    let decoded = STANDARD.decode(encoded).unwrap();
                    assert!(!String::from_utf8_lossy(&decoded).contains("local-secret"));
                    revision += 1;
                    let sha = revision.to_string();
                    cloud = Some((sha.clone(), encoded.into()));
                    ("200 OK", json!({"content":{"sha":sha}}))
                };
                let body = serde_json::to_vec(&response).unwrap();
                stream
                    .write_all(
                        format!(
                            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        )
                        .as_bytes(),
                    )
                    .await
                    .unwrap();
                stream.write_all(&body).await.unwrap();
            }
        });
        let root = std::env::temp_dir().join(format!(
            "qyroq-sync-{}-{}",
            std::process::id(),
            address.port()
        ));
        let path_a = root.join("first.db");
        let path_b = root.join("second.db");
        let a = Store::open(&path_a).unwrap();
        let b = Store::open(&path_b).unwrap();
        let chat = a.create_session().unwrap();
        a.rename_session(chat, "Portable chat").unwrap();
        a.set_setting("theme", "\"Dark\"").unwrap();
        a.set_setting("native:custom:api_key", "local-secret")
            .unwrap();
        a.set_setting(PROFILES, r#"[{"id":1,"service":"Custom","endpoint":"https://example.com/v1","endpoints":["https://example.com/v1"],"model":"chat","models":["chat"]}]"#).unwrap();
        a.set_session_profile(chat, Some(1)).unwrap();
        let add = |store: &Store, id: i64, message: &str| {
            store
                .0
                .execute(
                    "INSERT INTO messages(session_id,role,content) VALUES (?,'user',?)",
                    params![id, message],
                )
                .unwrap();
        };
        add(&a, chat, "Original");
        let mut github = Github {
            client: reqwest::Client::builder().no_proxy().build().unwrap(),
            token: "test".into(),
            repo: format!("http://{address}/public"),
        };
        assert!(
            sync_with(&path_a, "owner/public", &github, false)
                .await
                .unwrap_err()
                .to_string()
                .contains("private")
        );
        github.repo = format!("http://{address}/private");
        assert!(
            sync_with(&path_a, "owner/private", &github, false)
                .await
                .unwrap()
                .contains("Uploaded")
        );
        assert!(
            sync_with(&path_b, "owner/private", &github, false)
                .await
                .unwrap()
                .contains("merged")
        );
        let chats = b.sessions().unwrap();
        assert_eq!(chats.len(), 1);
        assert_eq!(chats[0].title, "Portable chat");
        assert_eq!(chats[0].profile_id, Some(1));
        assert_eq!(b.setting("theme", "").unwrap(), "\"Dark\"");
        assert_eq!(b.setting("native:custom:api_key", "").unwrap(), "");
        assert_eq!(
            sync_with(&path_b, "owner/private", &github, false)
                .await
                .unwrap(),
            "Already up to date."
        );
        add(&a, chat, "First computer");
        add(&b, chats[0].id, "Second computer");
        sync_with(&path_a, "owner/private", &github, false)
            .await
            .unwrap();
        assert!(
            sync_with(&path_b, "owner/private", &github, false)
                .await
                .is_err()
        );
        assert!(
            sync_with(&path_b, "owner/private", &github, true)
                .await
                .is_err()
        );
        assert_eq!(
            b.messages(chats[0].id).unwrap()[1].content,
            "Second computer"
        );
        server.abort();
        drop((a, b));
        std::fs::remove_dir_all(root).unwrap();
    }
}
