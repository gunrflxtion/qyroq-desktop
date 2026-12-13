//! Cloud Hybrid: routing tugas medium/high ke cloud gratisan, on-demand.
//!
//! Prinsip yang dipetakan 13 Des 2026:
//! - Low jalan lokal. Medium dan high wajib hybrid, tiap runtime, bukan
//!   server nyala terus.
//! - Akses cloud wajib jalur langsung (API + SSH). gcloud CLI dicoret karena
//!   berat (~500 MB). Console web dilarang karena lambat.
//! - Cloud Shell hanya untuk perintah pendek yang ditunggu user (sesi
//!   non-interaktif dimatikan Google setelah 40 menit, maks 12 jam, kuota
//!   50 jam/minggu). Tugas panjang ke Cloud Run / Cloud Functions.
//! - Kunci dan seed tidak pernah ikut terkirim ke cloud.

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

/// Level tugas menurut peta router.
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

/// Tujuan eksekusi menurut peta router.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Destination {
    Local,
    CloudShell,
    CloudRun,
    Codespaces,
}

/// Status fitur Cloud Hybrid.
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

/// Tujuan eksekusi cloud yang dibawa ke dalam agent run.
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

/// Klasifikasi level tugas dari isi perintah, sesuai tabel router.
///
/// Sinyal yang dipakai: kata kunci jenis pekerjaan, jumlah dan ukuran
/// lampiran, serta panjang perintah. AI agen yang memanggil ini; aturannya
/// eksplisit supaya hasilnya bisa diuji dan tidak berubah diam-diam.
pub fn classify(prompt: &str, attachment_count: usize, attachment_bytes: usize) -> TaskLevel {
    let lower = prompt.to_lowercase();
    let has = |needle: &str| lower.contains(needle);
    let high = [
        "audit",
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
        "analisis",
        "analisa",
        "beberapa file",
        "refactor",
        "perbaiki bug",
        "jalankan",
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

/// Keputusan router: level + status hybrid -> tujuan.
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
// Cloud Shell API (REST resmi, tanpa gcloud CLI)
// ---------------------------------------------------------------------------

const CLOUDSHELL_API: &str = "https://cloudshell.googleapis.com/v1/users/me/environments/default";
const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const SCOPES: &str = "https://www.googleapis.com/auth/cloud-platform openid email";

/// Environment Cloud Shell seperti yang dikembalikan API.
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
        .ok_or("Cloud Shell tidak mengembalikan alamat SSH")?;
    target.ssh_user = environment
        .ssh_username
        .ok_or("Cloud Shell tidak mengembalikan username SSH")?;
    target.ssh_port = environment
        .ssh_port
        .and_then(|port| u16::try_from(port).ok())
        .filter(|port| *port != 0)
        .ok_or("Port SSH Cloud Shell tidak valid")?;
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
                    return Err(format!("Cloud Shell gagal mulai: {error}").into());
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
                .ok_or("Cloud Shell tidak mengembalikan operasi yang valid")?;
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
// OAuth loopback (pop-up login Google, tanpa CLI)
// ---------------------------------------------------------------------------

/// Kredensial OAuth aplikasi desktop. Client ID dan secret dibuat user sekali
/// di Google Cloud Console (tipe Desktop) karena Qyroq tidak punya client
/// OAuth sendiri. Secret disimpan di Secret Service, bukan di file biasa.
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
        return Err(format!("Penukaran token Google gagal ({status}): {short}").into());
    }
    Ok(response.json().await?)
}

/// Alur login: buka pop-up browser ke Google, tangkap kode lewat redirect
/// loopback 127.0.0.1, tukar dengan access token + refresh token.
pub async fn login_flow(client: &OAuthClient) -> Result<(String, String)> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    let redirect = format!("http://127.0.0.1:{port}");
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use sha2::{Digest, Sha256};
    let mut random = [0u8; 64];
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
    std::process::Command::new("xdg-open")
        .arg(url.as_str())
        .spawn()
        .map_err(|_| -> crate::Error { "Tidak bisa membuka browser untuk login Google".into() })?;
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
        .ok_or("Callback Google tidak valid")?;
    let callback = reqwest::Url::parse(&format!("{redirect}{target}"))?;
    let parameters: std::collections::HashMap<_, _> = callback.query_pairs().collect();
    if parameters.get("state").map(|v| v.as_ref()) != Some(state.as_str()) {
        return Err("State login Google tidak cocok".into());
    }
    let code = parameters
        .get("code")
        .ok_or("Login Google dibatalkan atau gagal")?;
    let body = "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close\r\n\r\n<html><body><h2>Login Google berhasil.</h2><p>Kembali ke Qyroq.</p></body></html>";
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
        .ok_or_else(|| -> crate::Error { "Google tidak mengembalikan refresh token".into() })?;
    Ok((tokens.access_token, refresh))
}

