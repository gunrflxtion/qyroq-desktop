use crate::{
    Result,
    agent::{self, Event},
    provider::Reply,
    store::Store,
    tools::{Call, Context},
};
use rusqlite::params;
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
            return Err("Workflow harus memiliki nama dan 1–32 langkah".into());
        }
        let mut ids = HashSet::new();
        for step in &self.steps {
            if step.id.is_empty() || !ids.insert(step.id.clone()) {
                return Err("ID langkah harus unik dan tidak kosong".into());
            }
        }
        if self
            .steps
            .iter()
            .any(|step| step.after.iter().any(|id| !ids.contains(id)))
        {
            return Err("Dependensi workflow tidak ditemukan".into());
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
                return Err("Workflow memiliki siklus".into());
            }
        }
        Ok(order)
    }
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
            return Err("Workflow masih berjalan".into());
        }
        self.0.execute("UPDATE actions SET state='reviewed',output=output||char(10)||'Pengguna meninjau ketidakpastian; eksekusi berikutnya diizinkan.' WHERE run_id=? AND state='uncertain'",[run])?;
        Ok(())
    }
    pub fn save_workflow(&self, workflow: &Workflow, approved: bool) -> Result<i64> {
        workflow.order()?;
        let workspace = workflow.workspace.canonicalize()?;
        if !workspace.is_dir() || workspace == Path::new("/") {
            return Err("Workspace tidak valid".into());
        }
        let mut workflow = workflow.clone();
        workflow.workspace = workspace;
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

pub async fn run(database: &Path, id: i64, events: Sender<Event>) -> Result<Reply> {
    run_inner(database, id, events, None).await
}
async fn run_inner(
    database: &Path,
    id: i64,
    events: Sender<Event>,
    tracked: Option<std::sync::Arc<std::sync::atomic::AtomicI64>>,
) -> Result<Reply> {
    let store = Store::open(database)?;
    store.recover()?;
    let _lock = WorkflowLock::acquire(database, id)?;
    let (workflow, approved) = store.workflow(id)?;
    if !approved {
        return Err("Workflow belum disetujui untuk eksekusi tanpa dialog".into());
    }
    let key = format!("workflow:last:{id}");
    if let Ok(last) = store.setting(&key, "")?.parse::<i64>() {
        let uncertain: u32 = store.0.query_row(
            "SELECT count(*) FROM actions WHERE run_id=? AND state IN ('started','uncertain')",
            [last],
            |r| r.get(0),
        )?;
        let running: bool =
            store
                .0
                .query_row("SELECT state='running' FROM runs WHERE id=?", [last], |r| {
                    r.get(0)
                })?;
        if uncertain > 0 || running {
            return Err("Workflow sebelumnya masih berjalan atau memiliki aksi tidak pasti; tinjau jurnal dahulu".into());
        }
    }
    let order = workflow.order()?;
    let session = store.create_session()?;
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
            if output.starts_with("ALAT GAGAL:")
                || (output.starts_with("exit=") && !output.starts_with("exit=0\n"))
            {
                return Err::<_, crate::Error>(
                    format!("Langkah {} gagal: {output}", step.id).into(),
                );
            }
        }
        Ok(Reply {
            content: format!(
                "Workflow {} selesai. {} tindakan tersimpan di jurnal.",
                workflow.name,
                context.store.action_count(run)?
            ),
            input_tokens: 0,
            output_tokens: 0,
            metered: true,
        })
    })
    .await
    .map_err(|_| -> crate::Error { "Workflow melewati 600 detik".into() })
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
            .ok_or("Identitas proses tidak tersedia")?;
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
                return Err("Workflow yang sama sedang berjalan".into());
            }
            store.0.execute(
                "DELETE FROM workflow_locks WHERE workflow_id=? AND identity=?",
                params![id, old],
            )?;
        }
        Err("Tidak dapat mengunci workflow".into())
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
    tokio::select! {result=run_inner(database,id,events,Some(tracked.clone()))=>result,_=cancel.changed()=>{
        let store=Store::open(database)?;
        let run=tracked.load(std::sync::atomic::Ordering::SeqCst);
        if run>0{store.0.execute("UPDATE actions SET state='uncertain' WHERE run_id=? AND state='started'",[run])?;store.fail_run(run,true,"Workflow dibatalkan; tinjau jurnal sebelum mengulang")?;}
        Err("Workflow dibatalkan".into())
    }}
}

