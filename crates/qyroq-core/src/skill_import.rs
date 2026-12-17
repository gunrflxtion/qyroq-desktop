//! Fetch a skill (SKILL.md) from a URL — usually GitHub — and add it to
//! this agent's own skills. The desktop UI file import shares the name
//! helpers in this module.
//!
//! A skill is markdown text. The agent tool (`skill.add`) fetches it from
//! a link the user pastes in chat; the Agent Setting panel imports it from
//! a local file instead. Either way the skill belongs to one agent only.

use crate::Result;
use std::path::Path;

/// Max bytes fetched for one skill. Skills are markdown; the system prompt
/// only keeps 16 KiB of each skill, storage keeps the full text.
pub const MAX_SKILL_BYTES: usize = 128 * 1024;

/// Candidate raw URLs to try, in order, for a user-supplied link.
///
/// GitHub links are rewritten to raw.githubusercontent.com: a file link
/// (`.../blob/<branch>/<path>`) maps straight across, a folder link
/// (`.../tree/<branch>/<path>`) tries `<path>/SKILL.md`, and a repo link
/// tries `SKILL.md` at the repo root on `main`, then `master`. Any other
/// https link is fetched directly (for example a raw .md URL or a gist).
/// The branch/path split is deliberately naive: everything after `blob/`
/// or `tree/` goes verbatim into the raw URL, so branches containing
/// slashes still produce the right address.
pub fn candidates(url: &str) -> Result<Vec<String>> {
    let parsed = reqwest::Url::parse(url)
        .map_err(|_| "The skill link must be a valid http(s) URL".to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("The skill link must start with http:// or https://".into());
    }
    let host = parsed.host_str().unwrap_or("");
    let segments: Vec<&str> = parsed
        .path_segments()
        .map(|s| s.filter(|seg| !seg.is_empty()).collect())
        .unwrap_or_default();
    if host == "raw.githubusercontent.com" {
        return Ok(vec![url.to_string()]);
    }
    if host == "github.com" && segments.len() >= 2 {
        let (owner, repo) = (segments[0], segments[1].trim_end_matches(".git"));
        if segments.len() == 2 {
            return Ok(vec![
                format!("https://raw.githubusercontent.com/{owner}/{repo}/main/SKILL.md"),
                format!("https://raw.githubusercontent.com/{owner}/{repo}/master/SKILL.md"),
            ]);
        }
        match segments[2] {
            "blob" if segments.len() >= 4 => {
                let rest = segments[3..].join("/");
                return Ok(vec![format!(
                    "https://raw.githubusercontent.com/{owner}/{repo}/{rest}"
                )]);
            }
            "tree" if segments.len() >= 3 => {
                let rest = segments[3..].join("/");
                let file = if rest.is_empty() {
                    "SKILL.md".to_string()
                } else {
                    format!("{rest}/SKILL.md")
                };
                return Ok(vec![format!(
                    "https://raw.githubusercontent.com/{owner}/{repo}/{file}"
                )]);
            }
            _ => {}
        }
    }
    Ok(vec![url.to_string()])
}

/// Derive the skill name: an explicit name wins, otherwise from the link.
///
/// For a `SKILL.md` link the name is the folder holding it (or the repo
/// name when it sits at the repo root); for another `.md` file it is the
/// file stem; for a repo or folder link it is the last path segment.
pub fn derive_name(url: &str, explicit: Option<&str>) -> Result<String> {
    if let Some(name) = explicit {
        let name = slugify(name);
        if crate::agent_files::valid_skill_name(&name) {
            return Ok(name);
        }
        return Err(format!("Invalid skill name: {name}").into());
    }
    let parsed = reqwest::Url::parse(url)
        .map_err(|_| "The skill link must be a valid http(s) URL".to_string())?;
    let host = parsed.host_str().unwrap_or("");
    let segments: Vec<&str> = parsed
        .path_segments()
        .map(|s| s.filter(|seg| !seg.is_empty()).collect())
        .unwrap_or_default();
    let mut name = String::new();
    if host == "github.com" && segments.len() >= 2 {
        let repo = segments[1].trim_end_matches(".git");
        if segments.len() == 2 {
            name = repo.to_string();
        } else if segments[2] == "blob" && segments.len() >= 4 {
            name = skill_dir_name(&segments[3..], repo);
        } else if segments[2] == "tree" && segments.len() >= 3 {
            let path = &segments[3..];
            name = if path.is_empty() {
                repo.to_string()
            } else {
                path[path.len() - 1].to_string()
            };
        } else if let Some(last) = segments.last() {
            name = file_stem(last);
        }
    } else if host == "raw.githubusercontent.com" && segments.len() >= 2 {
        let repo = segments[1];
        let path = if segments.len() > 3 {
            &segments[3..]
        } else {
            &[]
        };
        name = skill_dir_name(path, repo);
    } else if let Some(last) = segments.last() {
        name = file_stem(last);
    }
    let name = slugify(&name);
    if crate::agent_files::valid_skill_name(&name) {
        Ok(name)
    } else {
        Err("Could not derive a skill name from that link; pass one explicitly with the name argument.".into())
    }
}

