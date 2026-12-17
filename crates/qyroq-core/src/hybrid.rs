//! Cloud Hybrid routes medium and high workloads to an on-demand remote backend.

mod cloud_run;

pub(crate) async fn run_cloud_job(client_id: String, argv: &[String]) -> Result<Option<String>> {
    if let Some(job) = cloud_run::configured_job() {
        return cloud_run::run(&job, client_id, argv).await.map(Some);
    }
    Ok(None)
}

use crate::Result;
use serde::{Deserialize, Serialize};
use std::{path::PathBuf, time::Duration};

/// Desktop reasoning budget is independent of the cloud destination.
pub fn desktop_level(prompt: &str, workload: TaskLevel, resuming: bool) -> TaskLevel {
    let lower = prompt.to_lowercase();
    let words: Vec<_> = lower.split_whitespace().collect();
    if !resuming
        && workload == TaskLevel::Low
        && (lower.contains("kalkulator") || lower.contains("calculator"))
        && words.len() <= 8
        && words.iter().any(|w| w.contains('+'))
    {
        return TaskLevel::Low;
    }
    if workload == TaskLevel::High
        || words.first() == Some(&"/team")
        || words
            .iter()
            .filter(|w| matches!(**w, "dan" | "lalu" | "kemudian" | "and" | "then"))
            .count()
            >= 3
        || [
            "autokey",
            "tambahkan scrypt",
            "tambahkan script",
            "multitask",
            "paralel",
            "parallel",
            "end-to-end",
            "tugas kompleks",
        ]
        .iter()
        .any(|w| lower.contains(w))
    {
        return TaskLevel::High;
    }
    if resuming
        || workload == TaskLevel::Medium
        || words.len() > 4
        || words.iter().any(|w| {
            matches!(
                *w,
                "dan"
                    | "lalu"
                    | "and"
                    | "then"
                    | "chat"
                    | "kirim"
                    | "send"
                    | "pdf"
                    | "post"
                    | "posting"
                    | "form"
                    | "balas"
                    | "cari"
                    | "search"
            )
        })
    {
        return TaskLevel::Medium;
    }
    if matches!(
        words.first().copied(),
        Some("open" | "launch" | "buka" | "halo" | "hi" | "hello" | "hallo" | "hai")
    ) {
        TaskLevel::Low
    } else {
        TaskLevel::Medium
    }
}
impl TaskLevel {
    pub fn limits(self) -> (u32, u64, u64) {
        match self {
            Self::Low => (3, 150000, 300),
            Self::Medium => (32, 750000, 1800),
            Self::High => (48, 1000000, 3600),
        }
    }
}

/// Workload classification used by the cloud router.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskLevel {
    Low,
    Medium,
    High,
}

impl std::fmt::Display for TaskLevel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
        })
    }
}

/// Target selected by the workload router.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Destination {
    Local,
    CloudShell,
    CloudRun,
    Codespaces,
}

/// Current Cloud Hybrid state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HybridState {
    Off,
    Preparing,
    On {
        account: String,
        project: String,
        ssh_host: String,
        ssh_port: u16,
        ssh_user: String,
        key_path: PathBuf,
    },
    OnCodespaces {
        account: String,
        repo: String,
        codespace: String,
    },
    Failed(String),
}

impl HybridState {
    pub fn enabled(&self) -> bool {
        matches!(self, Self::On { .. } | Self::OnCodespaces { .. })
    }

    pub fn target(&self) -> Option<HybridTarget> {
        match self {
            Self::On {
                ssh_host,
                ssh_port,
                ssh_user,
                key_path,
                ..
            } => Some(HybridTarget {
                destination: Destination::CloudShell,
                ssh_host: ssh_host.clone(),
                ssh_port: *ssh_port,
                ssh_user: ssh_user.clone(),
                key_path: key_path.clone(),
                codespace: None,
                codespace_repo: None,
            }),
            Self::OnCodespaces {
                repo, codespace, ..
            } => Some(HybridTarget {
                destination: Destination::Codespaces,
                ssh_host: String::new(),
                ssh_port: 0,
                ssh_user: String::new(),
                key_path: PathBuf::new(),
                codespace: Some(codespace.clone()),
                codespace_repo: Some(repo.clone()),
            }),
            _ => None,
        }
    }
}

