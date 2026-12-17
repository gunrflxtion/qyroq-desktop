use super::*;
use serde::Deserialize;

#[derive(Deserialize)]
struct Space {
    name: String,
    repository: String,
    state: String,
}

fn valid(part: &str) -> bool {
    !part.is_empty()
        && !part.starts_with('-')
        && !matches!(part, "." | "..")
        && part
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

async fn find(repo: &str, token: &Option<String>) -> Result<Option<Space>> {
    if !repo
        .split_once('/')
        .is_some_and(|(a, b)| valid(a) && valid(b))
    {
        return Err("Use owner/repository".into());
    }
    let out = gh_output(
        &[
            "codespace",
            "list",
            "--repo",
            repo,
            "--json",
            "name,repository,state",
        ],
        token,
    )
    .await?;
    let spaces: Vec<Space> = serde_json::from_str(&gh_stdout(out, "List Codespaces")?)?;
    let mut matching: Vec<_> = spaces
        .into_iter()
        .filter(|s| s.repository.eq_ignore_ascii_case(repo))
        .collect();
    if matching.iter().any(|s| !valid(&s.name)) {
        return Err("Invalid Codespace name".into());
    }
    matching.sort_by_key(|s| match s.state.as_str() {
        "Available" => 0,
        "Shutdown" => 1,
        _ => 2,
    });
    Ok(matching.into_iter().next())
}

pub async fn codespace_find(repo: &str, token: &Option<String>) -> Result<Option<String>> {
    Ok(find(repo, token).await?.map(|s| s.name))
}

/// Keep one remote workspace for this run. A pre-existing active workspace belongs to the user.
pub(crate) struct Lease {
    name: String,
    stop: bool,
    _lock: std::fs::File,
}
impl Lease {
    pub async fn acquire(target: &mut HybridTarget) -> Result<Self> {
        let repo = target
            .codespace_repo
            .as_deref()
            .ok_or("Missing Codespaces repository")?;
        ensure_ssh_key()?;
        use sha2::{Digest, Sha256};
        #[cfg(unix)]
        use std::os::unix::fs::OpenOptionsExt;
        let lock_name = format!(
            "codespace-{:x}.lock",
            Sha256::digest(repo.to_ascii_lowercase())
        );
        #[cfg(windows)]
        let lock = std::fs::File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(data_dir()?.join(&lock_name))?;
        #[cfg(unix)]
        let lock = std::fs::File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(data_dir()?.join(lock_name))?;
        lock.try_lock()
            .map_err(|_| "Another Qyroq task is using Codespaces")?;
        let token = load_github_token().await.ok();
        let selected = target.codespace.as_deref().unwrap_or_default();
        let (name, stop) = match find(repo, &token).await? {
            Some(s) if !selected.is_empty() && selected != s.name => {
                return Err("Codespace selection changed. Reconnect Hybrid.".into());
            }
            Some(s) if matches!(s.state.as_str(), "Available" | "Shutdown") => {
                (s.name, s.state == "Shutdown")
            }
            Some(s) => {
                return Err(format!("Codespace is {}. Wait before retrying.", s.state).into());
            }
            None if !selected.is_empty() => {
                return Err("Selected Codespace is missing. Reconnect Hybrid.".into());
            }
            None => {
                let path = format!("repos/{repo}/codespaces");
                let machine = format!("machine={CODESPACES_MACHINE}");
                let out = gh_output(
                    &[
                        "api",
                        "--method",
                        "POST",
                        &path,
                        "-f",
                        &machine,
                        "-F",
                        "idle_timeout_minutes=5",
                        "--jq",
                        ".name",
                    ],
                    &token,
                )
                .await?;
                let name = gh_stdout(out, "Create Codespace")?;
                if !valid(&name) {
                    return Err(
                        "Invalid name returned by GitHub. Check Codespaces before retrying.".into(),
                    );
                }
                (name, true)
            }
        };
        target.codespace = Some(name.clone());
        Ok(Self {
            name,
            stop,
            _lock: lock,
        })
    }
    pub async fn finish(self) -> Result<()> {
        if self.stop {
            let token = load_github_token().await.ok();
            codespace_stop(&self.name, &token).await?;
        }
        Ok(())
    }
}