/// Menukar refresh token dengan access token baru.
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

/// Mengambil email akun Google dari access token (butuh scope openid email).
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
        .ok_or_else(|| -> crate::Error { "Tidak bisa membaca email akun Google".into() })
}

// ---------------------------------------------------------------------------
// Penyimpanan refresh token (Secret Service, pola yang sama dengan API key)
// ---------------------------------------------------------------------------

const SECRET_LABEL: &str = "Qyroq Cloud Hybrid refresh token";

pub async fn store_refresh_token(token: &str) -> Result<()> {
    use tokio::io::AsyncWriteExt;
    if token.trim().is_empty() || token.len() > 16384 {
        return Err("Refresh token tidak valid".into());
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
        .map_err(|_| -> crate::Error {
            "Pasang libsecret-tools untuk menggunakan Secret Service".into()
        })?;
    child
        .stdin
        .take()
        .ok_or_else(|| -> crate::Error { "stdin tidak tersedia".into() })?
        .write_all(token.as_bytes())
        .await?;
    let status = child.wait().await?;
    if !status.success() {
        return Err("Gagal menyimpan refresh token ke Secret Service".into());
    }
    Ok(())
}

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
        .map_err(|_| -> crate::Error {
            "Pasang libsecret-tools untuk menggunakan Secret Service".into()
        })?;
    if !output.status.success() {
        return Err("Refresh token Google belum tersimpan; hubungkan Google dulu".into());
    }
    let token = String::from_utf8(output.stdout)?.trim().to_owned();
    if token.is_empty() {
        return Err("Refresh token Google belum tersimpan; hubungkan Google dulu".into());
    }
    Ok(token)
}

/// Menyimpan OAuth client secret (dibuat user sekali di Google Cloud
/// Console) ke Secret Service. Client ID bukan rahasia, disimpan di
/// pengaturan biasa oleh aplikasi desktop.
pub async fn store_oauth_client_secret(secret: &str) -> Result<()> {
    use tokio::io::AsyncWriteExt;
    if secret.trim().is_empty() || secret.len() > 16384 {
        return Err("OAuth client secret tidak valid".into());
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
        .map_err(|_| -> crate::Error {
            "Pasang libsecret-tools untuk menggunakan Secret Service".into()
        })?;
    child
        .stdin
        .take()
        .ok_or_else(|| -> crate::Error { "stdin tidak tersedia".into() })?
        .write_all(secret.as_bytes())
        .await?;
    let status = child.wait().await?;
    if !status.success() {
        return Err("Gagal menyimpan OAuth client secret ke Secret Service".into());
    }
    Ok(())
}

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
        .map_err(|_| -> crate::Error {
            "Pasang libsecret-tools untuk menggunakan Secret Service".into()
        })?;
    if !output.status.success() {
        return Err("OAuth client secret belum tersimpan".into());
    }
    let secret = String::from_utf8(output.stdout)?.trim().to_owned();
    if secret.is_empty() {
        return Err("OAuth client secret belum tersimpan".into());
    }
    Ok(secret)
}

// ---------------------------------------------------------------------------
// GitHub Codespaces (mesin cloud on-demand, 120 core-hours/bulan gratis)
// ---------------------------------------------------------------------------

/// Mesin codespace termurah (2 core, 8 GB): paling hemat kuota gratis.
pub const CODESPACES_MACHINE: &str = "basicLinux32gb";
/// Repo default yang dipakai sebagai sumber kode codespace.
pub const CODESPACES_DEFAULT_REPO: &str = "gunrflxtion/qyroq-desktop";

async fn gh_output(args: &[&str], token: &Option<String>) -> Result<std::process::Output> {
    let mut command = tokio::process::Command::new("gh");
    command.args(args);
    if let Some(token) = token {
        command.env("GH_TOKEN", token);
    }
    command
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|_| -> crate::Error {
            "GitHub CLI (gh) belum terpasang. Pasang dari cli.github.com".into()
        })
}

