use crate::{
    Result,
    agent::{self, Event},
    provider::Reply,
    store::Store,
    tools::{Call, Context},
};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::mpsc::Sender,
};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub id: String,
    #[serde(default)]
    pub after: Vec<String>,
    pub tool: Call,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Workflow {
    pub name: String,
    pub workspace: PathBuf,
    pub steps: Vec<Step>,
    #[serde(default)]
    pub mcp: Vec<String>,
    #[serde(default)]
    pub lsp: Vec<String>,
}
impl Workflow {
    pub fn order(&self) -> Result<Vec<usize>> {
        if self.name.trim().is_empty()
            || self.name.len() > 128
            || self.steps.is_empty()
            || self.steps.len() > 32
        {
            return Err("A workflow needs a name and 1–32 steps".into());
        }
        let mut ids = HashSet::new();
        for step in &self.steps {
            if step.id.is_empty() || !ids.insert(step.id.clone()) {
                return Err("Step IDs must be unique and nonempty".into());
            }
        }
        if self
            .steps
            .iter()
            .any(|step| step.after.iter().any(|id| !ids.contains(id)))
        {
            return Err("A workflow dependency is missing".into());
        }
        let mut done = HashSet::new();
        let mut order = vec![];
        while order.len() < self.steps.len() {
            let before = order.len();
            for (index, step) in self.steps.iter().enumerate() {
                if !done.contains(&step.id) && step.after.iter().all(|id| done.contains(id)) {
                    done.insert(step.id.clone());
                    order.push(index);
                }
            }
            if order.len() == before {
                return Err("The workflow contains a dependency cycle".into());
            }
        }
        Ok(order)
    }
}
#[derive(Debug, Clone, Default)]
pub struct Schedule {
    pub calendar: String,
    pub enabled: bool,
}

#[derive(Debug, Clone)]
pub struct LastRun {
    pub state: String,
    pub detail: String,
    pub actions: Vec<String>,
    pub needs_review: bool,
}