pub fn unit_name(database: &Path, id: i64) -> Result<String> {
    if id <= 0 {
        return Err("ID workflow tidak valid".into());
    }
    let hash = crate::persistence::digest(database.canonicalize()?.as_os_str().as_encoded_bytes());
    Ok(format!("qyroq-{}-workflow-{id}", &hash[..12]))
}

pub async fn schedule(
    database: &Path,
    id: i64,
    calendar: &str,
    enabled: bool,
    executable: &Path,
) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let store = Store::open(database)?;
    let (_, approved) = store.workflow(id)?;
    if !approved {
        return Err("Setujui seluruh langkah workflow sebelum menjadwalkan".into());
    }
    if calendar.is_empty() || calendar.len() > 128 || calendar.contains(['\n', '\r', '%', '\0']) {
        return Err("Ekspresi OnCalendar tidak valid".into());
    }
    let name = unit_name(database, id)?;
    let home = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .ok_or("HOME tidak tersedia")?;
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
            return Err("OnCalendar ditolak systemd".into());
        }
        let quote = |path: &Path| -> Result<String> {
            let s = path.to_str().ok_or("Path bukan UTF-8")?;
            if s.contains(['\n', '\r', '%', '\0']) {
                return Err("Path unit tidak valid".into());
            }
            Ok(format!(
                "\"{}\"",
                s.replace('\\', "\\\\").replace('"', "\\\"")
            ))
        };
        let data_home = database
            .parent()
            .and_then(Path::parent)
            .ok_or("Database path tidak valid")?;
        if database.file_name().and_then(|n| n.to_str()) != Some("qyroq.db")
            || database
                .parent()
                .and_then(Path::file_name)
                .and_then(|n| n.to_str())
                != Some("qyroq")
        {
            return Err("Scheduler membutuhkan layout XDG qyroq/qyroq.db".into());
        }
        quote(data_home)?;
        let service = format!(
            "[Unit]\nDescription=Qyroq workflow {id}\n[Service]\nType=oneshot\nExecStart={} --run-workflow {id}\nEnvironment=\"XDG_DATA_HOME={}\"\nNoNewPrivileges=yes\n",
            quote(executable)?,
            data_home
                .to_string_lossy()
                .replace('\\', "\\\\")
                .replace('"', "\\\"")
        );
        let timer = format!(
            "[Unit]\nDescription=Qyroq schedule {id}\n[Timer]\nOnCalendar={calendar}\nPersistent=true\nUnit={name}.service\n[Install]\nWantedBy=timers.target\n"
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
    for args in [
        vec!["--user".to_string(), "daemon-reload".into()],
        vec![
            "--user".into(),
            if enabled { "enable" } else { "disable" }.into(),
            "--now".into(),
            format!("{name}.timer"),
        ],
    ] {
        if !tokio::process::Command::new("systemctl")
            .args(args)
            .status()
            .await?
            .success()
        {
            return Err("systemd gagal memperbarui jadwal".into());
        }
    }
    store.0.execute("INSERT INTO schedules VALUES (?,?,?) ON CONFLICT(workflow_id) DO UPDATE SET calendar=excluded.calendar,enabled=excluded.enabled",params![id,calendar,enabled])?;
    Ok(())
}

pub fn headless(id: i64) -> Result<()> {
    let database = crate::store::data_path()?;
    let (sender, receiver) = std::sync::mpsc::channel();
    let reporter = std::thread::spawn(move || {
        while let Ok(event) = receiver.recv() {
            match event {
                Event::Progress(text) | Event::Delta(text) => eprintln!("{text}"),
                Event::Permission { response, .. } => {
                    let _ = response.send(false);
                }
                Event::Finished(_) => {}
            }
        }
    });
    let result = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(run(&database, id, sender));
    let _ = reporter.join();
    result.map(|reply| println!("{}", reply.content))
}