fn gh_stdout(output: std::process::Output, what: &str) -> Result<String> {
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(format!("{what} gagal: {detail}").into());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// Login GitHub yang dipakai gh (dari `gh auth login` atau PAT).
pub async fn gh_login(token: &Option<String>) -> Result<String> {
    let output = gh_output(&["api", "user", "--jq", ".login"], token).await?;
    gh_stdout(output, "Cek login GitHub")
}

/// Memastikan repo bisa diakses gh.
pub async fn repo_check(repo: &str, token: &Option<String>) -> Result<()> {
    let output = gh_output(&["repo", "view", repo], token).await?;
    gh_stdout(output, "Cek repo")?;
    Ok(())
}

/// Nama codespace untuk repo ini bila sudah ada (Available dulu, Shutdown
/// juga bisa karena `gh codespace ssh` menyalakannya lagi).
pub async fn codespace_find(repo: &str, token: &Option<String>) -> Result<Option<String>> {
    let output = gh_output(
        &["codespace", "list", "--json", "name,repository,state"],
        token,
    )
    .await?;
    let text = gh_stdout(output, "Daftar codespace")?;
    let list: Vec<serde_json::Value> = serde_json::from_str(&text).unwrap_or_default();
    let mut stopped: Option<String> = None;
    for item in &list {
        if item.get("repository").and_then(|r| r.as_str()) != Some(repo) {
            continue;
        }
        let name = item
            .get("name")
            .and_then(|n| n.as_str())
            .unwrap_or("")
            .to_owned();
        match item.get("state").and_then(|s| s.as_str()) {
            Some("Available") => return Ok(Some(name)),
            Some("Shutdown") if stopped.is_none() => stopped = Some(name),
            _ => {}
        }
    }
    Ok(stopped)
}

/// Membuat codespace baru untuk repo, lalu menunggu sampai Available.
pub async fn codespace_create(repo: &str, token: &Option<String>) -> Result<String> {
    let output = gh_output(
        &[
            "codespace",
            "create",
            "--repo",
            repo,
            "--machine",
            CODESPACES_MACHINE,
            "--idle-timeout",
            "5m",
        ],
        token,
    )
    .await?;
    gh_stdout(output, "Buat codespace")?;
    for _ in 0..20 {
        tokio::time::sleep(Duration::from_secs(15)).await;
        if let Some(name) = codespace_find(repo, token).await? {
            return Ok(name);
        }
    }
    Err("Codespace masih dibuat setelah 5 menit; geser on lagi untuk memakai yang sudah ada".into())
}

/// Menjalankan perintah di codespace lewat `gh codespace ssh -- <perintah>`.
/// (Perintah HARUS setelah `--`: flag `-c` di gh artinya --codespace/nama,
/// bukan perintah; memakai `-c <perintah>` membuat gh mengira perintah itu
/// nama codespace dan gagal 404.)
pub async fn codespace_run(
    codespace: &str,
    command: &str,
    token: &Option<String>,
) -> Result<String> {
    let key = ensure_ssh_key()?;
    let mut gh = tokio::process::Command::new("gh");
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
    let mut reply = gh_stdout(output.clone(), "Perintah codespace")?;
    if !output.stderr.is_empty() {
        if !reply.is_empty() {
            reply.push('\n');
        }
        reply.push_str(String::from_utf8_lossy(&output.stderr).trim());
    }
    Ok(reply)
}

/// Mematikan codespace (tagihan core-hours berhenti, file tetap ada).
pub async fn codespace_stop(codespace: &str, token: &Option<String>) -> Result<()> {
    let output = gh_output(&["codespace", "stop", "--codespace", codespace], token).await?;
    gh_stdout(output, "Matikan codespace")?;
    Ok(())
}

/// Menyimpan PAT GitHub untuk gh (Secret Service, tidak pernah ke file).
pub async fn store_github_token(token: &str) -> Result<()> {
    use tokio::io::AsyncWriteExt;
    if token.trim().is_empty() || token.len() > 1024 {
        return Err("Token GitHub tidak valid".into());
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
        .map_err(|_| -> crate::Error {
            "Pasang libsecret-tools untuk menggunakan Secret Service".into()
        })?;
    child
        .stdin
        .take()
        .ok_or_else(|| -> crate::Error { "stdin tidak tersedia".into() })?
        .write_all(token.as_bytes())
        .await?;
    let status = child.wait().await?;
    if !status.success() {
        return Err("Gagal menyimpan token GitHub".into());
    }
    Ok(())
}

/// Membaca PAT GitHub dari Secret Service (kosong bila belum tersimpan).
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
        .map_err(|_| -> crate::Error {
            "Pasang libsecret-tools untuk menggunakan Secret Service".into()
        })?;
    if !output.status.success() {
        return Err("Token GitHub belum tersimpan".into());
    }
    let token = String::from_utf8(output.stdout)?.trim().to_owned();
    if token.is_empty() {
        return Err("Token GitHub belum tersimpan".into());
    }
    Ok(token)
}

// ---------------------------------------------------------------------------
// Kunci SSH aplikasi + eksekusi jarak jauh
// ---------------------------------------------------------------------------

/// Direktori data hybrid (di bawah direktori data aplikasi).
pub fn data_dir() -> Result<PathBuf> {
    Ok(crate::store::data_path()?.with_file_name("hybrid"))
}

/// Memastikan kunci ed25519 aplikasi ada; buat bila belum ada (0600).
pub fn ensure_ssh_key() -> Result<PathBuf> {
    let dir = data_dir()?;
    std::fs::create_dir_all(&dir)?;
    let private = dir.join("id_ed25519");
    if !private.exists() {
        let status = std::process::Command::new("ssh-keygen")
            .args(["-t", "ed25519", "-N", "", "-f"])
            .arg(&private)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()?;
        if !status.success() {
            return Err("Gagal membuat kunci SSH (ssh-keygen tidak tersedia?)".into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&private, std::fs::Permissions::from_mode(0o600))?;
        }
    }
    Ok(private)
}

/// Membaca kunci publik aplikasi untuk didaftarkan ke Cloud Shell.
pub fn public_key() -> Result<String> {
    let private = ensure_ssh_key()?;
    let mut pub_path = private.clone().into_os_string();
    pub_path.push(".pub");
    let key = std::fs::read_to_string(PathBuf::from(pub_path))?;
    Ok(key.trim().to_owned())
}

/// Mengutip satu argumen untuk shell jarak jauh.
pub fn shell_quote(arg: &str) -> String {
    format!("'{}'", arg.replace('\'', "'\\''"))
}

/// Menjalankan perintah lewat SSH langsung ke target cloud.
/// Mengembalikan stdout+stderr yang dipotong ke 64 KiB.
pub async fn run_remote(
    target: &HybridTarget,
    argv: &[String],
    timeout_secs: u64,
) -> Result<String> {
    if argv.is_empty()
        || argv.len() > 64
        || argv.iter().any(|s| s.contains('\0') || s.len() > 16384)
    {
        return Err("Argumen cloud tidak valid".into());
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
                gh_stdout(output, "Cari repo codespace")?
            }
        };
        let selected;
        let codespace = if codespace.is_empty() {
            selected = match codespace_find(&repo, &token).await? {
                Some(name) => name,
                None => codespace_create(&repo, &token).await?,
            };
            selected.as_str()
        } else {
            codespace.as_str()
        };
        let name = repo
            .rsplit('/')
            .next()
            .filter(|s| !s.is_empty() && *s != "." && *s != "..")
            .ok_or("Nama repo codespace tidak valid")?;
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
        target
            .key_path
            .to_str()
            .ok_or("Jalur kunci SSH tidak valid")?,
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
        return Err(format!("Perintah cloud gagal ({}): {}", output.status, short).into());
    }
    Ok(text.chars().take(64 * 1024).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifier_matches_router_table() {
        assert_eq!(classify("baca file main.rs", 0, 0), TaskLevel::Low);
        assert_eq!(classify("edit 2 baris di config", 0, 0), TaskLevel::Low);
        assert_eq!(classify("build proyek ini", 0, 0), TaskLevel::Medium);
        assert_eq!(classify("test satu file saja", 0, 0), TaskLevel::Medium);
        assert_eq!(
            classify("analisis beberapa file di modul ini", 0, 0),
            TaskLevel::Medium
        );
        assert_eq!(classify("audit seluruh repo ini", 0, 0), TaskLevel::High);
        assert_eq!(classify("jalankan cargo test", 0, 0), TaskLevel::High);
        assert_eq!(classify("apa saja", 4, 0), TaskLevel::High);
        assert_eq!(classify("cek", 1, 0), TaskLevel::Medium);
        assert_eq!(classify("tulis ringkasan", 0, 40_000), TaskLevel::High);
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