impl Store {
    pub fn acknowledge_workflow(&self, id: i64) -> Result<()> {
        self.recover()?;
        let run = self
            .setting(&format!("workflow:last:{id}"), "")?
            .parse::<i64>()?;
        let running: bool =
            self.0
                .query_row("SELECT state='running' FROM runs WHERE id=?", [run], |r| {
                    r.get(0)
                })?;
        if running {
            return Err("The workflow is still running".into());
        }
        self.0.execute("UPDATE actions SET state='reviewed',output=output||char(10)||'The user reviewed the action and allowed the next run.' WHERE run_id=? AND state='uncertain'",[run])?;
        Ok(())
    }
    pub fn save_workflow(&self, workflow: &Workflow, approved: bool) -> Result<i64> {
        let workflow = validated(workflow)?;
        self.0.execute(
            "INSERT INTO workflows(name,workspace,spec,approved) VALUES (?,?,?,?)",
            params![
                workflow.name,
                workflow.workspace.to_string_lossy(),
                serde_json::to_string(&workflow)?,
                approved
            ],
        )?;
        Ok(self.0.last_insert_rowid())
    }
    pub fn update_workflow(&self, id: i64, workflow: &Workflow) -> Result<()> {
        let workflow = validated(workflow)?;
        self.recover()?;
        let holder: Option<(u32, String)> = self
            .0
            .query_row(
                "SELECT pid,identity FROM workflow_locks WHERE workflow_id=?",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        if let Some((pid, identity)) = holder
            && crate::persistence::process_identity(pid).as_ref() != Some(&identity)
        {
            self.0.execute(
                "DELETE FROM workflow_locks WHERE workflow_id=? AND identity=?",
                params![id, identity],
            )?;
        }
        let changed = self.0.execute(
            "UPDATE workflows SET name=?2,workspace=?3,spec=?4,approved=1
             WHERE id=?1 AND NOT EXISTS (SELECT 1 FROM schedules WHERE workflow_id=?1 AND enabled=1)
               AND NOT EXISTS (SELECT 1 FROM workflow_locks WHERE workflow_id=?1)",
            params![
                id,
                workflow.name,
                workflow.workspace.to_string_lossy(),
                serde_json::to_string(&workflow)?
            ],
        )?;
        if changed == 0 {
            return Err("Disable the schedule and wait for any active run before editing.".into());
        }
        Ok(())
    }

    pub fn workflow_schedule(&self, id: i64) -> Result<Schedule> {
        Ok(self
            .0
            .query_row(
                "SELECT calendar,enabled FROM schedules WHERE workflow_id=?",
                [id],
                |row| {
                    Ok(Schedule {
                        calendar: row.get(0)?,
                        enabled: row.get(1)?,
                    })
                },
            )
            .optional()?
            .unwrap_or_default())
    }

    pub fn workflow_last_run(&self, id: i64) -> Result<Option<LastRun>> {
        let Ok(run) = self
            .setting(&format!("workflow:last:{id}"), "")?
            .parse::<i64>()
        else {
            return Ok(None);
        };
        let Some((state, detail)) = self
            .0
            .query_row("SELECT state,detail FROM runs WHERE id=?", [run], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .optional()?
        else {
            return Ok(None);
        };
        let needs_review = self.0.query_row(
            "SELECT EXISTS(SELECT 1 FROM actions WHERE run_id=? AND state='uncertain')",
            [run],
            |row| row.get(0),
        )?;
        Ok(Some(LastRun {
            state,
            detail,
            actions: self
                .0
                .prepare(
                    "SELECT tool||' · '||state||char(10)||substr(output,1,8192)
                 FROM actions WHERE run_id=? ORDER BY id LIMIT 32",
                )?
                .query_map([run], |row| row.get(0))?
                .collect::<std::result::Result<_, _>>()?,
            needs_review,
        }))
    }

    pub fn workflows(&self) -> Result<Vec<(i64, String)>> {
        Ok(self
            .0
            .prepare("SELECT id,name FROM workflows ORDER BY id DESC")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<std::result::Result<_, _>>()?)
    }
    pub fn workflow(&self, id: i64) -> Result<(Workflow, bool)> {
        let (spec, approved): (String, bool) = self.0.query_row(
            "SELECT spec,approved FROM workflows WHERE id=?",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok((serde_json::from_str(&spec)?, approved))
    }
}

fn validated(workflow: &Workflow) -> Result<Workflow> {
    workflow.order()?;
    let workspace = workflow.workspace.canonicalize()?;
    if !workspace.is_dir() || workspace == Path::new("/") {
        return Err("Invalid workspace".into());
    }
    let mut workflow = workflow.clone();
    workflow.workspace = workspace;
    Ok(workflow)
}

pub async fn run(database: &Path, id: i64, events: Sender<Event>) -> Result<Reply> {
    run_inner(database, id, events, None, false).await
}
async fn run_inner(
    database: &Path,
    id: i64,
    events: Sender<Event>,
    tracked: Option<std::sync::Arc<std::sync::atomic::AtomicI64>>,
    scheduled: bool,
) -> Result<Reply> {
    let store = Store::open(database)?;
    store.recover()?;
    let _lock = WorkflowLock::acquire(database, id)?;
    if scheduled && !store.workflow_schedule(id)?.enabled {
        return Ok(Reply {
            content: "Schedule disabled.".into(),
            input_tokens: 0,
            output_tokens: 0,
            metered: true,
        });
    }
    let (workflow, approved) = store.workflow(id)?;
    if !approved {
        return Err("This workflow has not been approved for unattended execution".into());
    }
    let key = format!("workflow:last:{id}");
    let last = store.setting(&key, "")?.parse::<i64>().ok();
    if let Some(last) = last {
        let uncertain: u32 = store.0.query_row(
            "SELECT count(*) FROM actions WHERE run_id=? AND state IN ('started','uncertain')",
            [last],
            |r| r.get(0),
        )?;
        let running: bool = store.0.query_row(
            "SELECT EXISTS (SELECT 1 FROM runs WHERE id=? AND state='running')",
            [last],
            |row| row.get(0),
        )?;
        if uncertain > 0 || running {
            return Err("A previous workflow run is active or contains uncertain actions. Review the journal first.".into());
        }
    }
    let order = workflow.order()?;
    let previous_session = if let Some(last) = last {
        store
            .0
            .query_row("SELECT session_id FROM runs WHERE id=?", [last], |row| {
                row.get(0)
            })
            .optional()?
    } else {
        None
    };
    let session = match previous_session {
        Some(id) => id,
        None => store.create_session()?,
    };
    store.set_setting(
        &format!("workspace:{session}"),
        &workflow.workspace.to_string_lossy(),
    )?;
    let run = store.begin_run(session, &format!("Workflow: {}", workflow.name))?;
    if let Some(tracked) = tracked {
        tracked.store(run, std::sync::atomic::Ordering::SeqCst);
    }
    store.set_setting(&key, &run.to_string())?;
    let result = tokio::time::timeout(std::time::Duration::from_secs(600), async {
        let mut context = Context::new(
            &workflow.workspace,
            database,
            run,
            workflow.mcp.clone(),
            workflow.lsp.clone(),
        )?;
        for index in order {
            let step = &workflow.steps[index];
            let _ = events.send(Event::Progress(format!(
                "Workflow {}: {}",
                workflow.name, step.id
            )));
            let output = agent::perform(&mut context, &step.tool, false, true, &events).await?;
            if output.starts_with("TOOL FAILED:")
                || (output.starts_with("exit=") && !output.starts_with("exit=0\n"))
            {
                return Err::<_, crate::Error>(format!("Step {} failed: {output}", step.id).into());
            }
        }
        Ok(Reply {
            content: format!(
                "Workflow {} completed. {} actions were recorded in the journal.",
                workflow.name,
                context.store.action_count(run)?
            ),
            input_tokens: 0,
            output_tokens: 0,
            metered: true,
        })
    })
    .await
    .map_err(|_| -> crate::Error { "The workflow timed out after 600 seconds".into() })
    .and_then(|r| r);
    match &result {
        Ok(reply) => store.complete_run(run, reply)?,
        Err(error) => {
            store.0.execute(
                "UPDATE actions SET state='uncertain' WHERE run_id=? AND state='started'",
                [run],
            )?;
            store.fail_run(run, false, &error.to_string())?;
        }
    }
    result
}

struct WorkflowLock {
    store: Store,
    id: i64,
    identity: String,
}
impl WorkflowLock {
    fn acquire(database: &Path, id: i64) -> Result<Self> {
        let store = Store::open(database)?;
        let identity = crate::persistence::process_identity(std::process::id())
            .ok_or("Process identity unavailable")?;
        for _ in 0..2 {
            if store.0.execute(
                "INSERT OR IGNORE INTO workflow_locks VALUES (?,?,?)",
                params![id, std::process::id(), identity],
            )? > 0
            {
                return Ok(Self {
                    store,
                    id,
                    identity,
                });
            }
            let (pid, old): (u32, String) = store.0.query_row(
                "SELECT pid,identity FROM workflow_locks WHERE workflow_id=?",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            if crate::persistence::process_identity(pid).as_ref() == Some(&old) {
                return Err("This workflow is already running".into());
            }
            store.0.execute(
                "DELETE FROM workflow_locks WHERE workflow_id=? AND identity=?",
                params![id, old],
            )?;
        }
        Err("Could not lock the workflow".into())
    }
}
impl Drop for WorkflowLock {
    fn drop(&mut self) {
        let _ = self.store.0.execute(
            "DELETE FROM workflow_locks WHERE workflow_id=? AND identity=?",
            params![self.id, self.identity],
        );
    }
}

pub async fn run_cancel(
    database: &Path,
    id: i64,
    events: Sender<Event>,
    mut cancel: tokio::sync::watch::Receiver<bool>,
) -> Result<Reply> {
    let tracked = std::sync::Arc::new(std::sync::atomic::AtomicI64::new(0));
    tokio::select! {result=run_inner(database,id,events,Some(tracked.clone()),false)=>result,_=cancel.changed()=>{
        let store=Store::open(database)?;
        let run=tracked.load(std::sync::atomic::Ordering::SeqCst);
        if run>0{store.0.execute("UPDATE actions SET state='uncertain' WHERE run_id=? AND state='started'",[run])?;store.fail_run(run,true,"Workflow cancelled. Review the journal before retrying.")?;}
        Err("Workflow cancelled".into())
    }}
}

pub fn unit_name(database: &Path, id: i64) -> Result<String> {
    if id <= 0 {
        return Err("Invalid workflow ID".into());
    }
    let hash = crate::persistence::digest(database.canonicalize()?.as_os_str().as_encoded_bytes());
    Ok(format!("qyroq-{}-workflow-{id}", &hash[..12]))
}

#[cfg(windows)]
#[path = "windows/schedule.rs"]
mod windows_schedule;
#[cfg(windows)]
pub use windows_schedule::schedule;
#[cfg(unix)]
pub async fn schedule(
    database: &Path,
    id: i64,
    calendar: &str,
    enabled: bool,
    executable: &Path,
) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let database = database.canonicalize()?;
    let store = Store::open(&database)?;
    let previous = store.workflow_schedule(id)?;
    if enabled && previous.enabled {
        if calendar == previous.calendar {
            return Ok(());
        }
        return Err("Disable the schedule before changing its calendar.".into());
    }
    let (_, approved) = store.workflow(id)?;
    if !approved {
        return Err("Approve all workflow steps before scheduling".into());
    }
    if enabled
        && (calendar.is_empty()
            || calendar.len() > 128
            || calendar.contains(['\n', '\r', '%', '\0']))
    {
        return Err("Invalid OnCalendar expression".into());
    }
    let name = unit_name(&database, id)?;
    let home = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .ok_or("HOME is unavailable")?;
    let directory = home.join("systemd/user");
    std::fs::create_dir_all(&directory)?;
    if enabled {
        let status = tokio::process::Command::new("systemd-analyze")
            .args(["calendar", "--", calendar])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .await?;
        if !status.success() {
            return Err("systemd rejected the OnCalendar expression".into());
        }
        let quote = |path: &Path| -> Result<String> {
            let s = path.to_str().ok_or("The path must use UTF-8")?;
            if s.contains(['\n', '\r', '%', '\0']) {
                return Err("Invalid systemd unit path".into());
            }
            Ok(format!(
                "\"{}\"",
                s.replace('\\', "\\\\").replace('"', "\\\"")
            ))
        };
        let data_home = database
            .parent()
            .and_then(Path::parent)
            .ok_or("Invalid database path")?;
        if database.file_name().and_then(|n| n.to_str()) != Some("qyroq.db")
            || database
                .parent()
                .and_then(Path::file_name)
                .and_then(|n| n.to_str())
                != Some("qyroq")
        {
            return Err("The scheduler requires the XDG qyroq/qyroq.db layout".into());
        }
        quote(data_home)?;
        let service = format!(
            "[Unit]\nDescription=Qyroq workflow {id}\n[Service]\nType=oneshot\nExecStart=:{} --run-scheduled-workflow {id}\nEnvironment=\"XDG_DATA_HOME={}\"\nNoNewPrivileges=yes\nCPUAccounting=yes\nMemoryAccounting=yes\nCPUWeight=50\nMemoryHigh=75%\nTasksMax=512\n",
            quote(executable)?,
            data_home
                .to_string_lossy()
                .replace('\\', "\\\\")
                .replace('"', "\\\"")
        );
        let timer = format!(
            "[Unit]\nDescription=Qyroq schedule {id}\n[Timer]\nOnCalendar={calendar}\nAccuracySec=1s\nPersistent=true\nUnit={name}.service\n[Install]\nWantedBy=timers.target\n"
        );
        for (suffix, content) in [("service", service), ("timer", timer)] {
            use std::io::Write;
            let mut file =
                crate::tools::safe_open(&directory, &format!("{name}.{suffix}"), true, true)?;
            file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
            file.set_len(0)?;
            file.write_all(content.as_bytes())?;
            file.sync_all()?;
        }
    }
    let calendar = if enabled {
        calendar
    } else {
        &previous.calendar
    };
    let save = |store: &Store, calendar: &str, enabled| -> Result<()> {
        store.0.execute(
            "INSERT INTO schedules VALUES (?,?,?) ON CONFLICT(workflow_id)
             DO UPDATE SET calendar=excluded.calendar,enabled=excluded.enabled",
            params![id, calendar, enabled],
        )?;
        Ok(())
    };
    save(&store, calendar, enabled)?;
    let unit = format!("{name}.timer");
    let result = async {
        systemctl(&["daemon-reload"]).await?;
        systemctl(&[if enabled { "enable" } else { "disable" }, "--now", &unit]).await
    }
    .await;
    if let Err(error) = result {
        if enabled {
            save(&store, &previous.calendar, false)?;
            let _ = systemctl(&["disable", "--now", &unit]).await;
        }
        return Err(error);
    }

    Ok(())
}

#[cfg(unix)]
async fn systemctl(args: &[&str]) -> Result<()> {
    let output = tokio::process::Command::new("systemctl")
        .arg("--user")
        .args(args)
        .kill_on_drop(true)
        .output()
        .await?;
    if !output.status.success() {
        return Err(format!(
            "systemd: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )
        .into());
    }
    Ok(())
}

pub fn headless(id: i64) -> Result<()> {
    headless_inner(id, false)
}

pub fn headless_scheduled(id: i64) -> Result<()> {
    headless_inner(id, true)
}

fn headless_inner(id: i64, scheduled: bool) -> Result<()> {
    let database = crate::store::data_path()?;
    let (sender, receiver) = std::sync::mpsc::channel();
    let reporter = std::thread::spawn(move || {
        while let Ok(event) = receiver.recv() {
            match event {
                Event::Progress(text) | Event::Delta(text) => eprintln!("{text}"),
                Event::Permission { response, .. } => {
                    let _ = response.send(crate::agent::Approval::Deny);
                }
                Event::BrowserPreview(..) | Event::Finished(_) => {}
            }
        }
    });
    let result = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(run_inner(&database, id, sender, None, scheduled));
    let _ = reporter.join();
    result.map(|reply| println!("{}", reply.content))
}

/// Run an approved workflow once per stable change to a workspace signal file.
pub fn watch_file(id: i64, path: &str) -> Result<()> {
    let database = crate::store::data_path()?;
    let store = Store::open(&database)?;
    let (workflow, approved) = store.workflow(id)?;
    if !approved {
        return Err("Approve the workflow before watching".into());
    }
    let root = workflow.workspace.canonicalize()?;
    let spec = serde_json::to_string(&workflow)?;
    let fingerprint = || -> Result<_> {
        let file = crate::tools::safe_open(&root, path, false, false)?;
        let meta = file.metadata()?;
        if !meta.is_file() {
            return Err("Choose a regular signal file".into());
        }
        Ok((meta.modified()?, meta.len()))
    };
    let mut previous = fingerprint()?;
    loop {
        std::thread::sleep(std::time::Duration::from_secs(1));
        let next = fingerprint()?;
        if next == previous {
            continue;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
        if fingerprint()? != next {
            continue;
        }
        let (current, approved) = store.workflow(id)?;
        if !approved || serde_json::to_string(&current)? != spec {
            return Err("Workflow changed. Restart the watcher after review.".into());
        }
        headless(id)?;
        previous = fingerprint()?;
    }
}
