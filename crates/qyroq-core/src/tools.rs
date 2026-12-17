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
    pub(crate) documents: Vec<crate::attachments::Document>,
    pub workspace: PathBuf,
    pub full_access: bool,
    pub store: Store,
    pub run: i64,
    pub mcp: Vec<String>,
    pub lsp: Vec<String>,
    pub browser: Option<crate::integrations::Browser>,
    pub desktop_browser: bool,
    pub browser_session: crate::integrations::BrowserSession,
    pub(crate) requested_browser: bool,
    pub(crate) allowed_calls: std::collections::HashSet<String>,
    pub(crate) task_approvals: Vec<crate::agent::TaskApproval>,
    /// Tiered authorization untuk aksi run ini (Policy qyroq-obs).
    /// Dibuat default di `Context::new`; run mengisi tenggatnya dari
    /// `Options::timeout_secs`.
    pub(crate) policy: crate::policy::Policy,
    pub(crate) desktop_lease: Option<tokio::sync::MutexGuard<'static, ()>>,
    pub desktop: crate::desktop::Desktop,
    pub(crate) browser_fallback: bool,
    pub plugins: Vec<crate::plugins::Plugin>,
    pub events: Option<std::sync::mpsc::Sender<crate::agent::Event>>,
    database: PathBuf,
    /// Remote execution target for Cloud Hybrid commands.
    pub hybrid: Option<crate::hybrid::HybridTarget>,
    /// Keep routing terminal steps to the cloud after a local timeout.
    pub escalated: bool,
    pub(crate) codespace_lease: Option<crate::hybrid::Lease>,
    cloud_shell_ready: bool,
}

pub const CATALOG: &str = "file.list {path?}; file.read {path,start_line?:0,max_lines?:200}; file.search {path,query}; file.write {path,content}; report.pdf {path,content} creates a new workspace PDF from plain text; file.patch {path,old,new} replaces exactly one occurrence (preferred for edits); run.journal {}; checkpoint.restore {action_id}; terminal.run {argv:[program,args],network?:bool}; git.status {}; git.diff {}; git.log {}; memory.search {query?}; memory.save {content}; memory.delete {id}; skill.add {url, name?} fetches a skill (SKILL.md) from a GitHub link (a file, a folder, or a repo) or any direct markdown URL and adds it to this agent's own skills; the name is derived from the link unless name is given; mcp.list {}; mcp.call {tool,arguments}; lsp.symbols {query?}; lsp.hover {path,line,character}; lsp.definition {path,line,character}; lsp.completion {path,line,character}; lsp.diagnostics {path}; browser.navigate {url}; browser.click {selector}; browser.network {} approved localhost same-origin status and duration only; browser.fields {} lists editable fields and CSS selectors; browser.type {selector,text} fills one field; browser.text {selector?}; browser.wait {selector}; browser.screenshot {path}; browser.import_cookies {source:\"firefox\",domains?:[\"x.com\"]} imports sign-in cookies from Firefox into the browser, all sites when domains is empty";

pub fn read_only(name: &str) -> bool {
    matches!(
        name,
        "skill.read"
            | "attachment.read"
            | "file.list"
            | "desktop.apps"
            | "file.read"
            | "file.search"
            | "run.journal"
            | "plugin.list"
            | "git.status"
            | "git.diff"
            | "git.log"
            | "memory.search"
            | "lsp.symbols"
            | "lsp.hover"
            | "lsp.definition"
            | "lsp.completion"
            | "lsp.diagnostics"
    )
}

fn string<'a>(value: &'a Value, key: &str) -> Result<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("Argument {key} must be a string").into())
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
        return Err("Use a path relative to the workspace".into());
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
        return Err("File tools reject hard links".into());
    }
    Ok(file)
}

pub fn read_text_file(path: &Path) -> Result<String> {
    crate::native_tools::read(path)
}