/// Remote execution target for an agent run.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HybridTarget {
    pub destination: Destination,
    pub ssh_host: String,
    pub ssh_port: u16,
    pub ssh_user: String,
    pub key_path: PathBuf,
    #[serde(default)]
    pub codespace: Option<String>,
    #[serde(default)]
    pub codespace_repo: Option<String>,
}

/// Classify prompts using keywords, attachment sizes, and prompt length.
pub fn classify(prompt: &str, attachment_count: usize, attachment_bytes: usize) -> TaskLevel {
    let lower = prompt.to_lowercase();
    let has = |needle: &str| lower.contains(needle);
    let high = [
        "audit",
        "entire repo",
        "whole repo",
        "run all tests",
        "full test suite",
        "run a model",
        "seluruh repo",
        "semua file",
        "full test",
        "test semua",
        "semua test",
        "semua tes",
        "benchmark",
        "jalankan model",
        "training",
        "fine-tune",
        "build besar",
        "cargo test",
        "npm test",
        "pytest",
        "go test",
        "test penuh",
        "semua pengujian",
    ];
    if high.iter().any(|n| has(n)) || attachment_count >= 4 || attachment_bytes > 32 * 1024 {
        return TaskLevel::High;
    }
    let medium = [
        "build",
        "test",
        "testing",
        "analyze",
        "analyse",
        "analyze the code",
        "check the code",
        "fix bug",
        "fix a bug",
        "analisis",
        "analisa",
        "beberapa file",
        "refactor",
        "perbaiki bug",
        "compile",
        "cargo",
        "npm",
        "debug",
        "periksa kode",
    ];
    if medium.iter().any(|n| has(n))
        || (1..=3).contains(&attachment_count)
        || prompt.chars().count() > 1500
    {
        return TaskLevel::Medium;
    }
    TaskLevel::Low
}

/// Choose an execution target from the workload level and Hybrid state.
pub fn route(level: TaskLevel, state: &HybridState) -> Destination {
    if !state.enabled() {
        return Destination::Local;
    }
    match (state, level) {
        (HybridState::OnCodespaces { .. }, TaskLevel::Medium)
        | (HybridState::OnCodespaces { .. }, TaskLevel::High) => Destination::Codespaces,
        (_, TaskLevel::Low) => Destination::Local,
        (_, TaskLevel::Medium) => Destination::CloudShell,
        (_, TaskLevel::High) => Destination::CloudRun,
    }
}

// ---------------------------------------------------------------------------
// Cloud Shell REST API
// ---------------------------------------------------------------------------

const CLOUDSHELL_API: &str = "https://cloudshell.googleapis.com/v1/users/me/environments/default";
const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const SCOPES: &str = "https://www.googleapis.com/auth/cloud-platform openid email";

/// Cloud Shell environment returned by the API.
#[derive(Debug, Deserialize)]
pub struct Environment {
    #[serde(default, rename = "sshHost")]
    pub ssh_host: Option<String>,
    #[serde(default, rename = "sshPort")]
    pub ssh_port: Option<u32>,
    #[serde(default, rename = "sshUsername")]
    pub ssh_username: Option<String>,
    #[serde(default)]
    pub state: Option<String>,
}

pub async fn refresh_environment(client_id: String, target: &mut HybridTarget) -> Result<()> {
    let client = OAuthClient {
        client_id,
        client_secret: load_oauth_client_secret().await?,
    };
    let token = refresh_access_token(&client, &load_refresh_token().await?).await?;
    let environment = start_environment(&token, &public_key()?).await?;
    target.ssh_host = environment
        .ssh_host
        .ok_or("Cloud Shell did not return an SSH host")?;
    target.ssh_user = environment
        .ssh_username
        .ok_or("Cloud Shell did not return an SSH username")?;
    target.ssh_port = environment
        .ssh_port
        .and_then(|port| u16::try_from(port).ok())
        .filter(|port| *port != 0)
        .ok_or("Invalid Cloud Shell SSH port")?;
    target.key_path = ensure_ssh_key()?;
    Ok(())
}

fn http_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| e.into())
}

async fn check(response: reqwest::Response) -> Result<reqwest::Response> {
    if response.status().is_success() {
        return Ok(response);
    }
    let status = response.status();
    let body = response.text().await.unwrap_or_default();
    let short: String = body.chars().take(300).collect();
    Err(format!("Cloud Shell API {status}: {short}").into())
}

