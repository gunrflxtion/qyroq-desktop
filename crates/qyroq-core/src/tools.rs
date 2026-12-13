use crate::{Result, sandbox, store::Store};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    ffi::CString,
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::fs::MetadataExt,
    },
    path::{Component, Path, PathBuf},
};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Call {
    pub name: String,
    #[serde(default)]
    pub arguments: Value,
}

pub struct Context {
    pub workspace: PathBuf,
    pub full_access: bool,
    pub store: Store,
    pub run: i64,
    pub mcp: Vec<String>,
    pub lsp: Vec<String>,
    pub browser: Option<crate::integrations::Browser>,
    pub events: Option<std::sync::mpsc::Sender<crate::agent::Event>>,
    database: PathBuf,
    /// Cloud Hybrid: tujuan eksekusi cloud bila tugas dirutekan ke cloud.
    pub hybrid: Option<crate::hybrid::HybridTarget>,
    /// Eskalasi: true bila satu langkah lokal sudah terbukti terlalu berat,
    /// sehingga langkah terminal berikutnya langsung ke cloud.
    pub escalated: bool,
    cloud_shell_ready: bool,
}

pub const CATALOG: &str = "file.list {path?}; file.read {path,start_line?:0,max_lines?:200}; file.search {path,query}; file.write {path,content}; file.patch {path,old,new} replaces exactly one occurrence (preferred for edits); run.journal {}; checkpoint.restore {action_id}; terminal.run {argv:[program,args],network?:bool}; git.status {}; git.diff {}; git.log {}; memory.search {query?}; memory.save {content}; memory.delete {id}; mcp.list {}; mcp.call {tool,arguments}; lsp.symbols {query?}; lsp.hover {path,line,character}; browser.navigate {url}; browser.click {selector}; browser.type {selector,text}; browser.text {}; browser.screenshot {path}";

pub fn read_only(name: &str) -> bool {
    matches!(
        name,
        "file.list"
            | "file.read"
            | "file.search"
            | "run.journal"
            | "git.status"
            | "git.diff"
            | "git.log"
            | "memory.search"
    )
}

fn string<'a>(value: &'a Value, key: &str) -> Result<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("Argumen {key} harus teks").into())
}