/// Directory holding SKILL.md: the last path segment before it, or the
/// repo name when SKILL.md sits at the repo root. `path` includes the
/// branch as its first element (blob/raw URLs), so a two-element path
/// `[branch, SKILL.md]` means repo root.
fn skill_dir_name(path: &[&str], repo: &str) -> String {
    if path.len() <= 2
        && path
            .last()
            .is_some_and(|name| name.eq_ignore_ascii_case("SKILL.md"))
    {
        repo.to_string()
    } else if path.len() >= 3 && path[path.len() - 1].eq_ignore_ascii_case("SKILL.md") {
        path[path.len() - 2].to_string()
    } else if let Some(last) = path.last() {
        file_stem(last)
    } else {
        repo.to_string()
    }
}

fn file_stem(file: &str) -> String {
    let base = file.rsplit('/').next().unwrap_or(file);
    match base.rfind('.') {
        Some(0) => base.to_string(),
        Some(i) => base[..i].to_string(),
        None => base.to_string(),
    }
}

/// Slugify to a valid skill name: lowercase `[a-z0-9-_]`, max 64 chars.
pub fn slugify(name: &str) -> String {
    let mut out = String::new();
    let mut last_dash = true; // avoid a leading dash
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if (ch == '-' || ch == '_') && !last_dash {
            out.push(ch);
            last_dash = true;
        } else if !last_dash {
            out.push('-');
            last_dash = true;
        }
        if out.len() >= 64 {
            break;
        }
    }
    while out.ends_with('-') || out.ends_with('_') {
        out.pop();
    }
    out
}

/// Name for a skill imported from a local file: a file called SKILL.md
/// takes its parent directory name, other files take their stem.
pub fn name_from_path(path: &Path) -> Option<String> {
    let file = path.file_name()?.to_str()?;
    let base = if file.eq_ignore_ascii_case("SKILL.md") {
        path.parent()?.file_name()?.to_str()?.to_string()
    } else {
        file_stem(file)
    };
    let name = slugify(&base);
    if crate::agent_files::valid_skill_name(&name) {
        Some(name)
    } else {
        None
    }
}

/// Fetch the skill text from a link, trying the candidate raw URLs in
/// order. Returns the source URL actually used and the markdown content.
pub async fn fetch(url: &str) -> Result<(String, String)> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .user_agent("Qyroq/0.3.33 (skill import)")
        .build()?;
    let mut last_error = String::from("no candidate URL");
    for candidate in candidates(url)? {
        match fetch_one(&client, &candidate).await {
            Ok(content) => return Ok((candidate, content)),
            Err(error) => last_error = error.to_string(),
        }
    }
    Err(format!("Could not fetch a skill from {url}: {last_error}").into())
}

async fn fetch_one(client: &reqwest::Client, url: &str) -> Result<String> {
    let mut response = client.get(url).send().await?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("HTTP {status}").into());
    }
    let mut body: Vec<u8> = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if body.len() + chunk.len() > MAX_SKILL_BYTES {
            return Err(format!("Skill exceeds {} KiB", MAX_SKILL_BYTES / 1024).into());
        }
        body.extend_from_slice(&chunk);
    }
    let text =
        String::from_utf8(body).map_err(|_| "The link did not return UTF-8 text".to_string())?;
    if text.trim().is_empty() {
        return Err("The link returned an empty file".into());
    }
    let head = text.trim_start();
    if head.starts_with("<!DOCTYPE") || head.starts_with("<html") {
        return Err("The link returned a web page, not a markdown skill file".into());
    }
    Ok(text)
}