pub async fn start_environment(token: &str, public_key: &str) -> Result<Environment> {
    const API: &str = "https://cloudshell.googleapis.com/v1";
    let client = http_client()?;
    let response = client
        .post(format!("{CLOUDSHELL_API}:start"))
        .bearer_auth(token)
        .json(&serde_json::json!({ "publicKeys": [public_key] }))
        .send()
        .await?;
    let mut operation: serde_json::Value = check(response).await?.json().await?;
    tokio::time::timeout(Duration::from_secs(120), async {
        loop {
            if operation["done"].as_bool() == Some(true) {
                if let Some(error) = operation.get("error") {
                    return Err(format!("Cloud Shell failed to start: {error}").into());
                }
                return Ok(serde_json::from_value(
                    operation["response"]["environment"].take(),
                )?);
            }
            let name = operation["name"]
                .as_str()
                .filter(|name| {
                    name.starts_with("operations/")
                        && name
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"/_-".contains(&b))
                })
                .ok_or("Cloud Shell did not return a valid operation")?;
            tokio::time::sleep(Duration::from_secs(2)).await;
            let response = client
                .get(format!("{API}/{name}"))
                .bearer_auth(token)
                .send()
                .await?;
            operation = check(response).await?.json().await?;
        }
    })
    .await?
}

// ---------------------------------------------------------------------------
// Google OAuth loopback callback
// ---------------------------------------------------------------------------

/// Desktop OAuth credentials from Google Cloud Console.
#[derive(Clone, Debug)]
pub struct OAuthClient {
    pub client_id: String,
    pub client_secret: String,
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
}

async fn exchange_token(form: &[(&str, String)]) -> Result<TokenResponse> {
    let http = http_client()?;
    let response = http.post(TOKEN_URL).form(form).send().await?;
    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        let short: String = body.chars().take(300).collect();
        return Err(format!("Google token exchange failed ({status}): {short}").into());
    }
    Ok(response.json().await?)
}

/// Open Google sign-in and exchange the loopback callback for tokens.
pub async fn login_flow(client: &OAuthClient) -> Result<(String, String)> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    let redirect = format!("http://127.0.0.1:{port}");
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use sha2::{Digest, Sha256};
    let mut random = [0u8; 64];
    #[cfg(windows)]
    getrandom::fill(&mut random).map_err(|_| "OS random generator unavailable")?;
    #[cfg(unix)]
    std::io::Read::read_exact(&mut std::fs::File::open("/dev/urandom")?, &mut random)?;
    let state = URL_SAFE_NO_PAD.encode(&random[..32]);
    let verifier = URL_SAFE_NO_PAD.encode(&random[32..]);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let url = reqwest::Url::parse_with_params(
        AUTH_URL,
        [
            ("client_id", client.client_id.as_str()),
            ("redirect_uri", redirect.as_str()),
            ("response_type", "code"),
            ("scope", SCOPES),
            ("access_type", "offline"),
            ("prompt", "consent"),
            ("state", state.as_str()),
            ("code_challenge", challenge.as_str()),
            ("code_challenge_method", "S256"),
        ],
    )
    .map_err(|e| -> crate::Error { e.into() })?;
    #[cfg(windows)]
    std::process::Command::new(crate::win::system("rundll32.exe")?)
        .args(["url.dll,FileProtocolHandler", url.as_str()])
        .spawn()?;
    #[cfg(unix)]
    std::process::Command::new("xdg-open")
        .arg(url.as_str())
        .spawn()
        .map_err(|_| -> crate::Error { "Could not open the browser for Google sign-in".into() })?;
    let (mut stream, _) =
        tokio::time::timeout(Duration::from_secs(300), listener.accept()).await??;
    let mut buf = Vec::with_capacity(1024);
    tokio::time::timeout(Duration::from_secs(5), async {
        while !buf.ends_with(b"\r\n\r\n") && buf.len() < 8192 {
            buf.push(stream.read_u8().await?);
        }
        Ok::<_, std::io::Error>(())
    })
    .await??;
    let request = std::str::from_utf8(&buf)?;
    let target = request
        .split_whitespace()
        .nth(1)
        .filter(|path| path.starts_with("/?"))
        .ok_or("Invalid Google sign-in callback")?;
    let callback = reqwest::Url::parse(&format!("{redirect}{target}"))?;
    let parameters: std::collections::HashMap<_, _> = callback.query_pairs().collect();
    if parameters.get("state").map(|v| v.as_ref()) != Some(state.as_str()) {
        return Err("Google sign-in state did not match".into());
    }
    let code = parameters
        .get("code")
        .ok_or("Google sign-in was cancelled or failed")?;
    let body = "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close\r\n\r\n<html><body><h2>Google sign-in complete.</h2><p>Return to Qyroq.</p></body></html>";
    let _ = stream.write_all(body.as_bytes()).await;
    let _ = stream.shutdown().await;
    let tokens = exchange_token(&[
        ("grant_type", "authorization_code".to_string()),
        ("code", code.to_string()),
        ("code_verifier", verifier),
        ("redirect_uri", redirect),
        ("client_id", client.client_id.clone()),
        ("client_secret", client.client_secret.clone()),
    ])
    .await?;
    let refresh = tokens
        .refresh_token
        .ok_or_else(|| -> crate::Error { "Google did not return a refresh token".into() })?;
    Ok((tokens.access_token, refresh))
}