pub fn read_file(root: &Path, path: &str) -> Result<Vec<u8>> {
    let file = safe_open(root, path, false, false)?;
    if !file.metadata()?.is_file() {
        return Err("The path must refer to a regular file".into());
    }
    let mut bytes = vec![];
    file.take(262145).read_to_end(&mut bytes)?;
    if bytes.len() > 262144 {
        return Err("File exceeds 256 KiB".into());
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
            return Err("Invalid workspace".into());
        }
        let store = Store::open(database)?;
        store.bind_workspace(
            run,
            workspace
                .to_str()
                .ok_or("The workspace path must use UTF-8")?,
        )?;
        Ok(Self {
            workspace,
            full_access: false,
            documents: vec![],
            store,
            run,
            mcp,
            lsp,
            browser: None,
            desktop_browser: false,
            browser_session: crate::integrations::BrowserSession::Temporary,
            requested_browser: false,
            allowed_calls: Default::default(),
            task_approvals: Vec::new(),
            policy: crate::policy::Policy::default(),
            desktop_lease: None,
            desktop: crate::desktop::Desktop::default(),
            browser_fallback: false,
            plugins: vec![],
            events: None,
            database: database.to_path_buf(),
            hybrid: None,
            escalated: false,
            codespace_lease: None,
            cloud_shell_ready: false,
        })
    }
    pub async fn execute(&mut self, call: &Call, action: i64) -> Result<String> {
        if matches!(call.name.as_str(), "file.read" | "file.search") {
            use std::os::unix::fs::{FileExt, OpenOptionsExt};
            let path = string(&call.arguments, "path")?;
            let file = if self.full_access {
                File::options()
                    .read(true)
                    .custom_flags(libc::O_NONBLOCK)
                    .open(self.workspace.join(path))?
            } else {
                safe_open(&self.workspace, path, false, false)?
            };
            let meta = file.metadata()?;
            if !meta.is_file() {
                return Err("Expected a regular file".into());
            }
            let mut header = [0; 4];
            let zip = file.read_at(&mut header, 0)? == 4
                && matches!(&header, b"PK\x03\x04" | b"PK\x05\x06");
            if zip || meta.len() > 262144 || call.arguments.get("offset").is_some() {
                let doc = crate::attachments::Document::new(file, zip)?;
                let args = call.arguments.clone();
                return tokio::task::spawn_blocking(move || doc.page(&args)).await?;
            }
        }
        let checkpointed =
            if self.full_access && matches!(call.name.as_str(), "file.write" | "file.patch") {
                crate::checkpoints::workspace_write(&self.workspace, call)?
            } else {
                None
            };
        let checkpointed_write = checkpointed.is_some();
        let call = checkpointed.as_ref().unwrap_or(call);
        if self.full_access
            && !checkpointed_write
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
                        .ok_or("Configure a provider first")?,
                )?;
                let mut options: crate::agent::Options =
                    serde_json::from_value(args.get("options").cloned().unwrap_or(json!({})))?;
                options.workspace = self.workspace.clone();
                options.unattended = true;
                let events = self
                    .events
                    .clone()
                    .ok_or("The task event channel is unavailable")?;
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
                    return Err("The query must be 1–256 bytes".into());
                }
                let found=text.lines().enumerate().filter(|(_,line)|line.contains(query)).take(21).map(|(line,text)|json!({"line":line,"excerpt":text.chars().take(128).collect::<String>()})).collect::<Vec<_>>();
                Ok(json!({"truncated":found.len()>20,"matches":found.into_iter().take(20).collect::<Vec<_>>()} ).to_string())
            }
            "run.journal" => {
                let overview = self.store.action_overview(self.run)?;
                let task = crate::taskfile::read(&self.workspace, self.run).unwrap_or_default();
                if task.trim().is_empty() {
                    Ok(overview)
                } else {
                    Ok(format!("Task file:\n{task}\nAction journal:\n{overview}"))
                }
            }
            "file.list" => {
                let relative = args.get("path").and_then(Value::as_str).unwrap_or(".");
                let dir = safe_open(&self.workspace, relative, false, false)?;
                if !dir.metadata()?.is_dir() {
                    return Err("The path must refer to a directory".into());
                }
                let mut entries = std::fs::read_dir(format!("/proc/self/fd/{}", dir.as_raw_fd()))?
                    .take(201)
                    .map(|e| Ok(e?.file_name().to_string_lossy().into_owned()))
                    .collect::<std::io::Result<Vec<_>>>()?;
                if entries.len() > 200 {
                    return Err("The directory exceeds 200 entries. Choose a subdirectory.".into());
                }
                entries.sort();
                Ok(entries.join("\n"))
            }
            "file.write" | "file.patch" | "report.pdf" => {
                let path = string(args, "path")?;
                let patched;
                let pdf;
                let content = if call.name == "report.pdf" {
                    if !path.ends_with(".pdf") {
                        return Err("Choose a .pdf path".into());
                    }
                    pdf = crate::report::render(string(args, "content")?).await?;
                    pdf.as_slice()
                } else if call.name == "file.patch" {
                    let current = String::from_utf8(read_file(&self.workspace, path)?)?;
                    let old = string(args, "old")?;
                    if old.is_empty()
                        || current.find(old) != current.rfind(old)
                        || !current.contains(old)
                    {
                        return Err(
                            "The patch requires exactly one match for a nonempty old fragment"
                                .into(),
                        );
                    }
                    patched = current.replacen(old, string(args, "new")?, 1);
                    patched.as_bytes()
                } else {
                    string(args, "content")?.as_bytes()
                };
                if content.len() > 262144 {
                    return Err("Write exceeds 256 KiB".into());
                }
                let previous = match safe_open(&self.workspace, path, false, false) {
                    Ok(file) => {
                        if !file.metadata()?.is_file() {
                            return Err("The target must be a regular file".into());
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
                if call.name == "report.pdf" && previous.is_some() {
                    return Err("Report already exists. Choose a new name.".into());
                }
                self.store.save_backup(action, path, previous.as_deref())?;
                self.store.backup_hash(action, content)?;
                let mut file = if previous.is_none() {
                    safe_new(&self.workspace, path)?
                } else {
                    safe_open(&self.workspace, path, true, false)?
                };
                if !file.metadata()?.is_file() {
                    return Err("The target must be a regular file".into());
                }
                file.set_len(0)?;
                file.seek(SeekFrom::Start(0))?;
                file.write_all(content)?;
                file.sync_all()?;
                if read_file(&self.workspace, path)? != content {
                    return Err("File changed during verification. Inspect the checkpoint.".into());
                }
                Ok(format!(
                    "Saved {} bytes. Checkpoint action_id={action}",
                    content.len()
                ))
            }
            "checkpoint.restore" => {
                let id = args
                    .get("action_id")
                    .and_then(Value::as_i64)
                    .ok_or("Invalid action ID")?;
                crate::checkpoints::restore_file(&self.store, &self.workspace, id, action)
            }
            "terminal.run" => {
                let argv = args
                    .get("argv")
                    .and_then(Value::as_array)
                    .ok_or("argv must be an array")?
                    .iter()
                    .map(|a| {
                        a.as_str()
                            .map(str::to_owned)
                            .ok_or_else(|| "argv entries must be strings".into())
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
                    if target.codespace.is_some() && self.codespace_lease.is_none() {
                        self.codespace_lease = Some(crate::hybrid::Lease::acquire(target).await?);
                    }
                    if !self.cloud_shell_ready && target.codespace.is_none() {
                        let client_id = self.store.setting("hybrid:client_id", "")?;
                        if client_id.is_empty() {
                            return Err("Reconnect your Google account in Hybrid".into());
                        }
                        crate::hybrid::refresh_environment(client_id, target).await?;
                        self.cloud_shell_ready = true;
                    }
                    let output = crate::hybrid::run_remote(target, &argv, 60).await?;
                    return Ok(format!("[ran in the cloud]\n{output}"));
                }
                if self.full_access {
                    let result = crate::native_tools::execute(&self.workspace, call)
                        .await
                        .expect("native terminal tool is registered");
                    if result
                        .as_ref()
                        .is_err_and(|e| e.to_string().contains("timed out"))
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
                // A local timeout routes subsequent terminal steps to the cloud.
                if self.hybrid.is_some()
                    && result
                        .as_ref()
                        .is_err_and(|e| e.to_string().contains("timed out"))
                {
                    self.escalated = true;
                    let _ = self.events.as_ref().map(|events| {
                        events.send(crate::agent::Event::Progress(
                            "The local step timed out. Subsequent terminal steps will run in the cloud."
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
                "Saved memory entry {}",
                self.store.remember(&scope, string(args, "content")?)?
            )),
            "memory.delete" => {
                self.store.forget(
                    &scope,
                    args.get("id").and_then(Value::as_i64).ok_or("Invalid ID")?,
                )?;
                Ok("Memory entry deleted".into())
            }
            "skill.learn" if self.desktop_browser => {
                let name = string(args, "name")?;
                let content = string(args, "content")?;
                if content.trim().is_empty() || content.len() > 4096 {
                    return Err("Provide a procedure of 1–4096 bytes".into());
                }
                let session = self.store.session_for_run(self.run)?;
                let tx = self.store.0.unchecked_transaction()?;
                if crate::agent_files::list_skills(&self.store, session)?
                    .iter()
                    .any(|n| n == name)
                {
                    return Err("Choose a new skill name".into());
                }
                crate::agent_files::save_skill(&self.store, session, name, content)?;
                tx.commit()?;
                Ok(format!("Saved skill {name} for future tasks in this chat"))
            }
            "attachment.read" | "skill.bundle" => {
                let id = args["id"]
                    .as_u64()
                    .and_then(|n| usize::try_from(n).ok())
                    .ok_or("Invalid document id")?;
                let doc = self
                    .documents
                    .get(id)
                    .ok_or("No such attachment in this run")?
                    .clone();
                if call.name == "attachment.read" {
                    let request = args.clone();
                    return tokio::task::spawn_blocking(move || doc.page(&request)).await?;
                }
                let skills = tokio::task::spawn_blocking(move || doc.skills()).await??;
                crate::skill_import::install(
                    &self.store,
                    self.store.session_for_run(self.run)?,
                    skills,
                )
            }
            "skill.read" => {
                let session = self.store.session_for_run(self.run)?;
                let text =
                    crate::agent_files::load_skill(&self.store, session, string(args, "name")?)?;
                let offset = args["offset"].as_u64().unwrap_or_default() as usize;
                let rest = text
                    .get(offset..)
                    .filter(|s| !s.is_empty())
                    .ok_or("Unknown skill or invalid offset")?;
                let n = rest.floor_char_boundary(4096);
                Ok(format!(
                    "next_offset={}\n{}",
                    if n < rest.len() {
                        (offset + n).to_string()
                    } else {
                        "end".into()
                    },
                    &rest[..n]
                ))
            }
            "skill.add" => {
                let url = string(args, "url")?;
                let name = args.get("name").and_then(Value::as_str);
                let session = self.store.session_for_run(self.run)?;
                if session == 0 {
                    return Err(
                        "This run has no agent session; add skills from the desktop app's Agent Setting panel."
                            .into(),
                    );
                }
                if name.is_none()
                    && let Some(repo) = crate::skill_import::github_repo(url)
                {
                    let bundle = crate::skill_import::repository_skills(&repo).await?;
                    return crate::skill_import::install(&self.store, session, bundle);
                }
                let (source, content) = crate::skill_import::fetch(url).await?;
                let name = crate::skill_import::derive_name(url, name)?;
                crate::agent_files::save_skill(&self.store, session, &name, &content)?;
                Ok(json!({"skill": name, "source": source, "bytes": content.len(), "note": "Added to this agent's skills. It is listed in Agent Setting > Skills."}).to_string())
            }
            "plugin.list" => Ok(serde_json::to_string(
                &self
                    .plugins
                    .iter()
                    .filter(|plugin| plugin.enabled)
                    .map(|plugin| &plugin.name)
                    .collect::<Vec<_>>(),
            )?),
            "plugin.tools" | "plugin.call" => {
                let name = string(args, "plugin")?;
                let plugin = self
                    .plugins
                    .iter()
                    .find(|plugin| plugin.enabled && plugin.name == name)
                    .ok_or("Plugin is missing or disabled.")?;
                let invocation = if call.name == "plugin.call" {
                    Some((
                        string(args, "tool")?,
                        args.get("arguments").cloned().unwrap_or(json!({})),
                    ))
                } else {
                    None
                };
                crate::integrations::mcp(&self.workspace, &plugin.argv, invocation).await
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
            "lsp.symbols" | "lsp.hover" | "lsp.definition" | "lsp.completion"
            | "lsp.diagnostics" => crate::integrations::lsp(&self.workspace, &self.lsp, call).await,
            name if name.starts_with("desktop.") && self.desktop_browser => {
                if name == "desktop.open"
                    && self.browser_session == crate::integrations::BrowserSession::Temporary
                    && [
                        "chrome",
                        "firefox",
                        "chromium",
                        "chromium-browser",
                        "brave-browser",
                        "microsoft-edge",
                        "browser",
                    ]
                    .iter()
                    .any(|id| {
                        crate::desktop::app_matches(id, args["app"].as_str().unwrap_or_default())
                    })
                {
                    return Err(
                        "Use browser.navigate inside Qyroq or select Import Browser in Settings."
                            .into(),
                    );
                }
                self.desktop.execute(call).await
            }
            name if name.starts_with("browser.") => {
                if let crate::integrations::BrowserSession::Shared(key) = self.browser_session {
                    if !self.desktop_browser || !args.as_object().is_some_and(|a| a.is_empty()) {
                        return Err(
                            "Use browser.text {} or browser.network {} for a shared tab.".into(),
                        );
                    }
                    return crate::shared_tab::request(key, name).await;
                }
                if name == "browser.screenshot" {
                    self.store
                        .save_backup(action, string(args, "path")?, None)?;
                }
                if self.browser.is_none() {
                    let session = self.browser_session;
                    let browser =
                        crate::integrations::Browser::open(session, self.desktop_browser).await;
                    self.browser = Some(match browser {
                        Ok(browser) => browser,
                        Err(error)
                            if name == "browser.navigate"
                                && matches!(
                                    session,
                                    crate::integrations::BrowserSession::Chrome
                                        | crate::integrations::BrowserSession::Firefox(_)
                                )
                                && !self.desktop_browser =>
                        {
                            let browser = crate::integrations::Browser::launch(
                                self.desktop_browser,
                            )
                            .await
                            .map_err(|fallback| {
                                format!("Signed-in browser: {error}. Temporary browser: {fallback}")
                            })?;
                            self.browser_fallback = true;
                            browser
                        }
                        Err(error) => return Err(error),
                    });
                }
                let result = self
                    .browser
                    .as_mut()
                    .ok_or("The browser is unavailable")?
                    .execute(call, &self.workspace)
                    .await;
                if self.desktop_browser
                    && self.browser_session == crate::integrations::BrowserSession::Temporary
                    && matches!(name, "browser.navigate" | "browser.text" | "browser.click")
                    && let (Ok(output), Some(events), Some(browser)) =
                        (&result, &self.events, &mut self.browser)
                {
                    let _ = events.send(crate::agent::Event::BrowserPreview(
                        output.chars().take(16384).collect(),
                        browser.preview_jpeg().await,
                    ));
                }
                if name == "browser.navigate"
                    && self.desktop_browser
                    && let (Err(error), Some(events)) = (&result, &self.events)
                {
                    let _ =
                        events.send(crate::agent::Event::BrowserPreview(error.to_string(), None));
                }
                if result.is_ok() && name == "browser.screenshot" {
                    let mut bytes = vec![];
                    safe_open(&self.workspace, string(args, "path")?, false, false)?
                        .take(1024 * 1024 + 1)
                        .read_to_end(&mut bytes)?;
                    if bytes.len() > 1024 * 1024 {
                        return Err("Screenshot exceeds its size limit".into());
                    }
                    self.store.backup_hash(action, &bytes)?;
                }
                if self.browser_fallback {
                    result.map(|output| format!("Temporary profile in use. The signed-in browser could not be reached. Account access is unavailable. {output}"))
                } else if self.browser_session != crate::integrations::BrowserSession::Temporary
                    && name == "browser.navigate"
                {
                    result.map(|output| {
                        format!("{} tab is active. {output}", self.browser_session.label())
                    })
                } else {
                    result
                }
            }
            _ => Err(format!("Unknown tool: {}", call.name).into()),
        }
    }
}
