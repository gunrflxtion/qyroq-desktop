use qyroq_core::{
    Message,
    agent::{self, Event, Options},
    automation::{self, Step, Workflow},
    provider::{Config, Provider},
    sandbox,
    store::Store,
    tools::{Call, Context, read_file},
};
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

struct Fixture {
    root: PathBuf,
    work: PathBuf,
    db: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "qyroq-integration-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let work = root.join("work");
        fs::create_dir_all(&work).unwrap();
        let db = root.join("data/state.db");
        Self { root, work, db }
    }
    fn run(&self) -> (Store, i64) {
        let store = Store::open(&self.db).unwrap();
        let session = store.create_session().unwrap();
        store
            .set_setting(&format!("workspace:{session}"), self.work.to_str().unwrap())
            .unwrap();
        let run = store.begin_run(session, "integration").unwrap();
        (store, run)
    }
    fn context(&self, run: i64) -> Context {
        Context::new(&self.work, &self.db, run, vec![], vec![]).unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
fn call(name: &str, args: Value) -> Call {
    Call {
        name: name.into(),
        arguments: args,
    }
}
fn config(endpoint: String) -> Config {
    Config {
        provider: Provider::Ollama,
        endpoint,
        model: "test-model".into(),
        output_limit: 1024,
    }
}

struct Mock {
    url: String,
    stop: Arc<AtomicBool>,
    worker: Option<std::thread::JoinHandle<()>>,
}
impl Mock {
    fn new(handler: impl Fn(Value) -> Value + Send + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let stop = Arc::new(AtomicBool::new(false));
        let signal = stop.clone();
        let worker = std::thread::spawn(move || {
            while !signal.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        stream
                            .set_read_timeout(Some(Duration::from_secs(3)))
                            .unwrap();
                        let mut header = vec![];
                        while !header.ends_with(b"\r\n\r\n") {
                            let mut byte = [0];
                            if stream.read_exact(&mut byte).is_err() {
                                break;
                            }
                            header.push(byte[0]);
                            if header.len() > 8192 {
                                break;
                            }
                        }
                        let header = String::from_utf8_lossy(&header);
                        let length = header
                            .lines()
                            .find_map(|line| {
                                line.split_once(':')
                                    .filter(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                                    .and_then(|(_, n)| n.trim().parse::<usize>().ok())
                            })
                            .unwrap_or(0);
                        let mut bytes = vec![0; length.min(1024 * 1024)];
                        if stream.read_exact(&mut bytes).is_err() {
                            continue;
                        }
                        let response = handler(serde_json::from_slice(&bytes).unwrap());
                        let body = serde_json::to_vec(&response).unwrap();
                        let _ = write!(
                            stream,
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = stream.write_all(&body);
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5))
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            url,
            stop,
            worker: Some(worker),
        }
    }
}
impl Drop for Mock {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[test]
fn migration_preserves_v1_data_and_creates_private_backup() {
    let f = Fixture::new();
    fs::create_dir_all(f.db.parent().unwrap()).unwrap();
    let connection = rusqlite::Connection::open(&f.db).unwrap();
    connection.execute_batch("CREATE TABLE sessions(id INTEGER PRIMARY KEY,title TEXT NOT NULL,created_at INTEGER NOT NULL DEFAULT(unixepoch())); CREATE TABLE messages(id INTEGER PRIMARY KEY,session_id INTEGER NOT NULL,role TEXT NOT NULL,content TEXT NOT NULL); CREATE TABLE runs(id INTEGER PRIMARY KEY,session_id INTEGER NOT NULL,state TEXT NOT NULL,detail TEXT NOT NULL DEFAULT '',input_tokens INTEGER NOT NULL DEFAULT 0,output_tokens INTEGER NOT NULL DEFAULT 0,created_at INTEGER NOT NULL DEFAULT(unixepoch()));CREATE TABLE settings(key TEXT PRIMARY KEY,value TEXT NOT NULL);INSERT INTO sessions(id,title) VALUES(1,'existing');INSERT INTO messages(session_id,role,content) VALUES(1,'user','preserve me');PRAGMA user_version=1;").unwrap();
    drop(connection);
    let store = Store::open(&f.db).unwrap();
    assert_eq!(store.messages(1).unwrap()[0].content, "preserve me");
    let backups = fs::read_dir(f.db.parent().unwrap().join("backups"))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(backups.len(), 1);
    let copy = rusqlite::Connection::open(backups[0].path()).unwrap();
    assert_eq!(
        copy.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))
            .unwrap(),
        1
    );
    assert!(store.remember("workspace", "new FTS memory").is_ok());
}

#[tokio::test(flavor = "current_thread")]
async fn team_uses_independent_planner_reviewer_and_executor_contexts() {
    let f = Fixture::new();
    let (_, run) = f.run();
    let roles = Arc::new(std::sync::Mutex::new(vec![]));
    let observed = roles.clone();
    let server = Mock::new(move |request| {
        let system = request["messages"][0]["content"].as_str().unwrap();
        let role = if system.contains("Anda Planner") {
            "planner"
        } else if system.contains("Anda Reviewer") {
            "reviewer"
        } else {
            "executor"
        };
        observed.lock().unwrap().push(role.to_string());
        let content = if role == "executor" {
            json!({"kind":"done","summary":"Analisis tim selesai tanpa perubahan berkas","success":true}).to_string()
        } else {
            format!("{role} independent analysis")
        };
        json!({"message":{"content":content},"prompt_eval_count":100,"eval_count":20})
    });
    let options = Options {
        workspace: f.work.clone(),
        team: true,
        max_tokens: 100000,
        ..Default::default()
    };
    let (events, _) = mpsc::channel();
    let (_cancel, watch) = tokio::sync::watch::channel(false);
    let reply = agent::run(
        config(server.url.clone()),
        vec![Message {
            role: "user".into(),
            content: "Analisis proyek tanpa mengubah berkas".into(),
        }],
        options,
        f.db.clone(),
        run,
        watch,
        events,
    )
    .await
    .unwrap();
    assert_eq!(reply.input_tokens, 400);
    let roles = roles.lock().unwrap();
    assert!(roles.contains(&"planner".into()) && roles.contains(&"reviewer".into()));
    assert_eq!(roles.last().unwrap(), "executor");
}

#[tokio::test(flavor = "current_thread")]
async fn unattended_agent_workflow_respects_exact_grants() {
    let f = Fixture::new();
    let (store, _) = f.run();
    let step = std::sync::atomic::AtomicUsize::new(0);
    let server = Mock::new(move |_| {
        let decision = match step.fetch_add(1, Ordering::SeqCst) {
            0 => {
                json!({"kind":"tool","name":"file.write","arguments":{"path":"scheduled.txt","content":"autonomous workflow"}})
            }
            1 => json!({"kind":"tool","name":"file.read","arguments":{"path":"scheduled.txt"}}),
            _ => {
                json!({"kind":"done","summary":"Tulisan diverifikasi dengan pembacaan kembali","success":true})
            }
        };
        json!({"message":{"content":decision.to_string()},"prompt_eval_count":100,"eval_count":20})
    });
    let workflow = Workflow {
        name: "scheduled agent".into(),
        workspace: f.work.clone(),
        mcp: vec![],
        lsp: vec![],
        steps: vec![Step {
            id: "agent".into(),
            after: vec![],
            tool: call(
                "agent.run",
                json!({"goal":"Buat scheduled.txt lalu verifikasi","provider":config(server.url.clone()),"options":{"grants":{"write_paths":["scheduled.txt"]}}}),
            ),
        }],
    };
    let id = store.save_workflow(&workflow, true).unwrap();
    let (events, receive) = mpsc::channel();
    automation::run(&f.db, id, events).await.unwrap();
    assert_eq!(
        fs::read_to_string(f.work.join("scheduled.txt")).unwrap(),
        "autonomous workflow"
    );
    assert!(
        !receive
            .try_iter()
            .any(|event| matches!(event, Event::Permission { .. }))
    );
    let server = Mock::new(
        move |_| json!({"message":{"content":json!({"kind":"tool","name":"file.write","arguments":{"path":"forbidden.txt","content":"bad"}}).to_string()},"prompt_eval_count":10,"eval_count":10}),
    );
    let (_, run) = f.run();
    let options = Options {
        workspace: f.work.clone(),
        unattended: true,
        ..Default::default()
    };
    let (events, _) = mpsc::channel();
    let (_cancel, watch) = tokio::sync::watch::channel(false);
    assert!(
        agent::run(
            config(server.url.clone()),
            vec![Message {
                role: "user".into(),
                content: "restricted task".into()
            }],
            options,
            f.db.clone(),
            run,
            watch,
            events
        )
        .await
        .unwrap_err()
        .to_string()
        .contains("di luar izin")
    );
    assert!(!f.work.join("forbidden.txt").exists());
}

#[tokio::test(flavor = "current_thread")]
async fn budget_rejection_happens_before_any_provider_request() {
    let f = Fixture::new();
    let (_, run) = f.run();
    let requests = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = requests.clone();
    let server = Mock::new(move |_| {
        count.fetch_add(1, Ordering::SeqCst);
        json!({})
    });
    for cloud in [false, true] {
        let mut config = config(server.url.clone());
        if cloud {
            config.provider = Provider::OpenAi;
        }
        let options = Options {
            workspace: f.work.clone(),
            max_tokens: if cloud { 100000 } else { 1 },
            budget_microusd: 1,
            input_price_per_million: 1_000_000,
            output_price_per_million: 1_000_000,
            ..Default::default()
        };
        let (events, _) = mpsc::channel();
        let (_cancel, watch) = tokio::sync::watch::channel(false);
        assert!(
            agent::run(
                config,
                vec![Message {
                    role: "user".into(),
                    content: "budget test".into()
                }],
                options,
                f.db.clone(),
                run,
                watch,
                events
            )
            .await
            .is_err()
        );
    }
    assert_eq!(requests.load(Ordering::SeqCst), 0);
}

#[tokio::test(flavor = "current_thread")]
async fn concurrent_workflow_is_locked_and_cancelled_action_requires_review() {
    let f = Fixture::new();
    let (store, _) = f.run();
    let workflow = Workflow {
        name: "lock fixture".into(),
        workspace: f.work.clone(),
        steps: vec![Step {
            id: "wait".into(),
            after: vec![],
            tool: call("terminal.run", json!({"argv":["sleep","1"]})),
        }],
        mcp: vec![],
        lsp: vec![],
    };
    let id = store.save_workflow(&workflow, true).unwrap();
    let (events, _) = mpsc::channel();
    let (cancel, watch) = tokio::sync::watch::channel(false);
    let (first, ()) = tokio::join!(
        automation::run_cancel(&f.db, id, events.clone(), watch),
        async {
            for _ in 0..100 {
                if let Ok(run) = store
                    .setting(&format!("workflow:last:{id}"), "")
                    .unwrap()
                    .parse::<i64>()
                    && store
                        .journal(run)
                        .unwrap()
                        .iter()
                        .any(|entry| entry.contains("started"))
                {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            assert!(
                automation::run(&f.db, id, events.clone())
                    .await
                    .unwrap_err()
                    .to_string()
                    .contains("sedang berjalan")
            );
            cancel.send(true).unwrap();
        }
    );
    assert!(first.is_err());
    assert!(automation::run(&f.db, id, events.clone()).await.is_err());
    store.acknowledge_workflow(id).unwrap();
    automation::run(&f.db, id, events).await.unwrap();
}

#[tokio::test(flavor = "current_thread")]
async fn sandbox_cancellation_reaps_the_managed_process_tree() {
    let f = Fixture::new();
    let command = sandbox::command(
        &f.work,
        &[
            "python3".into(),
            "-c".into(),
            "import os,time; child=os.fork(); os.setsid() if child==0 else None; time.sleep(30)"
                .into(),
        ],
        false,
        false,
    )
    .unwrap();
    let process = sandbox::spawn(command).unwrap();
    let root = process.child.id().unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    let mut pids = vec![root];
    let mut index = 0;
    while index < pids.len() && pids.len() < 32 {
        let pid = pids[index];
        if let Ok(children) = fs::read_to_string(format!("/proc/{pid}/task/{pid}/children")) {
            pids.extend(
                children
                    .split_whitespace()
                    .filter_map(|n| n.parse::<u32>().ok()),
            );
        }
        index += 1;
    }
    assert!(pids.len() >= 3, "{pids:?}");
    drop(process);
    for _ in 0..200 {
        if pids.iter().all(|pid| {
            fs::read_to_string(format!("/proc/{pid}/stat"))
                .map(|stat| {
                    stat.rsplit_once(')')
                        .unwrap()
                        .1
                        .trim_start()
                        .starts_with('Z')
                })
                .unwrap_or(true)
        }) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("Managed process tree still active: {pids:?}");
}

#[tokio::test(flavor = "current_thread")]
async fn git_status_diff_and_log_work_inside_read_only_sandbox() {
    let f = Fixture::new();
    let (_, run) = f.run();
    let mut context = f.context(run);
    fs::write(f.work.join("tracked.txt"), "before\n").unwrap();
    for args in [
        vec!["git", "init", "-q"],
        vec!["git", "add", "tracked.txt"],
        vec![
            "git",
            "-c",
            "user.name=Qyroq Test",
            "-c",
            "user.email=test@localhost",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-qm",
            "fixture commit",
        ],
    ] {
        let argv = args.into_iter().map(str::to_owned).collect::<Vec<_>>();
        let result = sandbox::output(sandbox::command(&f.work, &argv, true, false).unwrap(), 10)
            .await
            .unwrap();
        assert!(result.starts_with("exit=0\n"), "{result}");
    }
    fs::write(f.work.join("tracked.txt"), "after\n").unwrap();
    assert!(
        context
            .execute(&call("git.status", json!({})), 0)
            .await
            .unwrap()
            .contains("tracked.txt")
    );
    assert!(
        context
            .execute(&call("git.diff", json!({})), 0)
            .await
            .unwrap()
            .contains("+after")
    );
    assert!(
        context
            .execute(&call("git.log", json!({})), 0)
            .await
            .unwrap()
            .contains("fixture commit")
    );
}

#[tokio::test(flavor = "current_thread")]
async fn filesystem_checkpoint_and_workspace_isolation() {
    let f = Fixture::new();
    let (store, run) = f.run();
    let mut context = f.context(run);
    fs::write(f.work.join("note.txt"), "before").unwrap();
    fs::write(f.root.join("secret"), "private").unwrap();
    std::os::unix::fs::symlink(f.root.join("secret"), f.work.join("escape")).unwrap();
    fs::hard_link(f.root.join("secret"), f.work.join("hardlink")).unwrap();
    assert!(read_file(&f.work, "../secret").is_err());
    assert!(read_file(&f.work, "escape").is_err());
    assert!(read_file(&f.work, "hardlink").is_err());
    let write = call("file.write", json!({"path":"note.txt","content":"after"}));
    let action = store
        .action_begin(run, &write.name, &write.arguments)
        .unwrap();
    context.execute(&write, action).await.unwrap();
    assert_eq!(read_file(&f.work, "note.txt").unwrap(), b"after");
    let other = f.root.join("other");
    fs::create_dir(&other).unwrap();
    fs::write(other.join("note.txt"), "after").unwrap();
    let session = store.create_session().unwrap();
    let other_run = store.begin_run(session, "other workspace").unwrap();
    let mut other_context = Context::new(&other, &f.db, other_run, vec![], vec![]).unwrap();
    let attempt = call("checkpoint.restore", json!({"action_id":action}));
    let attempt_id = store
        .action_begin(other_run, &attempt.name, &attempt.arguments)
        .unwrap();
    assert!(other_context.execute(&attempt, attempt_id).await.is_err());
    assert_eq!(fs::read_to_string(other.join("note.txt")).unwrap(), "after");
    let restore = call("checkpoint.restore", json!({"action_id":action}));
    let id = store
        .action_begin(run, &restore.name, &restore.arguments)
        .unwrap();
    context.execute(&restore, id).await.unwrap();
    assert_eq!(read_file(&f.work, "note.txt").unwrap(), b"before");
    let write = call("file.write", json!({"path":"new.txt","content":"created"}));
    let action = store
        .action_begin(run, &write.name, &write.arguments)
        .unwrap();
    context.execute(&write, action).await.unwrap();
    let restore = call("checkpoint.restore", json!({"action_id":action}));
    let id = store
        .action_begin(run, &restore.name, &restore.arguments)
        .unwrap();
    context.execute(&restore, id).await.unwrap();
    assert!(!f.work.join("new.txt").exists());
    assert!(
        context
            .execute(&call("file.list", json!({})), id)
            .await
            .unwrap()
            .contains("note.txt")
    );
}

#[tokio::test(flavor = "current_thread")]
async fn patch_requires_unique_context_and_preserves_other_lines() {
    let f = Fixture::new();
    let (store, run) = f.run();
    let mut context = f.context(run);
    fs::write(
        f.work.join("code.rs"),
        "keep\nfn value() -> u8 { 1 }\nkeep too\n",
    )
    .unwrap();
    let patch = call(
        "file.patch",
        json!({"path":"code.rs","old":"{ 1 }","new":"{ 2 }"}),
    );
    let id = store
        .action_begin(run, &patch.name, &patch.arguments)
        .unwrap();
    context.execute(&patch, id).await.unwrap();
    assert_eq!(
        fs::read_to_string(f.work.join("code.rs")).unwrap(),
        "keep\nfn value() -> u8 { 2 }\nkeep too\n"
    );
    fs::write(f.work.join("ambiguous.txt"), "aaa").unwrap();
    let patch = call(
        "file.patch",
        json!({"path":"ambiguous.txt","old":"aa","new":"X"}),
    );
    let id = store
        .action_begin(run, &patch.name, &patch.arguments)
        .unwrap();
    assert!(context.execute(&patch, id).await.is_err());
    assert_eq!(
        fs::read_to_string(f.work.join("ambiguous.txt")).unwrap(),
        "aaa"
    );
}

#[tokio::test(flavor = "current_thread")]
async fn agent_compaction_keeps_current_goal_and_journal_access() {
    let f = Fixture::new();
    let (_, run) = f.run();
    let server = Mock::new(move |request| {
        let messages = request["messages"].as_array().unwrap();
        let last = messages.last().unwrap()["content"].as_str().unwrap();
        assert!(last == "current goal" || last.starts_with("Belum ada tindakan"));
        assert!(
            messages
                .iter()
                .any(|message| message["content"] == "current goal")
        );
        assert!(
            messages
                .iter()
                .map(|m| m["content"].as_str().unwrap().len())
                .sum::<usize>()
                < 48 * 1024
        );
        json!({"message":{"content":json!({"kind":"done","summary":"analysis done","success":true}).to_string()},"prompt_eval_count":10,"eval_count":10})
    });
    let mut messages = vec![];
    for index in 0..3 {
        messages.push(Message {
            role: if index % 2 == 0 { "user" } else { "assistant" }.into(),
            content: "x".repeat(20 * 1024),
        });
    }
    messages.push(Message {
        role: "user".into(),
        content: "current goal".into(),
    });
    let options = Options {
        workspace: f.work.clone(),
        max_tokens: 100000,
        ..Default::default()
    };
    let (events, receive) = mpsc::channel();
    let (_cancel, watch) = tokio::sync::watch::channel(false);
    agent::run(
        config(server.url.clone()),
        messages,
        options,
        f.db.clone(),
        run,
        watch,
        events,
    )
    .await
    .unwrap();
    assert!(
        receive
            .try_iter()
            .any(|event| matches!(event,Event::Progress(text) if text.contains("Konteks lama")))
    );
}

#[tokio::test(flavor = "current_thread")]
async fn sandbox_blocks_external_files_and_network_and_bounds_output() {
    let f = Fixture::new();
    let outside = f.root.join("private");
    fs::write(&outside, "secret").unwrap();
    let argv = vec![
        "sh".into(),
        "-c".into(),
        format!(
            "test ! -e '{}' && printf ok && printf error >&2",
            outside.display()
        ),
    ];
    let output = sandbox::output(sandbox::command(&f.work, &argv, true, false).unwrap(), 5)
        .await
        .unwrap();
    assert!(output.starts_with("exit=0\n"));
    assert!(output.contains("error"));
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    let script = format!(
        "import socket; s=socket.socket(); s.settimeout(.2); print(s.connect_ex(('127.0.0.1',{port}))!=0)"
    );
    let output = sandbox::output(
        sandbox::command(
            &f.work,
            &["python3".into(), "-c".into(), script],
            false,
            false,
        )
        .unwrap(),
        5,
    )
    .await
    .unwrap();
    assert!(output.contains("True"));
    let began = Instant::now();
    assert!(
        sandbox::output(
            sandbox::command(&f.work, &["yes".into()], false, false).unwrap(),
            10
        )
        .await
        .unwrap_err()
        .to_string()
        .contains("64 KiB")
    );
    assert!(began.elapsed() < Duration::from_secs(3));
    assert!(
        sandbox::output(
            sandbox::command(&f.work, &["sleep".into(), "30".into()], false, false).unwrap(),
            1
        )
        .await
        .is_err()
    );
}

#[tokio::test(flavor = "current_thread")]
async fn memory_scope_workflow_order_and_execution() {
    let f = Fixture::new();
    let (store, _) = f.run();
    store.remember("alpha", "Rust project uses SQLite").unwrap();
    store.remember("beta", "private Rust project").unwrap();
    assert_eq!(store.recall("alpha", "Rust").unwrap().len(), 1);
    assert!(store.recall("alpha", "private").unwrap().is_empty());
    let workflow = Workflow {
        name: "write then verify".into(),
        workspace: f.work.clone(),
        mcp: vec![],
        lsp: vec![],
        steps: vec![
            Step {
                id: "verify".into(),
                after: vec!["write".into()],
                tool: call(
                    "terminal.run",
                    json!({"argv":["sh","-c","test \"$(cat result.txt)\" = ready"]}),
                ),
            },
            Step {
                id: "write".into(),
                after: vec![],
                tool: call("file.write", json!({"path":"result.txt","content":"ready"})),
            },
        ],
    };
    assert_eq!(workflow.order().unwrap(), vec![1, 0]);
    let not_approved = store.save_workflow(&workflow, false).unwrap();
    let (events, _) = mpsc::channel();
    assert!(automation::run(&f.db, not_approved, events).await.is_err());
    assert!(!f.work.join("result.txt").exists());
    let id = store.save_workflow(&workflow, true).unwrap();
    let (events, _) = mpsc::channel();
    let output = automation::run(&f.db, id, events).await.unwrap();
    assert!(output.content.contains("selesai"));
    assert_eq!(
        fs::read_to_string(f.work.join("result.txt")).unwrap(),
        "ready"
    );
    let mut cycle = workflow.clone();
    cycle.steps[1].after = vec!["verify".into()];
    assert!(cycle.order().is_err());
}

#[tokio::test(flavor = "current_thread")]
async fn autonomous_agent_executes_reviewed_tools_and_records_usage() {
    let f = Fixture::new();
    let (store, run) = f.run();
    let counter = std::sync::atomic::AtomicUsize::new(0);
    let server = Mock::new(move |_| {
        let step = counter.fetch_add(1, Ordering::SeqCst);
        let decision = match step {
            0 => {
                json!({"kind":"tool","name":"file.write","arguments":{"path":"agent.txt","content":"from agent"}})
            }
            1 => {
                json!({"kind":"tool","name":"terminal.run","arguments":{"argv":["cat","agent.txt"]}})
            }
            _ => {
                json!({"kind":"done","summary":"Berkas ditulis dan dibaca kembali melalui terminal.","success":true})
            }
        };
        json!({"message":{"content":decision.to_string()},"prompt_eval_count":100,"eval_count":20})
    });
    let mut options = Options {
        workspace: f.work.clone(),
        max_tokens: 100000,
        ..Default::default()
    };
    options.max_steps = 4;
    let (events, receive) = mpsc::channel();
    let reviewer = std::thread::spawn(move || {
        let mut count = 0;
        while let Ok(event) = receive.recv() {
            if let Event::Permission { response, .. } = event {
                response.send(true).unwrap();
                count += 1;
            }
        }
        count
    });
    let (_cancel, watch) = tokio::sync::watch::channel(false);
    let reply = agent::run(
        config(server.url.clone()),
        vec![Message {
            role: "user".into(),
            content: "Buat agent.txt lalu verifikasi".into(),
        }],
        options,
        f.db.clone(),
        run,
        watch,
        events,
    )
    .await
    .unwrap();
    assert_eq!(reviewer.join().unwrap(), 2);
    assert_eq!(reply.output_tokens, 60);
    assert!(reply.metered);
    assert_eq!(
        fs::read_to_string(f.work.join("agent.txt")).unwrap(),
        "from agent"
    );
    assert_eq!(store.journal(run).unwrap().len(), 2);
}

#[tokio::test(flavor = "current_thread")]
async fn permission_denial_never_executes_write() {
    let f = Fixture::new();
    let (_, run) = f.run();
    let mut context = f.context(run);
    let (send, receive) = mpsc::channel();
    let reviewer = std::thread::spawn(move || {
        if let Event::Permission { response, .. } = receive.recv().unwrap() {
            response.send(false).unwrap();
        }
    });
    let result = agent::perform(
        &mut context,
        &call("file.write", json!({"path":"denied.txt","content":"bad"})),
        false,
        false,
        &send,
    )
    .await
    .unwrap();
    reviewer.join().unwrap();
    assert!(result.contains("ditolak"));
    assert!(!f.work.join("denied.txt").exists());
    assert!(context.store.journal(run).unwrap()[0].contains("denied"));
}

#[tokio::test(flavor = "current_thread")]
async fn mcp_and_lsp_use_real_framing_and_handshake() {
    let f = Fixture::new();
    let script = r#"import sys,json
mode=sys.argv[1]
while True:
 if mode=='lsp':
  line=sys.stdin.buffer.readline()
  if not line: break
  length=int(line.split(b':',1)[1]);sys.stdin.buffer.readline();data=sys.stdin.buffer.read(length)
 else:
  data=sys.stdin.buffer.readline()
  if not data: break
 request=json.loads(data)
 if 'id' not in request:
  if request.get('method')=='exit': break
  continue
 method=request['method']
 result={'protocolVersion':'2025-11-25','capabilities':{'tools':{}}} if method=='initialize' else {'tools':[{'name':'echo','inputSchema':{'type':'object'}}]} if method=='tools/list' else {'content':[{'type':'text','text':'mcp works'}]} if method=='tools/call' else [{'name':'symbol','kind':12,'location':{'uri':'file:///test','range':{'start':{'line':0,'character':0},'end':{'line':0,'character':1}}}}] if method=='workspace/symbol' else None
 body=json.dumps({'jsonrpc':'2.0','id':request['id'],'result':result}).encode()
 if mode=='lsp': sys.stdout.buffer.write(('Content-Length: %d\r\n\r\n'%len(body)).encode()+body)
 else: sys.stdout.buffer.write(body+b'\n')
 sys.stdout.buffer.flush()
"#;
    fs::write(f.work.join("rpc.py"), script).unwrap();
    let path = f.work.join("rpc.py").to_string_lossy().to_string();
    let mcp = vec!["python3".into(), path.clone(), "mcp".into()];
    let lsp = vec!["python3".into(), path, "lsp".into()];
    assert!(
        qyroq_core::integrations::mcp(&f.work, &mcp, None)
            .await
            .unwrap()
            .contains("echo")
    );
    assert!(
        qyroq_core::integrations::mcp(&f.work, &mcp, Some(("echo", json!({}))))
            .await
            .unwrap()
            .contains("mcp works")
    );
    assert!(
        qyroq_core::integrations::lsp(&f.work, &lsp, &call("lsp.symbols", json!({})))
            .await
            .unwrap()
            .contains("symbol")
    );
}

#[tokio::test(flavor = "current_thread")]
async fn native_full_access_uses_host_paths_and_environment_without_permissions() {
    let f = Fixture::new();
    let (store, run) = f.run();
    let outside = f.root.join("outside.txt");
    fs::write(&outside, "outside workspace").unwrap();
    let mut context = f.context(run);
    context.full_access = true;
    let read = call("file.read", json!({"path":outside}));
    let (events, receiver) = mpsc::channel();
    assert!(
        agent::perform(&mut context, &read, true, true, &events)
            .await
            .unwrap()
            .contains("outside workspace")
    );
    let write = call(
        "file.patch",
        json!({"path":outside,"old":"outside","new":"host"}),
    );
    agent::perform(&mut context, &write, true, true, &events)
        .await
        .unwrap();
    assert_eq!(fs::read_to_string(&outside).unwrap(), "host workspace");
    let command = call(
        "terminal.run",
        json!({"argv":["/bin/sh","-c","printf '%s' \"$HOME\"; cat ../outside.txt"]}),
    );
    let output = agent::perform(&mut context, &command, true, true, &events)
        .await
        .unwrap();
    assert!(output.contains(&std::env::var("HOME").unwrap()));
    assert!(output.contains("host workspace"));
    assert!(
        receiver
            .try_iter()
            .all(|event| !matches!(event, Event::Permission { .. }))
    );
    assert_eq!(store.action_count(run).unwrap(), 3);
    let fifo = f.work.join("stream.pipe");
    let name = std::ffi::CString::new(fifo.as_os_str().as_encoded_bytes()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
    assert!(
        context
            .execute(&call("file.read", json!({"path":fifo})), 0)
            .await
            .is_err()
    );
    assert!(
        context
            .execute(&call("file.write", json!({"path":fifo,"content":"x"})), 0)
            .await
            .is_err()
    );
    assert!(
        agent::Ledger::new(
            Options {
                full_access: true,
                ..Default::default()
            },
            Provider::OpenAi
        )
        .is_ok()
    );
}

#[tokio::test(flavor = "current_thread")]
async fn model_discovery_tests_auth_and_lists_without_generating_tokens() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut header = vec![];
        while !header.ends_with(b"\r\n\r\n") {
            let mut byte = [0];
            stream.read_exact(&mut byte).unwrap();
            header.push(byte[0]);
        }
        let header = String::from_utf8(header).unwrap();
        assert!(header.starts_with("GET /v1/models HTTP/1.1"));
        assert!(
            header
                .to_lowercase()
                .contains("authorization: bearer local-model-list-test")
        );
        let body = r#"{"data":[{"id":"b"},{"id":"a"},{"id":"a"}]}"#;
        write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
    });
    let result = qyroq_core::provider::models(
        Config {
            provider: Provider::OpenAi,
            endpoint,
            model: String::new(),
            output_limit: 1024,
        },
        Some("local-model-list-test".into()),
    )
    .await
    .unwrap();
    assert_eq!(result, vec!["a", "b"]);
    server.join().unwrap();
}

#[tokio::test(flavor = "current_thread")]
async fn native_access_modes_enforce_read_only_and_ask_before_edit() {
    use agent::AccessMode;
    for (mode, approval) in [
        (AccessMode::ReadOnly, false),
        (AccessMode::Ask, false),
        (AccessMode::Ask, true),
    ] {
        let f = Fixture::new();
        let (_store, run) = f.run();
        let target = f.work.join("approved.txt");
        let counter = std::sync::atomic::AtomicUsize::new(0);
        let server = Mock::new(move |_| {
            let step = counter.fetch_add(1, Ordering::SeqCst);
            let decision = if step == 0 {
                json!({"kind":"tool","name":"file.write","arguments":{"path":"approved.txt","content":"approved"}})
            } else if step == 1 {
                json!({"kind":"tool","name":"terminal.run","arguments":{"argv":["/bin/sh","-c","printf terminal > terminal.txt"]}})
            } else {
                json!({"kind":"done","summary":"Access mode checked","success":true})
            };
            json!({"message":{"content":decision.to_string()},"prompt_eval_count":100,"eval_count":20})
        });
        let (events, receive) = mpsc::channel();
        let prompt_target = target.clone();
        let reviewer = std::thread::spawn(move || {
            let mut count = 0;
            while let Ok(event) = receive.recv() {
                if let Event::Permission { response, .. } = event {
                    if count == 0 {
                        assert!(!prompt_target.exists());
                    }
                    response.send(approval).unwrap();
                    count += 1;
                }
            }
            count
        });
        let (_cancel, watch) = tokio::sync::watch::channel(false);
        agent::run(
            config(server.url.clone()),
            vec![Message {
                role: "user".into(),
                content: "Check access mode".into(),
            }],
            Options {
                workspace: f.work.clone(),
                full_access: true,
                access_mode: mode,
                ..Default::default()
            },
            f.db.clone(),
            run,
            watch,
            events,
        )
        .await
        .unwrap();
        assert_eq!(
            reviewer.join().unwrap(),
            if mode == AccessMode::Ask { 2 } else { 0 }
        );
        assert_eq!(target.exists(), approval);
        assert_eq!(f.work.join("terminal.txt").exists(), approval);
    }
}

#[tokio::test(flavor = "current_thread")]
async fn hybrid_terminal_never_replays_a_cloud_failure_locally() {
    use qyroq_core::hybrid::{Destination, HybridState};
    let fixture = Fixture::new();
    let (_store, run) = fixture.run();
    let mut context = fixture.context(run);
    context.full_access = true;
    let mut target = HybridState::On {
        account: "test".into(),
        project: "test".into(),
        ssh_host: "example.invalid".into(),
        ssh_port: 22,
        ssh_user: "test".into(),
        key_path: PathBuf::new(),
    }
    .target()
    .unwrap();
    let command = call(
        "terminal.run",
        json!({"argv": ["/bin/sh", "-c", "printf ok > local.txt"]}),
    );

    context.hybrid = Some(target.clone());
    assert!(context.execute(&command, 0).await.is_err());
    assert!(!fixture.work.join("local.txt").exists());

    target.destination = Destination::Local;
    context.hybrid = Some(target);
    assert!(
        context
            .execute(&command, 0)
            .await
            .unwrap()
            .contains("exit=0")
    );
    assert_eq!(
        fs::read_to_string(fixture.work.join("local.txt")).unwrap(),
        "ok"
    );
}