/// Exchange a refresh token for a new access token.
pub async fn refresh_access_token(client: &OAuthClient, refresh_token: &str) -> Result<String> {
    let tokens = exchange_token(&[
        ("grant_type", "refresh_token".to_string()),
        ("refresh_token", refresh_token.to_string()),
        ("client_id", client.client_id.clone()),
        ("client_secret", client.client_secret.clone()),
    ])
    .await?;
    Ok(tokens.access_token)
}

/// Read the Google account email with an access token that has the openid and email scopes.
pub async fn fetch_account_email(token: &str) -> Result<String> {
    let client = http_client()?;
    let response = client
        .get("https://openidconnect.googleapis.com/v1/userinfo")
        .bearer_auth(token)
        .send()
        .await?;
    let response = check(response).await?;
    let value: serde_json::Value = response.json().await?;
    value
        .get("email")
        .and_then(|v| v.as_str())
        .map(str::to_owned)
        .ok_or_else(|| -> crate::Error { "Could not read the Google account email".into() })
}

// ---------------------------------------------------------------------------
// Refresh token storage in Secret Service.
// ---------------------------------------------------------------------------

#[cfg(unix)]
const SECRET_LABEL: &str = "Qyroq Cloud Hybrid refresh token";

#[cfg(windows)]
pub async fn store_refresh_token(token: &str) -> Result<()> {
    crate::win::save("refresh_token", token)
}
#[cfg(unix)]
pub async fn store_refresh_token(token: &str) -> Result<()> {
    use tokio::io::AsyncWriteExt;
    if token.trim().is_empty() || token.len() > 16384 {
        return Err("Invalid refresh token".into());
    }
    let mut child = tokio::process::Command::new("/usr/bin/secret-tool")
        .args([
            "store",
            &format!("--label={SECRET_LABEL}"),
            "application",
            "io.qyroq.Desktop",
            "hybrid",
            "google-refresh",
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| -> crate::Error { "Install libsecret-tools to use Secret Service".into() })?;
    child
        .stdin
        .take()
        .ok_or_else(|| -> crate::Error { "Standard input is unavailable".into() })?
        .write_all(token.as_bytes())
        .await?;
    let status = child.wait().await?;
    if !status.success() {
        return Err("Could not save the refresh token in Secret Service".into());
    }
    Ok(())
}

#[cfg(windows)]
pub async fn load_refresh_token() -> Result<String> {
    crate::win::load("refresh_token")
}
#[cfg(unix)]
pub async fn load_refresh_token() -> Result<String> {
    let output = tokio::process::Command::new("/usr/bin/secret-tool")
        .args([
            "lookup",
            "application",
            "io.qyroq.Desktop",
            "hybrid",
            "google-refresh",
        ])
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|_| -> crate::Error { "Install libsecret-tools to use Secret Service".into() })?;
    if !output.status.success() {
        return Err("Connect Google to save a refresh token".into());
    }
    let token = String::from_utf8(output.stdout)?.trim().to_owned();
    if token.is_empty() {
        return Err("Connect Google to save a refresh token".into());
    }
    Ok(token)
}