pub(crate) fn github_repo(input: &str) -> Option<String> {
    let path = input
        .strip_prefix("https://github.com/")?
        .trim_end_matches('/');
    let (owner, repo) = path.split_once('/')?;
    let repo = repo.strip_suffix(".git").unwrap_or(repo);
    if [owner, repo].iter().any(|s| {
        s.is_empty()
            || s.len() > 100
            || matches!(*s, "." | "..")
            || !s
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    }) {
        return None;
    }
    Some(format!("{owner}/{repo}"))
}
pub(crate) async fn repository_skills(
    repo: &str,
) -> Result<std::collections::BTreeMap<String, String>> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(30))
        .user_agent("Qyroq")
        .build()?;
    let mut response = client
        .get(format!("https://codeload.github.com/{repo}/zip/HEAD"))
        .send()
        .await?
        .error_for_status()?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if bytes.len() + chunk.len() > 24 * 1024 * 1024 {
            return Err("Repository exceeds 24 MiB. Attach a ZIP of selected skills.".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    tokio::task::spawn_blocking(move || crate::attachments::skills(std::io::Cursor::new(bytes)))
        .await?
}
pub fn install(
    store: &crate::store::Store,
    session: i64,
    skills: std::collections::BTreeMap<String, String>,
) -> Result<String> {
    if session <= 0 {
        return Err("Select an agent before importing skills.".into());
    }
    let tx = store.0.unchecked_transaction()?;
    let existing = crate::agent_files::list_skills(store, session)?;
    let mut added = vec![];
    for (name, content) in &skills {
        if !existing.contains(name) {
            crate::agent_files::save_skill(store, session, name, content)?;
            added.push(name.as_str());
        }
    }
    tx.commit()?;
    Ok(format!(
        "Skills added: {}. Already installed: {}. Agent Setting → Skills. {}",
        added.len(),
        skills.len() - added.len(),
        added.join(", ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn github_repo_scope() {
        assert_eq!(
            github_repo("https://github.com/addyosmani/agent-skills/").as_deref(),
            Some("addyosmani/agent-skills")
        );
        for bad in [
            "https://github.com.evil/site/user",
            "https://github.com/o/..",
            "https://github.com/o/r/blob/main/file",
            "https://github.com/o/r?other",
        ] {
            assert!(github_repo(bad).is_none());
        }
    }
    #[test]
    fn candidates_github_blob() {
        assert_eq!(
            candidates("https://github.com/anthropics/skills/blob/main/skills/pdf/SKILL.md")
                .unwrap(),
            vec!["https://raw.githubusercontent.com/anthropics/skills/main/skills/pdf/SKILL.md"]
        );
    }

    #[test]
    fn candidates_github_repo_tries_main_then_master() {
        assert_eq!(
            candidates("https://github.com/owner/repo").unwrap(),
            vec![
                "https://raw.githubusercontent.com/owner/repo/main/SKILL.md",
                "https://raw.githubusercontent.com/owner/repo/master/SKILL.md",
            ]
        );
    }

    #[test]
    fn candidates_github_tree_folder() {
        assert_eq!(
            candidates("https://github.com/owner/repo/tree/main/skills/my-skill").unwrap(),
            vec!["https://raw.githubusercontent.com/owner/repo/main/skills/my-skill/SKILL.md"]
        );
    }

    #[test]
    fn candidates_raw_and_direct_passthrough() {
        assert_eq!(
            candidates("https://raw.githubusercontent.com/o/r/main/SKILL.md").unwrap(),
            vec!["https://raw.githubusercontent.com/o/r/main/SKILL.md"]
        );
        assert_eq!(
            candidates("https://example.com/skills/notes.md").unwrap(),
            vec!["https://example.com/skills/notes.md"]
        );
    }

    #[test]
    fn candidates_rejects_non_http() {
        assert!(candidates("ftp://example.com/SKILL.md").is_err());
        assert!(candidates("not a url").is_err());
    }

    #[test]
    fn derive_name_from_links() {
        assert_eq!(
            derive_name(
                "https://github.com/anthropics/skills/blob/main/skills/pdf/SKILL.md",
                None
            )
            .unwrap(),
            "pdf"
        );
        assert_eq!(
            derive_name("https://github.com/owner/my-cool-repo", None).unwrap(),
            "my-cool-repo"
        );
        assert_eq!(
            derive_name("https://github.com/owner/repo/blob/main/SKILL.md", None).unwrap(),
            "repo"
        );
        assert_eq!(
            derive_name("https://example.com/skills/Deep-Research.md", None).unwrap(),
            "deep-research"
        );
        assert_eq!(
            derive_name("https://github.com/owner/repo", Some("My Skill!")).unwrap(),
            "my-skill"
        );
    }

    #[test]
    fn slugify_cases() {
        assert_eq!(slugify("Hello World"), "hello-world");
        assert_eq!(slugify("  spaced__out--name  "), "spaced_out-name");
        assert_eq!(slugify("UPPER_snake"), "upper_snake");
        assert_eq!(slugify("!!!"), "");
        assert_eq!(slugify("a".repeat(100).as_str()).len(), 64);
    }

    #[test]
    fn name_from_path_cases() {
        assert_eq!(
            name_from_path(Path::new("/tmp/skills/pdf/SKILL.md")).unwrap(),
            "pdf"
        );
        assert_eq!(
            name_from_path(Path::new("/home/user/Deep-Research.md")).unwrap(),
            "deep-research"
        );
        assert_eq!(name_from_path(Path::new("/tmp/!!!.md")), None);
    }
}