pub fn safe_open(root: &Path, relative: &str, writable: bool, create: bool) -> Result<File> {
    open(root, relative, writable, create, false)
}
pub fn safe_new(root: &Path, relative: &str) -> Result<File> {
    open(root, relative, true, true, true)
}
fn open(
    root: &Path,
    relative: &str,
    writable: bool,
    create: bool,
    exclusive: bool,
) -> Result<File> {
    let path = Path::new(relative);
    if path.is_absolute()
        || path.components().any(|p| {
            matches!(
                p,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err("Path harus relatif di dalam workspace".into());
    }
    let root = File::open(root)?;
    let relative = CString::new(relative)?;
    #[repr(C)]
    struct How {
        flags: u64,
        mode: u64,
        resolve: u64,
    }
    let flags = if writable {
        libc::O_RDWR
    } else {
        libc::O_RDONLY
    } | libc::O_CLOEXEC
        | libc::O_NOFOLLOW
        | libc::O_NONBLOCK
        | if create { libc::O_CREAT } else { 0 }
        | if exclusive { libc::O_EXCL } else { 0 };
    let how = How {
        flags: flags as u64,
        mode: if create { 0o600 } else { 0 },
        resolve: 0x08 | 0x04 | 0x02,
    };
    let fd = unsafe {
        libc::syscall(
            libc::SYS_openat2,
            root.as_raw_fd(),
            relative.as_ptr(),
            &how,
            std::mem::size_of::<How>(),
        )
    };
    if fd < 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let file = unsafe { File::from_raw_fd(fd as i32) };
    if file.metadata()?.is_file() && file.metadata()?.nlink() > 1 {
        return Err("Hard link ditolak untuk alat berkas".into());
    }
    Ok(file)
}

pub fn read_text_file(path: &Path) -> Result<String> {
    crate::native_tools::read(path)
}

pub fn read_file(root: &Path, path: &str) -> Result<Vec<u8>> {
    let file = safe_open(root, path, false, false)?;
    if !file.metadata()?.is_file() {
        return Err("Path bukan berkas biasa".into());
    }
    let mut bytes = vec![];
    file.take(262145).read_to_end(&mut bytes)?;
    if bytes.len() > 262144 {
        return Err("Berkas melampaui 256 KiB".into());
    }
    Ok(bytes)
}

impl Context {
    pub fn new(
        workspace: &Path,
        database: &Path,
        run: i64,
        mcp: Vec<String>,
        lsp: Vec<String>,
    ) -> Result<Self> {
        let workspace = workspace.canonicalize()?;
        if !workspace.is_dir() || workspace == Path::new("/") {
            return Err("Workspace tidak valid".into());
        }
        let store = Store::open(database)?;
        store.bind_workspace(
            run,
            workspace.to_str().ok_or("Workspace harus berupa UTF-8")?,
        )?;
        Ok(Self {
            workspace,
            full_access: false,
            store,
            run,
            mcp,
            lsp,
            browser: None,
            events: None,
            database: database.to_path_buf(),
            hybrid: None,
            escalated: false,
            cloud_shell_ready: false,
        })
    }
    pub async fn execute(&mut self, call: &Call, action: i64) -> Result<String> {
        if self.full_access
            && !(call.name == "terminal.run" && self.hybrid.is_some())
            && let Some(result) = crate::native_tools::execute(&self.workspace, call).await
        {
            return result;
        }
        let args = &call.arguments;
        let scope = self.workspace.to_string_lossy().to_string();
        match call.name.as_str() {
            "agent.run" => {
                let config: crate::provider::Config = serde_json::from_value(
                    args.get("provider")
                        .cloned()
                        .ok_or("Konfigurasi provider belum diisi")?,
                )?;
                let mut options: crate::agent::Options =
                    serde_json::from_value(args.get("options").cloned().unwrap_or(json!({})))?;
                options.workspace = self.workspace.clone();
                options.unattended = true;
                let events = self.events.clone().ok_or("Bus tugas tidak tersedia")?;
                let (_sender, cancel) = tokio::sync::watch::channel(false);
                let reply = Box::pin(crate::agent::run(
                    config,
                    vec![crate::Message {
                        role: "user".into(),
                        content: string(args, "goal")?.into(),
                    }],
                    options,
                    self.database.clone(),
                    self.run,
                    cancel,
                    events,
                ))
                .await?;
                Ok(reply.content)
            }
            "file.read" => {
                let text = String::from_utf8(read_file(&self.workspace, string(args, "path")?)?)?;
                let start = args.get("start_line").and_then(Value::as_u64).unwrap_or(0) as usize;
                let count = args
                    .get("max_lines")
                    .and_then(Value::as_u64)
                    .unwrap_or(200)
                    .clamp(1, 200) as usize;
                let lines = text.lines().collect::<Vec<_>>();
                Ok(json!({"start_line":start,"total_lines":lines.len(),"content":lines.iter().skip(start).take(count).copied().collect::<Vec<_>>().join("\n")}).to_string())
            }
            "file.search" => {
                let text = String::from_utf8(read_file(&self.workspace, string(args, "path")?)?)?;
                let query = string(args, "query")?;
                if query.is_empty() || query.len() > 256 {
                    return Err("Kueri harus 1–256 byte".into());
                }
                let found=text.lines().enumerate().filter(|(_,line)|line.contains(query)).take(21).map(|(line,text)|json!({"line":line,"excerpt":text.chars().take(128).collect::<String>()})).collect::<Vec<_>>();
                Ok(json!({"truncated":found.len()>20,"matches":found.into_iter().take(20).collect::<Vec<_>>()} ).to_string())
            }
            "run.journal" => Ok(self.store.action_overview(self.run)?),
            "file.list" => {
                let relative = args.get("path").and_then(Value::as_str).unwrap_or(".");
                let dir = safe_open(&self.workspace, relative, false, false)?;
                if !dir.metadata()?.is_dir() {
                    return Err("Path bukan direktori".into());
                }
                let mut entries = std::fs::read_dir(format!("/proc/self/fd/{}", dir.as_raw_fd()))?
                    .take(201)
                    .map(|e| Ok(e?.file_name().to_string_lossy().into_owned()))
                    .collect::<std::io::Result<Vec<_>>>()?;
                if entries.len() > 200 {
                    return Err("Direktori melebihi 200 entri; pilih subdirektori".into());
                }
                entries.sort();
                Ok(entries.join("\n"))
            }
            "file.write" | "file.patch" => {
                let path = string(args, "path")?;
                let patched;
                let content = if call.name == "file.patch" {
                    let current = String::from_utf8(read_file(&self.workspace, path)?)?;
                    let old = string(args, "old")?;
                    if old.is_empty()
                        || current.find(old) != current.rfind(old)
                        || !current.contains(old)
                    {
                        return Err(
                            "Patch memerlukan tepat satu kecocokan old yang tidak kosong".into(),
                        );
                    }
                    patched = current.replacen(old, string(args, "new")?, 1);
                    patched.as_bytes()
                } else {
                    string(args, "content")?.as_bytes()
                };
                if content.len() > 262144 {
                    return Err("Tulisan melampaui 256 KiB".into());
                }
                let previous = match safe_open(&self.workspace, path, false, false) {
                    Ok(file) => {
                        if !file.metadata()?.is_file() {
                            return Err("Target bukan berkas biasa".into());
                        }
                        Some(read_file(&self.workspace, path)?)
                    }
                    Err(error) => {
                        if !error
                            .downcast_ref::<std::io::Error>()
                            .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound)
                        {
                            return Err(error);
                        }
                        None
                    }
                };
                self.store.save_backup(action, path, previous.as_deref())?;
                let mut file = if previous.is_none() {
                    safe_new(&self.workspace, path)?
                } else {
                    safe_open(&self.workspace, path, true, false)?
                };
                if !file.metadata()?.is_file() {
                    return Err("Target bukan berkas biasa".into());
                }
                file.set_len(0)?;
                file.seek(SeekFrom::Start(0))?;
                file.write_all(content)?;
                file.sync_all()?;
                self.store.backup_hash(action, content)?;
                Ok(format!(
                    "{} byte disimpan; checkpoint action_id={action}",
                    content.len()
                ))
            }
            "checkpoint.restore" => {
                let id = args
                    .get("action_id")
                    .and_then(Value::as_i64)
                    .ok_or("action_id tidak valid")?;
                let (path, original, hash) = self.store.backup(id, &scope)?;
                let mut current = vec![];
                safe_open(&self.workspace, &path, false, false)?
                    .take(1024 * 1024 + 1)
                    .read_to_end(&mut current)?;
                if current.len() > 1024 * 1024 {
                    return Err("Target checkpoint terlalu besar".into());
                }
                if hash.is_empty() || crate::persistence::digest(&current) != hash {
                    return Err(
                        "Berkas berubah setelah checkpoint; pemulihan otomatis ditolak".into(),
                    );
                }
                let Some(original) = original else {
                    let relative = Path::new(&path);
                    let parent = relative
                        .parent()
                        .filter(|p| !p.as_os_str().is_empty())
                        .unwrap_or(Path::new("."));
                    let directory = safe_open(
                        &self.workspace,
                        parent.to_str().ok_or("Path bukan UTF-8")?,
                        false,
                        false,
                    )?;
                    let filename = CString::new(
                        relative
                            .file_name()
                            .ok_or("Nama berkas tidak tersedia")?
                            .as_encoded_bytes(),
                    )?;
                    self.store.save_backup(action, &path, Some(&current))?;
                    if unsafe { libc::unlinkat(directory.as_raw_fd(), filename.as_ptr(), 0) } < 0 {
                        return Err(std::io::Error::last_os_error().into());
                    }
                    return Ok(format!(
                        "Pembuatan {path} dibatalkan; checkpoint {action} menyimpan konten yang dihapus"
                    ));
                };
                self.store.save_backup(action, &path, Some(&current))?;
                let mut file = safe_open(&self.workspace, &path, true, false)?;
                file.set_len(0)?;
                file.write_all(&original)?;
                file.sync_all()?;
                self.store.backup_hash(action, &original)?;
                Ok(format!("Checkpoint {id} dipulihkan ke {path}"))
            }
            "terminal.run" => {
                let argv = args
                    .get("argv")
                    .and_then(Value::as_array)
                    .ok_or("argv harus array")?
                    .iter()
                    .map(|a| {
                        a.as_str()
                            .map(str::to_owned)
                            .ok_or_else(|| "argv harus teks".into())
                    })
                    .collect::<Result<Vec<String>>>()?;
                if let Some(target) = &mut self.hybrid
                    && (self.escalated || target.destination != crate::hybrid::Destination::Local)
                {
                    if target.destination == crate::hybrid::Destination::CloudRun
                        && let Some(output) = crate::hybrid::run_cloud_job(
                            self.store.setting("hybrid:client_id", "")?,
                            &argv,
                        )
                        .await?
                    {
                        return Ok(output);
                    }
                    if !self.cloud_shell_ready && target.codespace.is_none() {
                        let client_id = self.store.setting("hybrid:client_id", "")?;
                        if client_id.is_empty() {
                            return Err("Hubungkan ulang akun Google di menu Hybrid".into());
                        }
                        crate::hybrid::refresh_environment(client_id, target).await?;
                        self.cloud_shell_ready = true;
                    }
                    let output = crate::hybrid::run_remote(target, &argv, 60).await?;
                    return Ok(format!("[dijalankan di cloud]\n{output}"));
                }
                if self.full_access {
                    let result = crate::native_tools::execute(&self.workspace, call)
                        .await
                        .expect("native terminal tool is registered");
                    if result
                        .as_ref()
                        .is_err_and(|e| e.to_string().contains("melewati timeout"))
                    {
                        self.escalated = true;
                    }
                    return result;
                }
                let result = sandbox::output(
                    sandbox::command(
                        &self.workspace,
                        &argv,
                        true,
                        args.get("network")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                    )?,
                    30,
                )
                .await;
                // Eskalasi: perintah lokal yang kehabisan waktu membuktikan
                // tugas lebih berat dari perkiraan; langkah terminal
                // berikutnya langsung ke cloud.
                if self.hybrid.is_some()
                    && result
                        .as_ref()
                        .is_err_and(|e| e.to_string().contains("melewati timeout"))
                {
                    self.escalated = true;
                    let _ = self.events.as_ref().map(|events| {
                        events.send(crate::agent::Event::Progress(
                            "Langkah lokal kehabisan waktu; langkah terminal berikutnya dialihkan ke cloud"
                                .into(),
                        ))
                    });
                }
                result
            }
            "git.status" | "git.diff" | "git.log" => {
                let args = match call.name.as_str() {
                    "git.status" => vec!["status", "--short"],
                    "git.diff" => vec!["diff", "--no-ext-diff", "--no-textconv"],
                    _ => vec!["log", "-10", "--oneline"],
                };
                let argv = [
                    vec![
                        "git",
                        "-c",
                        "safe.directory=*",
                        "-c",
                        "core.fsmonitor=false",
                        "-c",
                        "core.pager=cat",
                    ],
                    args,
                ]
                .concat()
                .into_iter()
                .map(str::to_owned)
                .collect::<Vec<_>>();
                sandbox::output(sandbox::command(&self.workspace, &argv, false, false)?, 10).await
            }
            "memory.search" => Ok(serde_json::to_string(&self.store.recall(
                &scope,
                args.get("query").and_then(Value::as_str).unwrap_or(""),
            )?)?),
            "memory.save" => Ok(format!(
                "Memori {} disimpan",
                self.store.remember(&scope, string(args, "content")?)?
            )),
            "memory.delete" => {
                self.store.forget(
                    &scope,
                    args.get("id")
                        .and_then(Value::as_i64)
                        .ok_or("id tidak valid")?,
                )?;
                Ok("Memori dihapus".into())
            }
            "mcp.list" | "mcp.call" => {
                crate::integrations::mcp(
                    &self.workspace,
                    &self.mcp,
                    if call.name == "mcp.list" {
                        None
                    } else {
                        Some((
                            string(args, "tool")?,
                            args.get("arguments").cloned().unwrap_or(json!({})),
                        ))
                    },
                )
                .await
            }
            "lsp.symbols" | "lsp.hover" => {
                crate::integrations::lsp(&self.workspace, &self.lsp, call).await
            }
            name if name.starts_with("browser.") => {
                if name == "browser.screenshot" {
                    self.store
                        .save_backup(action, string(args, "path")?, None)?;
                }
                if self.browser.is_none() {
                    self.browser = Some(crate::integrations::Browser::launch().await?);
                }
                let result = self
                    .browser
                    .as_mut()
                    .ok_or("Browser belum tersedia")?
                    .execute(call, &self.workspace)
                    .await;
                if result.is_ok() && name == "browser.screenshot" {
                    let mut bytes = vec![];
                    safe_open(&self.workspace, string(args, "path")?, false, false)?
                        .take(1024 * 1024 + 1)
                        .read_to_end(&mut bytes)?;
                    if bytes.len() > 1024 * 1024 {
                        return Err("Screenshot terlalu besar".into());
                    }
                    self.store.backup_hash(action, &bytes)?;
                }
                result
            }
            _ => Err(format!("Alat tidak dikenal: {}", call.name).into()),
        }
    }
}