/// Store the OAuth client secret in Secret Service.
#[cfg(windows)]
pub async fn store_oauth_client_secret(secret: &str) -> Result<()> {
    crate::win::save("oauth_client_secret", secret)
}
#[cfg(unix)]
pub async fn store_oauth_client_secret(secret: &str) -> Result<()> {
    use tokio::io::AsyncWriteExt;
    if secret.trim().is_empty() || secret.len() > 16384 {
        return Err("Invalid OAuth client secret".into());
    }
    let mut child = tokio::process::Command::new("/usr/bin/secret-tool")
        .args([
            "store",
            "--label=Qyroq Cloud Hybrid OAuth client secret",
            "application",
            "io.qyroq.Desktop",
            "hybrid",
            "google-oauth-secret",
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| -> crate::Error { "Install libsecret-tools to use Secret Service".into() })?;
    child
        .stdin
        .take()
        .ok_or_else(|| -> crate::Error { "Standard input is unavailable".into() })?
        .write_all(secret.as_bytes())
        .await?;
    let status = child.wait().await?;
    if !status.success() {
        return Err("Could not save the OAuth client secret in Secret Service".into());
    }
    Ok(())
}

#[cfg(windows)]
pub async fn load_oauth_client_secret() -> Result<String> {
    crate::win::load("oauth_client_secret")
}
#[cfg(unix)]
pub async fn load_oauth_client_secret() -> Result<String> {
    let output = tokio::process::Command::new("/usr/bin/secret-tool")
        .args([
            "lookup",
            "application",
            "io.qyroq.Desktop",
            "hybrid",
            "google-oauth-secret",
        ])
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|_| -> crate::Error { "Install libsecret-tools to use Secret Service".into() })?;
    if !output.status.success() {
        return Err("No OAuth client secret saved".into());
    }
    let secret = String::from_utf8(output.stdout)?.trim().to_owned();
    if secret.is_empty() {
        return Err("No OAuth client secret saved".into());
    }
    Ok(secret)
}

// ---------------------------------------------------------------------------
// GitHub Codespaces backend.
// ---------------------------------------------------------------------------

/// Two-core, 8 GB Codespaces machine.
pub const CODESPACES_MACHINE: &str = "basicLinux32gb";
/// Default repository used by Codespaces.
pub const CODESPACES_DEFAULT_REPO: &str = "gunrflxtion/qyroq-desktop";

async fn gh_output(args: &[&str], token: &Option<String>) -> Result<std::process::Output> {
    let mut command = tokio::process::Command::new("gh");
    command
        .args(args)
        .env("GH_PROMPT_DISABLED", "1")
        .env_remove("QYROQ_API_KEY");
    if let Some(token) = token {
        command.env("GH_TOKEN", token);
    }
    command
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|_| -> crate::Error { "Install GitHub CLI (gh) from cli.github.com".into() })
}

fn gh_stdout(output: std::process::Output, what: &str) -> Result<String> {
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(format!("{what} failed: {detail}").into());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// GitHub account authenticated through the CLI or a personal access token.
pub async fn gh_login(token: &Option<String>) -> Result<String> {
    let output = gh_output(&["api", "user", "--jq", ".login"], token).await?;
    gh_stdout(output, "GitHub sign-in check")
}

/// Check repository access through GitHub CLI.
pub async fn repo_check(repo: &str, token: &Option<String>) -> Result<()> {
    let output = gh_output(&["repo", "view", repo], token).await?;
    gh_stdout(output, "Repository check")?;
    Ok(())
}

mod codespaces;
pub(crate) use codespaces::Lease;
pub use codespaces::codespace_find;

/// Send the remote command after `--` so gh treats its flags as remote arguments.
pub async fn codespace_run(
    codespace: &str,
    command: &str,
    token: &Option<String>,
) -> Result<String> {
    let key = ensure_ssh_key()?;
    let mut gh = tokio::process::Command::new("gh");
    gh.env_remove("QYROQ_API_KEY");
    gh.args(["codespace", "ssh", "--codespace", codespace, "--", "-i"])
        .arg(key)
        .args([
            "-o",
            "BatchMode=yes",
            "-o",
            "IdentitiesOnly=yes",
            "-o",
            "ConnectTimeout=20",
        ])
        .arg(command);
    gh.env("GH_PROMPT_DISABLED", "1");
    if let Some(token) = token {
        gh.env("GH_TOKEN", token);
    }
    let output = crate::sandbox::capture(gh, 120).await?;
    if !output.status.success()
        && String::from_utf8_lossy(&output.stderr).contains("Permission denied (publickey)")
    {
        return Err("Codespaces refused the Qyroq SSH key. Verify the gh account, sshd and the selected repository. No local replay.".into());
    }
    let mut reply = gh_stdout(output.clone(), "Codespace command")?;
    if !output.stderr.is_empty() {
        if !reply.is_empty() {
            reply.push('\n');
        }
        reply.push_str(String::from_utf8_lossy(&output.stderr).trim());
    }
    Ok(reply)
}

/// Stop compute usage while preserving the Codespace files.
pub async fn codespace_stop(codespace: &str, token: &Option<String>) -> Result<()> {
    let output = gh_output(&["codespace", "stop", "--codespace", codespace], token).await?;
    gh_stdout(output, "Stop Codespace")?;
    Ok(())
}

/// Store the GitHub personal access token in Secret Service.
#[cfg(windows)]
pub async fn store_github_token(token: &str) -> Result<()> {
    crate::win::save("github_token", token)
}
#[cfg(unix)]
pub async fn store_github_token(token: &str) -> Result<()> {
    use tokio::io::AsyncWriteExt;
    if token.trim().is_empty() || token.len() > 1024 {
        return Err("Invalid GitHub token".into());
    }
    let mut child = tokio::process::Command::new("/usr/bin/secret-tool")
        .args([
            "store",
            "--label=Qyroq GitHub token",
            "application",
            "io.qyroq.Desktop",
            "hybrid",
            "github-token",
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| -> crate::Error { "Install libsecret-tools to use Secret Service".into() })?;
    child
        .stdin
        .take()
        .ok_or_else(|| -> crate::Error { "Standard input is unavailable".into() })?
        .write_all(token.as_bytes())
        .await?;
    let status = child.wait().await?;
    if !status.success() {
        return Err("Could not save the GitHub token".into());
    }
    Ok(())
}

/// Read the GitHub personal access token from Secret Service.
#[cfg(windows)]
pub async fn load_github_token() -> Result<String> {
    crate::win::load("github_token")
}
#[cfg(unix)]
pub async fn load_github_token() -> Result<String> {
    let output = tokio::process::Command::new("secret-tool")
        .args([
            "lookup",
            "application",
            "io.qyroq.Desktop",
            "hybrid",
            "github-token",
        ])
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|_| -> crate::Error { "Install libsecret-tools to use Secret Service".into() })?;
    if !output.status.success() {
        return Err("No GitHub token saved".into());
    }
    let token = String::from_utf8(output.stdout)?.trim().to_owned();
    if token.is_empty() {
        return Err("No GitHub token saved".into());
    }
    Ok(token)
}

// ---------------------------------------------------------------------------
// Application SSH keys and remote execution.
// ---------------------------------------------------------------------------

/// Cloud Hybrid subdirectory within the application data directory.
pub fn data_dir() -> Result<PathBuf> {
    Ok(crate::store::data_path()?.with_file_name("hybrid"))
}

/// Create the application SSH key with owner-only permissions if it is missing.
pub fn ensure_ssh_key() -> Result<PathBuf> {
    let dir = data_dir()?;
    #[cfg(unix)]
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    #[cfg(unix)]
    let generator = PathBuf::from("ssh-keygen");
    #[cfg(windows)]
    let generator = crate::win::system("OpenSSH/ssh-keygen.exe")?;
    std::fs::create_dir_all(&dir)?;
    let meta = std::fs::symlink_metadata(&dir)?;
    if !meta.is_dir() {
        return Err("Invalid Hybrid key directory".into());
    }
    #[cfg(unix)]
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
    #[cfg(windows)]
    crate::win::private_directory(&dir)?;
    let private = dir.join("id_ed25519");
    if !private.try_exists()? {
        if private.is_symlink() || private.with_extension("pub").is_symlink() {
            return Err("Invalid key path".into());
        }
        let status = std::process::Command::new(&generator)
            .args(["-t", "ed25519", "-N", "", "-f"])
            .arg(&private)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()?;
        if !status.success() {
            return Err("Could not create an SSH key. Check that ssh-keygen is available.".into());
        }
    }
    let meta = std::fs::symlink_metadata(&private)?;
    #[cfg(unix)]
    if meta.nlink() != 1 {
        return Err("Multiple key links".into());
    }
    #[cfg(windows)]
    crate::tools::safe_open(
        &dir,
        private
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("Invalid key name")?,
        false,
        false,
    )?;
    if !meta.is_file() {
        return Err("Invalid Hybrid private key".into());
    }
    #[cfg(unix)]
    std::fs::set_permissions(&private, std::fs::Permissions::from_mode(0o600))?;
    // gh uses the adjacent .pub file to register the identity for this SSH session.
    let public = private.with_extension("pub");
    let derived = std::process::Command::new(&generator)
        .args(["-y", "-P", "", "-f"])
        .arg(&private)
        .stdin(std::process::Stdio::null())
        .output()?;
    if !derived.status.success() {
        return Err("Could not validate the Hybrid SSH identity".into());
    }
    let expected = String::from_utf8(derived.stdout)?;
    if !public.try_exists()? {
        use std::io::Write;
        #[cfg(unix)]
        use std::os::unix::fs::OpenOptionsExt;
        #[cfg(windows)]
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&public)?;
        #[cfg(unix)]
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&public)?;
        f.write_all(expected.as_bytes())?;
    }
    let meta = std::fs::symlink_metadata(&public)?;
    #[cfg(unix)]
    if meta.nlink() != 1 {
        return Err("Multiple key links".into());
    }
    #[cfg(windows)]
    crate::tools::safe_open(
        &dir,
        public
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("Invalid key name")?,
        false,
        false,
    )?;
    if !meta.is_file() || meta.len() > 16384 {
        return Err("Invalid Hybrid public key file".into());
    }
    let actual = std::fs::read_to_string(&public)?;
    if actual.lines().count() != 1
        || !actual
            .split_whitespace()
            .take(2)
            .eq(expected.split_whitespace().take(2))
    {
        return Err("The Hybrid SSH public key does not match its private key. Check the Qyroq key pair before reconnecting.".into());
    }
    #[cfg(unix)]
    std::fs::set_permissions(public, std::fs::Permissions::from_mode(0o600))?;
    Ok(private)
}

/// Read the application public key for Cloud Shell registration.
pub fn public_key() -> Result<String> {
    let private = ensure_ssh_key()?;
    let mut pub_path = private.clone().into_os_string();
    pub_path.push(".pub");
    let key = std::fs::read_to_string(PathBuf::from(pub_path))?;
    Ok(key.trim().to_owned())
}

/// Quote one argument for the remote shell.
pub fn shell_quote(arg: &str) -> String {
    format!("'{}'", arg.replace('\'', "'\\''"))
}

/// Run a command over SSH on the cloud target.
pub async fn run_remote(
    target: &HybridTarget,
    argv: &[String],
    timeout_secs: u64,
) -> Result<String> {
    if argv.is_empty()
        || argv.len() > 64
        || argv.iter().any(|s| s.contains('\0') || s.len() > 16384)
    {
        return Err("Invalid cloud command arguments".into());
    }
    let remote: Vec<String> = argv.iter().map(|a| shell_quote(a)).collect();
    let remote_command = remote.join(" ");
    if let Some(codespace) = &target.codespace {
        let token = load_github_token().await.ok();
        let repo = match &target.codespace_repo {
            Some(repo) => repo.clone(),
            None => {
                let api_path = format!("user/codespaces/{codespace}");
                let output =
                    gh_output(&["api", &api_path, "--jq", ".repository.full_name"], &token).await?;
                gh_stdout(output, "Look up the Codespace repository")?
            }
        };
        if codespace.is_empty() {
            return Err("Codespace not prepared".into());
        }
        let name = repo
            .rsplit('/')
            .next()
            .filter(|s| !s.is_empty() && *s != "." && *s != "..")
            .ok_or("Invalid Codespace repository name")?;
        let workdir = shell_quote(&format!("/workspaces/{name}"));
        let remote_command = format!("cd {workdir} && {remote_command}");
        let text = tokio::time::timeout(
            Duration::from_secs(timeout_secs),
            codespace_run(codespace, &remote_command, &token),
        )
        .await??;
        return Ok(text);
    }
    let host = format!("{}@{}", target.ssh_user, target.ssh_host);
    let mut command = tokio::process::Command::new("ssh");
    command.args([
        "-i",
        target.key_path.to_str().ok_or("Invalid SSH key path")?,
        "-p",
        &target.ssh_port.to_string(),
        "-o",
        "IdentitiesOnly=yes",
        "-o",
        "BatchMode=yes",
        "-o",
        "StrictHostKeyChecking=accept-new",
        "-o",
        "ConnectTimeout=20",
        "--",
        &host,
        &remote_command,
    ]);
    let output = crate::sandbox::capture(command, timeout_secs).await?;
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !stderr.is_empty() {
        text.push_str(&stderr);
    }
    if !output.status.success() {
        let short: String = text.chars().take(500).collect();
        return Err(format!("Cloud command failed ({}): {}", output.status, short).into());
    }
    Ok(text.chars().take(64 * 1024).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifier_matches_router_table() {
        assert_eq!(classify("fix bug", 0, 0), TaskLevel::Medium);
        assert_eq!(classify("jalankan kalkulator", 0, 0), TaskLevel::Low);
        assert_eq!(classify(&"é".repeat(1500), 0, 0), TaskLevel::Low);
        assert_eq!(classify(&"é".repeat(1501), 0, 0), TaskLevel::Medium);
        assert_eq!(classify("a", 3, 32768), TaskLevel::Medium);
        assert_eq!(classify("a", 1, 32769), TaskLevel::High);
        assert_eq!(classify("baca file main.rs", 0, 0), TaskLevel::Low);
        assert_eq!(
            classify("edit two lines in the config", 0, 0),
            TaskLevel::Low
        );
        assert_eq!(classify("build this project", 0, 0), TaskLevel::Medium);
        assert_eq!(classify("test one file", 0, 0), TaskLevel::Medium);
        assert_eq!(
            classify("analyze the files in this module", 0, 0),
            TaskLevel::Medium
        );
        assert_eq!(
            classify("audit the entire repository", 0, 0),
            TaskLevel::High
        );
        assert_eq!(classify("run cargo test", 0, 0), TaskLevel::High);
        assert_eq!(classify("any task", 4, 0), TaskLevel::High);
        assert_eq!(classify("check", 1, 0), TaskLevel::Medium);
        assert_eq!(classify("write a summary", 0, 40_000), TaskLevel::High);
    }

    #[test]
    fn router_never_sends_medium_or_high_locally_when_on() {
        let on = HybridState::On {
            account: "a@b.c".into(),
            project: "p".into(),
            ssh_host: "h".into(),
            ssh_port: 6000,
            ssh_user: "u".into(),
            key_path: PathBuf::from("/tmp/k"),
        };
        assert_eq!(route(TaskLevel::Low, &on), Destination::Local);
        assert_eq!(route(TaskLevel::Medium, &on), Destination::CloudShell);
        assert_eq!(route(TaskLevel::High, &on), Destination::CloudRun);
        assert_eq!(
            route(TaskLevel::High, &HybridState::Off),
            Destination::Local
        );
        assert_eq!(
            route(TaskLevel::High, &HybridState::Failed("x".into())),
            Destination::Local
        );
        let codespaces = HybridState::OnCodespaces {
            account: "gunrflxtion".into(),
            repo: "gunrflxtion/qyroq-desktop".into(),
            codespace: "cuddly-space-x".into(),
        };
        assert_eq!(route(TaskLevel::Low, &codespaces), Destination::Local);
        assert_eq!(
            route(TaskLevel::Medium, &codespaces),
            Destination::Codespaces
        );
        assert_eq!(route(TaskLevel::High, &codespaces), Destination::Codespaces);
        let target = codespaces.target().unwrap();
        assert_eq!(target.destination, Destination::Codespaces);
        assert_eq!(target.codespace.as_deref(), Some("cuddly-space-x"));
        let json = serde_json::to_string(&codespaces).unwrap();
        let back: HybridState = serde_json::from_str(&json).unwrap();
        assert_eq!(codespaces, back);
    }

    #[test]
    fn shell_quote_escapes_single_quotes() {
        assert_eq!(shell_quote("a'b"), "'a'\\''b'");
        assert_eq!(shell_quote("cargo test"), "'cargo test'");
    }

    #[test]
    fn hybrid_state_round_trips_through_json() {
        let state = HybridState::On {
            account: "a@b.c".into(),
            project: "p".into(),
            ssh_host: "h".into(),
            ssh_port: 6000,
            ssh_user: "u".into(),
            key_path: PathBuf::from("/tmp/k"),
        };
        let json = serde_json::to_string(&state).unwrap();
        let back: HybridState = serde_json::from_str(&json).unwrap();
        assert_eq!(state, back);
        assert!(state.target().is_some());
        assert!(HybridState::Off.target().is_none());
    }
}
