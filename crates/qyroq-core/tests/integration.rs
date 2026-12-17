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
        let history = request["messages"].to_string();
        let role = if system.contains("Worker 1, a Qyroq sub-agent worker") {
            "worker1"
        } else if system.contains("Worker 2, a Qyroq sub-agent worker") {
            "worker2"
        } else {
            "executor"
        };
        observed.lock().unwrap().push(role.to_string());
        let content = if role == "executor" {
            if history.contains("Internal team analysis") {
                json!({"kind":"done","summary":"Team analysis completed without file changes","success":true}).to_string()
            } else {
                json!({"kind":"tool","name":"agent.delegate","arguments":{"workers":[{"task":"Analyze independently","roles":["research","verification"]},{"task":"Review independently","roles":["verification","communication"]}]}}).to_string()
            }
        } else {
            format!("{role} independent analysis")
        };
        json!({"message":{"content":content},"prompt_eval_count":100,"eval_count":20})
    });
    let options = Options {
        workspace: f.work.clone(),
        team: true,
        desktop_browser: true,
        conversational: true,
        full_access: true,
        // Two coordinator calls plus two workers running in parallel need
        // more headroom than the old three-call flow.
        max_tokens: 200000,
        ..Default::default()
    };
    let (events, receive) = mpsc::channel();
    // Run-start Always Allow: jawab dialog persetujuan awal run (agent.run).
    let _reviewer = std::thread::spawn(move || {
        while let Ok(event) = receive.recv() {
            if let Event::Permission { response, .. } = event {
                let _ = response.send(agent::Approval::Allow);
            }
        }
    });
    let (_cancel, watch) = tokio::sync::watch::channel(false);
    let reply = agent::run(
        config(server.url.clone()),
        vec![Message {
            role: "user".into(),
            content: "Analyze the project without editing files".into(),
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
    assert!(roles.contains(&"worker1".into()) && roles.contains(&"worker2".into()));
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
                json!({"kind":"done","summary":"Verified the write by reading the file back","success":true})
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
                json!({"goal":"Create scheduled.txt and verify it","provider":config(server.url.clone()),"options":{"grants":{"write_paths":["scheduled.txt"]}}}),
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
        .contains("outside workflow permissions")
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
                    .contains("already running")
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
    let pids = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            // Some Linux environments expose PPid but omit task/*/children.
            let parents: Vec<(u32, u32)> = fs::read_dir("/proc")
                .unwrap()
                .flatten()
                .filter_map(|entry| {
                    let pid = entry.file_name().to_str()?.parse().ok()?;
                    let status = fs::read_to_string(entry.path().join("status")).ok()?;
                    let parent = status.lines().find_map(|line| line.strip_prefix("PPid:"))?;
                    Some((pid, parent.trim().parse().ok()?))
                })
                .collect();
            let mut pids = vec![root];
            let mut index = 0;
            while index < pids.len() && pids.len() < 32 {
                let pid = pids[index];
                pids.extend(
                    parents
                        .iter()
                        .filter_map(|&(child, parent)| (parent == pid).then_some(child)),
                );
                index += 1;
            }
            if pids.len() >= 3 {
                break pids;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("Sandbox fixture did not start its process tree");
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
        assert!(last == "current goal" || last.starts_with("No actions"));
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
            .any(|event| matches!(event,Event::Progress(text) if text.contains("Older context")))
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
    assert!(output.content.contains("completed"));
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
                json!({"kind":"done","summary":"Wrote and read the file in the terminal.","success":true})
            }
        };
        json!({"message":{"content":decision.to_string()},"prompt_eval_count":100,"eval_count":20})
    });
    let mut options = Options {
        workspace: f.work.clone(),
        max_tokens: 100000,
        ..Default::default()
    };
    let (events, receive) = mpsc::channel();
    let reviewer = std::thread::spawn(move || {
        let mut count = 0;
        while let Ok(event) = receive.recv() {
            if let Event::Permission { response, .. } = event {
                response.send(agent::Approval::Allow).unwrap();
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
            content: "Create agent.txt and verify it".into(),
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
            response.send(agent::Approval::Deny).unwrap();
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
    assert!(result.contains("declined"));
    assert!(!f.work.join("denied.txt").exists());
    assert!(context.store.journal(run).unwrap()[0].contains("denied"));
    let session = context.store.session_for_run(run).unwrap();
    context.store.fail_run(run, false, "Action denied").unwrap();
    assert!(context.store.task_history(session).unwrap().is_empty());
    let next = context.store.begin_run(session, "open firefox").unwrap();
    let mut next_context = f.context(next);
    let denied = agent::perform(
        &mut next_context,
        &call("file.write", json!({"path":"denied.txt","content":"bad"})),
        true,
        true,
        &send,
    )
    .await
    .unwrap_err();
    assert!(denied.to_string().contains("denied"));
    assert!(!f.work.join("denied.txt").exists());
}

#[tokio::test(flavor = "current_thread")]
async fn always_allow_covers_the_whole_task() {
    let f = Fixture::new();
    let (_, run) = f.run();
    let mut context = f.context(run);
    let (send, receive) = mpsc::channel();
    let prompts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = prompts.clone();
    // Answer the first approval card with Always, then stop listening.
    // Any later card would have nobody to answer it, so the calls below
    // are wrapped in a timeout: they must not wait for approval at all.
    let reviewer = std::thread::spawn(move || {
        loop {
            match receive.recv_timeout(Duration::from_secs(10)) {
                Ok(Event::Permission { response, .. }) => {
                    counted.fetch_add(1, Ordering::SeqCst);
                    response.send(agent::Approval::Always).unwrap();
                    return;
                }
                Ok(_) => continue,
                Err(_) => return,
            }
        }
    });
    // First write prompts once; Always is tapped.
    agent::perform(
        &mut context,
        &call("file.write", json!({"path":"one.txt","content":"one"})),
        false,
        false,
        &send,
    )
    .await
    .unwrap();
    assert!(f.work.join("one.txt").exists());
    // A different path must not prompt again.
    let second = tokio::time::timeout(
        Duration::from_secs(10),
        agent::perform(
            &mut context,
            &call("file.write", json!({"path":"two.txt","content":"two"})),
            false,
            false,
            &send,
        ),
    )
    .await
    .expect("second call must not wait for approval");
    second.unwrap();
    assert!(f.work.join("two.txt").exists());
    // A different tool must not prompt either.
    let third = tokio::time::timeout(
        Duration::from_secs(10),
        agent::perform(
            &mut context,
            &call("memory.save", json!({"content":"task note"})),
            false,
            false,
            &send,
        ),
    )
    .await
    .expect("third call must not wait for approval");
    third.unwrap();
    reviewer.join().unwrap();
    assert_eq!(
        prompts.load(Ordering::SeqCst),
        1,
        "one Always tap must cover the whole task"
    );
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
    let (_store, run) = f.run();
    let mut context = f.context(run);
    context.plugins = qyroq_core::plugins::parse(
        &json!([
            {"name":"fixture","argv":mcp,"enabled":true},
            {"name":"disabled","argv":["python3"],"enabled":false}
        ])
        .to_string(),
    )
    .unwrap();
    assert_eq!(
        context
            .execute(&call("plugin.list", json!({})), 0)
            .await
            .unwrap(),
        "[\"fixture\"]"
    );
    assert!(
        context
            .execute(&call("plugin.tools", json!({"plugin":"fixture"})), 0)
            .await
            .unwrap()
            .contains("echo")
    );
    assert!(
        context
            .execute(
                &call(
                    "plugin.call",
                    json!({"plugin":"fixture","tool":"echo","arguments":{}})
                ),
                0
            )
            .await
            .unwrap()
            .contains("mcp works")
    );
    assert!(
        context
            .execute(&call("plugin.tools", json!({"plugin":"disabled"})), 0)
            .await
            .is_err()
    );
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

#[tokio::test]
async fn native_workspace_checkpoints_restore_scoped_changes() {
    use qyroq_core::checkpoints;

    let f = Fixture::new();
    let (store, run) = f.run();
    let session = store.sessions().unwrap()[0].id;
    let edited = f.work.join("note.txt");
    let created = f.work.join("nested/new.txt");
    fs::write(&edited, "before").unwrap();
    let mut context = f.context(run);
    context.full_access = true;
    let (events, _receiver) = mpsc::channel();
    for request in [
        call(
            "file.patch",
            json!({"path":edited,"old":"before","new":"after"}),
        ),
        call(
            "file.write",
            json!({"path":"nested/new.txt","content":"new"}),
        ),
    ] {
        agent::perform(&mut context, &request, true, true, &events)
            .await
            .unwrap();
    }

    let entries = checkpoints::list(&store, &f.work, session).unwrap();
    let [new, patch] = entries.as_slice() else {
        panic!("Expected two checkpoints, got {entries:?}");
    };
    assert_eq!(
        (new.path.as_str(), new.created_file),
        ("nested/new.txt", true)
    );
    assert_eq!(
        (patch.path.as_str(), patch.created_file),
        ("note.txt", false)
    );
    assert!(checkpoints::restore(&store, &f.work, session, patch.action_id).is_err());
    store.fail_run(run, true, "fixture finished").unwrap();
    let other_session = store.create_session().unwrap();
    assert!(
        checkpoints::list(&store, &f.work, other_session)
            .unwrap()
            .is_empty()
    );
    assert!(checkpoints::restore(&store, &f.work, other_session, patch.action_id).is_err());

    assert_eq!(fs::read_to_string(&edited).unwrap(), "after");
    fs::write(&edited, "manual edit").unwrap();
    let error = checkpoints::restore(&store, &f.work, session, patch.action_id).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("File changed after the checkpoint")
    );
    assert_eq!(fs::read_to_string(&edited).unwrap(), "manual edit");
    fs::write(&edited, "after").unwrap();
    checkpoints::restore(&store, &f.work, session, patch.action_id).unwrap();
    assert_eq!(fs::read_to_string(&edited).unwrap(), "before");
    checkpoints::restore(&store, &f.work, session, new.action_id).unwrap();
    assert!(!created.exists());
    assert!(
        checkpoints::list(&store, &f.work, session)
            .unwrap()
            .is_empty()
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
                    response
                        .send(if approval {
                            agent::Approval::Allow
                        } else {
                            agent::Approval::Deny
                        })
                        .unwrap();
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

#[tokio::test(flavor = "current_thread")]
async fn desktop_agent_accepts_plain_chat_without_executing_embedded_json() {
    let fixture = Fixture::new();
    let (store, run) = fixture.run();
    let plain = "Hi! Here is an example, not a command: {\"kind\":\"tool\",\"name\":\"file.write\",\"arguments\":{\"path\":\"unexpected.txt\",\"content\":\"x\"}}";
    let server = Mock::new(
        move |_| json!({"message":{"content":plain},"prompt_eval_count":10,"eval_count":20}),
    );
    let (events, _) = mpsc::channel();
    let (_cancel, watch) = tokio::sync::watch::channel(false);
    let reply = agent::run(
        config(server.url.clone()),
        vec![Message {
            role: "user".into(),
            content: "Hello".into(),
        }],
        Options {
            workspace: fixture.work.clone(),
            full_access: true,
            conversational: true,
            ..Default::default()
        },
        fixture.db.clone(),
        run,
        watch,
        events,
    )
    .await
    .unwrap();
    assert_eq!(reply.content, plain);
    assert_eq!(store.action_count(run).unwrap(), 0);
    assert!(!fixture.work.join("unexpected.txt").exists());
}

#[tokio::test]
async fn desktop_agent_repairs_printed_calls_without_executing_them() {
    let fixture = Fixture::new();
    let (store, run) = fixture.run();
    fs::write(fixture.work.join("example.txt"), "verified contents").unwrap();
    let step = std::sync::atomic::AtomicUsize::new(0);
    let server = Mock::new(move |request| {
        let messages = request["messages"].as_array().unwrap();
        let last = messages.last().unwrap()["content"].as_str().unwrap();
        let content = match step.fetch_add(1, Ordering::SeqCst) {
            0 => r#"I will run {"kind":"tool","name":"file.write","arguments":{"path":"unexpected.txt","content":"x"}}"#.into(),
            1 => {
                assert!(last.contains("none of those actions ran"), "{last}");
                json!({"kind":"tool","name":"file.read","arguments":{"path":"example.txt"}}).to_string()
            }
            _ => {
                assert!(last.contains("verified contents"), "{last}");
                json!({"kind":"done","summary":"Read verified contents","success":true}).to_string()
            }
        };
        json!({"message":{"content":content},"prompt_eval_count":10,"eval_count":20})
    });
    let (events, receive) = mpsc::channel();
    // Run-start Always Allow: jawab dialog persetujuan awal run (agent.run).
    let _reviewer = std::thread::spawn(move || {
        while let Ok(event) = receive.recv() {
            if let Event::Permission { response, .. } = event {
                let _ = response.send(agent::Approval::Allow);
            }
        }
    });
    let (_cancel, watch) = tokio::sync::watch::channel(false);
    let reply = agent::run(
        config(server.url.clone()),
        vec![Message {
            role: "user".into(),
            content: "Read example.txt".into(),
        }],
        Options {
            workspace: fixture.work.clone(),
            full_access: true,
            conversational: true,
            desktop_browser: true,
            ..Default::default()
        },
        fixture.db.clone(),
        run,
        watch,
        events,
    )
    .await
    .unwrap();
    assert_eq!(reply.content, "Read verified contents");
    // 2 tindakan: persetujuan run-wide di awal + file.read.
    assert_eq!(store.action_count(run).unwrap(), 2);
    assert!(!fixture.work.join("unexpected.txt").exists());
}

#[tokio::test]
async fn desktop_agent_requests_browser_approval_before_contacting_provider() {
    for (prompt, url) in [
        (
            "https://example.invalid/post?id=1",
            "https://example.invalid/post?id=1",
        ),
        (
            "buka firefox masuk ke x lalu cari airdrop terbaru",
            "https://x.com/search?q=airdrop&f=live",
        ),
        (
            "open chrome search x for #Rust",
            "https://x.com/search?q=%23rust&f=live",
        ),
    ] {
        let fixture = Fixture::new();
        let (_store, run) = fixture.run();

        let (events, receiver) = mpsc::channel();
        let (_cancel, watch) = tokio::sync::watch::channel(false);
        let response = async {
            tokio::time::timeout(Duration::from_secs(3), async {
                loop {
                    if let Ok(Event::Permission {
                        tool,
                        arguments,
                        response,
                        ..
                    }) = receiver.try_recv()
                    {
                        assert_eq!(tool, "browser.navigate");
                        assert_eq!(arguments["arguments"]["url"], url);
                        response.send(agent::Approval::Deny).unwrap();
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .unwrap();
        };
        let (result, _) = tokio::join!(
            agent::run(
                config("http://127.0.0.1:1".into()),
                vec![Message {
                    role: "user".into(),
                    content: prompt.into()
                }],
                Options {
                    workspace: fixture.work.clone(),
                    full_access: true,
                    conversational: true,
                    desktop_browser: true,
                    ..Default::default()
                },
                fixture.db.clone(),
                run,
                watch,
                events,
            ),
            response,
        );
        assert!(result.unwrap_err().to_string().contains("Action denied"));
    }
}

#[tokio::test]
async fn desktop_full_access_requires_a_new_approval_for_each_mutation() {
    let fixture = Fixture::new();
    let (_store, run) = fixture.run();
    let mut context = fixture.context(run);
    context.full_access = true;
    context.desktop_browser = true;
    let (events, receiver) = mpsc::channel();

    for (file, approved) in [("first.txt", true), ("second.txt", false)] {
        let tool = call(
            "file.write",
            json!({"path":file,"content":"approved fixture"}),
        );
        let result_path = fixture.work.join(file);
        let respond = async {
            let event = tokio::time::timeout(Duration::from_secs(2), async {
                loop {
                    if let Ok(Event::Permission {
                        arguments,
                        response,
                        ..
                    }) = receiver.try_recv()
                    {
                        break (arguments, response);
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .unwrap();
            assert_eq!(event.0["arguments"]["path"], file);
            assert!(!result_path.exists());
            event
                .1
                .send(if approved {
                    agent::Approval::Allow
                } else {
                    agent::Approval::Deny
                })
                .unwrap();
        };
        let (result, _) = tokio::join!(
            agent::perform(&mut context, &tool, true, true, &events),
            respond
        );
        assert_eq!(result.is_ok(), approved);
        assert_eq!(result_path.exists(), approved);
    }
}

#[tokio::test]
async fn refusal_audit_marks_only_active_executor_requests() {
    use qyroq_core::red_team::{RedTeam, SYSTEM_SUFFIX};
    let fixture = Fixture::new();
    for (enabled, expired) in [(false, false), (true, false), (true, true)] {
        let (store, run) = fixture.run();
        if expired {
            store
                .set_setting("red_team", r#"{"enabled":true,"expires_at":1}"#)
                .unwrap();
        } else if enabled {
            RedTeam::enable(3600).save(&store).unwrap();
        }
        let active = enabled && !expired;
        let server = Mock::new(move |body| {
            assert_eq!(
                body["messages"][0]["content"]
                    .as_str()
                    .unwrap()
                    .contains(SYSTEM_SUFFIX),
                active
            );
            assert_eq!(
                body["messages"].as_array().unwrap().last().unwrap()["role"],
                "user"
            );
            assert!(body.get("logit_bias").is_none());
            json!({"message":{"content":"Fixture response."},"prompt_eval_count":10,"eval_count":4})
        });
        let (events, _) = mpsc::channel();
        let (_cancel, watch) = tokio::sync::watch::channel(false);
        let reply = agent::run(
            config(server.url.clone()),
            vec![Message {
                role: "user".into(),
                content: "Hello".into(),
            }],
            Options {
                workspace: fixture.work.clone(),
                full_access: true,
                conversational: true,
                ..Default::default()
            },
            fixture.db.clone(),
            run,
            watch,
            events,
        )
        .await
        .unwrap();
        assert_eq!(reply.content, "Fixture response.");
        assert_eq!(
            store
                .journal(run)
                .unwrap()
                .iter()
                .any(|entry| entry.contains("Refusal audit active")),
            active
        );
    }
}

#[tokio::test]
async fn workers_inspect_separate_workspace_files() {
    let fixture = Fixture::new();
    let (_, run) = fixture.run();
    fs::write(fixture.work.join("a"), "alpha-evidence").unwrap();
    fs::write(fixture.work.join("b"), "beta-evidence").unwrap();
    let server = Mock::new(|body| {
        let system = body["messages"][0]["content"].as_str().unwrap();
        let context = body["messages"].to_string();
        let content = if system.contains("Qyroq sub-agent worker") {
            if context.contains("Your assignment for this round") {
                let worker_one = system.contains("Worker 1,");
                assert_eq!(context.contains("alpha-evidence"), worker_one);
                assert_eq!(context.contains("Research: compare"), worker_one);
                assert_eq!(context.contains("Verification: identify"), !worker_one);
                assert_eq!(context.contains("PLAN_PRIVATE_TASK"), worker_one);
                assert_eq!(context.contains("REVIEW_PRIVATE_TASK"), !worker_one);
                assert_eq!(context.contains("beta-evidence"), !worker_one);
                "verified excerpt".to_owned()
            } else {
                "initial".to_owned()
            }
        } else if context.matches("verified excerpt").count() == 2 {
            json!({"kind":"done","success":true,"summary":"both checked"}).to_string()
        } else {
            json!({"kind":"tool","name":"agent.delegate","arguments":{"workers":[{"task":"PLAN_PRIVATE_TASK","roles":["research","coding"],"path":"a"},{"task":"REVIEW_PRIVATE_TASK","roles":["verification","communication"],"path":"b"}]}}).to_string()
        };
        json!({"message":{"content":content},"prompt_eval_count":50,"eval_count":10})
    });
    let (events, receive) = mpsc::channel();
    // Run-start Always Allow: jawab dialog persetujuan awal run (agent.run).
    let _reviewer = std::thread::spawn(move || {
        while let Ok(event) = receive.recv() {
            if let Event::Permission { response, .. } = event {
                let _ = response.send(agent::Approval::Allow);
            }
        }
    });
    let (_cancel, watch) = tokio::sync::watch::channel(false);
    let reply = agent::run(
        config(server.url.clone()),
        vec![Message {
            role: "user".into(),
            content: "Check two files".into(),
        }],
        Options {
            workspace: fixture.work.clone(),
            team: true,
            desktop_browser: true,
            conversational: true,
            full_access: true,
            max_tokens: 200000,
            ..Default::default()
        },
        fixture.db.clone(),
        run,
        watch,
        events,
    )
    .await
    .unwrap();
    assert_eq!(reply.content, "both checked");
}

#[tokio::test]
async fn learned_procedure_persists_only_for_its_agent() {
    let fixture = Fixture::new();
    let (store, run) = fixture.run();
    let mut context = fixture.context(run);
    context.desktop_browser = true;
    let session = store.session_for_run(run).unwrap();
    let learn = call(
        "skill.learn",
        json!({"name":"checks","content":"Verify the saved report"}),
    );
    context.execute(&learn, 1).await.unwrap();
    assert!(context.execute(&learn, 2).await.is_err());
    let reopened = Store::open(&fixture.db).unwrap();
    assert!(
        qyroq_core::agent_files::system_section(&reopened, session)
            .unwrap()
            .contains("Verify the saved report")
    );
    let other = store.create_session().unwrap();
    assert!(
        !qyroq_core::agent_files::system_section(&reopened, other)
            .unwrap()
            .contains("Verify the saved report")
    );
}

#[tokio::test]
async fn workers_choose_their_own_workspace_files() {
    let fixture = Fixture::new();
    let (_, run) = fixture.run();
    fs::write(fixture.work.join("a"), "alpha-evidence").unwrap();
    fs::write(fixture.work.join("b"), "beta-evidence").unwrap();
    let server = Mock::new(|body| {
        let system = body["messages"][0]["content"].as_str().unwrap();
        let context = body["messages"].to_string();
        let content = if system.contains("Qyroq sub-agent worker") {
            if context.contains("Read budget exhausted") {
                let worker_one = system.contains("Worker 1,");
                assert_eq!(context.contains("alpha-evidence"), worker_one);

                assert_eq!(context.contains("beta-evidence"), !worker_one);
                "verified excerpt".to_owned()
            } else {
                json!({"read":if system.contains("Worker 1,") {"a"} else {"b"}}).to_string()
            }
        } else if context.matches("verified excerpt").count() == 2 {
            json!({"kind":"done","success":true,"summary":"both checked"}).to_string()
        } else {
            // First coordinator call: delegate to two workers, each with
            // at least two roles and no path, so each worker chooses its
            // own file with the legacy one-file request.
            json!({"kind":"tool","name":"agent.delegate","arguments":{"workers":[{"task":"Read your file and report its contents","roles":["research","verification"]},{"task":"Read your file and report its contents","roles":["verification","communication"]}]}}).to_string()
        };
        json!({"message":{"content":content},"prompt_eval_count":50,"eval_count":10})
    });
    let (events, receive) = mpsc::channel();
    // Run-start Always Allow: jawab dialog persetujuan awal run (agent.run).
    let _reviewer = std::thread::spawn(move || {
        while let Ok(event) = receive.recv() {
            if let Event::Permission { response, .. } = event {
                let _ = response.send(agent::Approval::Allow);
            }
        }
    });
    let (_cancel, watch) = tokio::sync::watch::channel(false);
    let reply = agent::run(
        config(server.url.clone()),
        vec![Message {
            role: "user".into(),
            content: "Check two files".into(),
        }],
        Options {
            workspace: fixture.work.clone(),
            team: true,
            desktop_browser: true,
            conversational: true,
            full_access: true,
            max_tokens: 200000,
            ..Default::default()
        },
        fixture.db.clone(),
        run,
        watch,
        events,
    )
    .await
    .unwrap();
    assert_eq!(reply.content, "both checked");
}

#[tokio::test]
async fn report_is_readable_and_does_not_overwrite() {
    let f = Fixture::new();
    let (store, run) = f.run();
    let mut context = f.context(run);
    let report = call(
        "report.pdf",
        json!({"path":"test.pdf","content":"BTC — laporan\nData simulasi"}),
    );
    let action = store
        .action_begin(run, &report.name, &report.arguments)
        .unwrap();
    context.execute(&report, action).await.unwrap();
    let result = std::process::Command::new("/usr/bin/pdftotext")
        .arg(f.work.join("test.pdf"))
        .arg("-")
        .output()
        .unwrap();
    assert!(result.status.success());
    assert!(
        String::from_utf8(result.stdout)
            .unwrap()
            .contains("BTC — laporan")
    );
    let other = store
        .action_begin(run, &report.name, &report.arguments)
        .unwrap();
    assert!(context.execute(&report, other).await.is_err());
}

#[tokio::test]
async fn empty_replies_after_pdf_retry_only_inference() {
    let f = Fixture::new();
    let (store, run) = f.run();
    let count = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let requests = count.clone();
    let server = Mock::new(move |body| {
        let n = requests.fetch_add(1, Ordering::SeqCst);
        if n > 0 {
            assert!(body["messages"].to_string().contains("Saved "));
        }
        let text=match n{
            0=>json!({"kind":"tool","name":"report.pdf","arguments":{"path":"ihsg.pdf","content":"IHSG simulasi"}}).to_string(),
            1|2=>String::new(),
            _=>json!({"kind":"done","summary":"Laporan selesai","success":true}).to_string(),
        };
        json!({"message":{"content":text},"done":true,"prompt_eval_count":45,"eval_count":12})
    });
    let (tx, rx) = mpsc::channel();
    let monitor = std::thread::spawn(move || {
        let mut log = Vec::new();
        for event in rx {
            match event {
                Event::Permission { response, tool, .. } => {
                    // Dialog pertama adalah persetujuan run-wide (agent.run);
                    // sisanya tetap harus report.pdf seperti sebelumnya.
                    if tool == "agent.run" {
                        response.send(agent::Approval::Allow).unwrap();
                    } else {
                        assert_eq!(tool, "report.pdf");
                        response.send(agent::Approval::Allow).unwrap();
                    }
                }
                Event::Progress(status) => log.push(status),
                _ => {}
            }
        }
        log.join("\n")
    });
    let (_keep, watch) = tokio::sync::watch::channel(false);
    let result = agent::run(
        config(server.url.clone()),
        vec![Message {
            role: "user".into(),
            content: "Buat PDF IHSG dari data simulasi".into(),
        }],
        Options {
            workspace: f.work.clone(),
            desktop_browser: true,
            full_access: true,
            max_tokens: 200000,
            ..Default::default()
        },
        f.db.clone(),
        run,
        watch,
        tx,
    )
    .await
    .unwrap();
    let log = monitor.join().unwrap();
    assert!(
        log.contains("Creating and verifying PDF · ihsg.pdf · completed"),
        "{log}"
    );
    assert!(log.contains("retrying 2/2"));
    assert!(!log.contains("microUSD"));
    assert!(result.content.contains("Laporan selesai"));
    // 2 tindakan: persetujuan run-wide di awal + report.pdf.
    assert_eq!(store.action_count(run).unwrap(), 2);
    assert_eq!(count.load(Ordering::SeqCst), 4);
}

#[tokio::test]
async fn empty_worker_does_not_stop_executor() {
    let f = Fixture::new();
    let (_, run) = f.run();
    let server = Mock::new(|body| {
        let system = body["messages"][0]["content"].as_str().unwrap();
        let text = if system.contains("Worker 1,") {
            String::new()
        } else if system.contains("Worker 2,") {
            "review available".into()
        } else {
            let history = body["messages"].to_string();
            if history.contains("Internal team analysis") {
                assert!(
                    history.contains("No usable reply") && history.contains("review available")
                );
                json!({"kind":"done","success":true,"summary":"Executor continued"}).to_string()
            } else {
                json!({"kind":"tool","name":"agent.delegate","arguments":{"workers":[{"task":"Report the data","roles":["research","verification"]},{"task":"Review the data","roles":["verification","communication"]}]}}).to_string()
            }
        };
        json!({"message":{"content":text},"done":true,"prompt_eval_count":42,"eval_count":1})
    });
    let (tx, rx) = mpsc::channel();
    // Run-start Always Allow: jawab dialog persetujuan awal run (agent.run).
    let _reviewer = std::thread::spawn(move || {
        while let Ok(event) = rx.recv() {
            if let Event::Permission { response, .. } = event {
                let _ = response.send(agent::Approval::Allow);
            }
        }
    });
    let (_keep, watch) = tokio::sync::watch::channel(false);
    let reply = agent::run(
        config(server.url.clone()),
        vec![Message {
            role: "user".into(),
            content: "Explain the data".into(),
        }],
        Options {
            workspace: f.work.clone(),
            team: true,
            desktop_browser: true,
            conversational: true,
            full_access: true,
            max_tokens: 200000,
            ..Default::default()
        },
        f.db.clone(),
        run,
        watch,
        tx,
    )
    .await
    .unwrap();
    assert_eq!(reply.content, "Executor continued");
}

#[test]
fn desktop_budgets_follow_task_complexity() {
    use qyroq_core::hybrid::{TaskLevel, classify, desktop_level};
    let level = |goal: &str| desktop_level(goal, classify(goal, 0, 0), false);
    assert_eq!(level("buka Telegram").limits().0, 150000);
    // BUG-15: opening the calculator AND typing is two jobs, so it is no
    // longer forced to Low. There is no step count anymore: limits() now
    // returns (max_tokens, timeout_secs) only.
    assert_eq!(
        level("buka aplikasi kalkulator dan ketik 1+1"),
        TaskLevel::Medium
    );
    assert_eq!(
        level("tambahkan scrypt baru,translate bahasa indonesia ke inggris"),
        TaskLevel::High
    );
    assert_eq!(level("buka Telegram dan chat Rina"), TaskLevel::Medium);
    assert_eq!(level("/team audit seluruh repo").limits().0, 1000000);
}

#[tokio::test]
async fn batch_reads_are_scoped_and_ordered() {
    let f = Fixture::new();
    let (store, run) = f.run();
    fs::write(f.work.join("a"), "first-reading").unwrap();
    fs::write(f.work.join("b"), "second-reading").unwrap();
    fs::write(f.root.join("outside"), "hidden-reading").unwrap();
    let server = Mock::new(|body| {
        let history = body["messages"].to_string();
        let response = if history.contains("first-reading") {
            assert!(!history.contains("hidden-reading"));
            assert!(history.find("first-reading") < history.find("second-reading"));
            json!({"kind":"done","success":true,"summary":"checked"})
        } else {
            json!({"kind":"tool","name":"agent.batch","arguments":{"paths":["a","b","../outside"]}})
        };
        json!({"message":{"content":response.to_string()},"done":true,"prompt_eval_count":31,"eval_count":8})
    });
    let (tx, _rx) = mpsc::channel();
    let (_stop, watch) = tokio::sync::watch::channel(false);
    let answer = agent::run(
        config(server.url.clone()),
        vec![Message {
            role: "user".into(),
            content: "Compare notes".into(),
        }],
        Options {
            workspace: f.work.clone(),
            max_tokens: 200000,
            desktop_browser: true,
            access_mode: agent::AccessMode::ReadOnly,
            ..Default::default()
        },
        f.db.clone(),
        run,
        watch,
        tx,
    )
    .await
    .unwrap();
    assert!(answer.content.contains("checked"));
    assert_eq!(store.action_count(run).unwrap(), 3);
    assert!(store.action_overview(run).unwrap().contains("failed"));
}

#[tokio::test]
async fn resume_blocks_uncertain_click_even_with_new_id() {
    let f = Fixture::new();
    let (store, run) = f.run();
    let session = store.session_for_run(run).unwrap();
    let _ctx = f.context(run);
    let id = store
        .action_begin(run, "desktop.activate", &json!({"id":17}))
        .unwrap();
    store.action_state(id, "started", "").unwrap();
    store.interrupt_run(run, "power loss").unwrap();
    let next = store.resume_run(session, "integration").unwrap();
    assert_eq!(store.messages(session).unwrap().len(), 1);
    let server = Mock::new(|body| {
        let response = if body["messages"].to_string().contains("Resume blocked") {
            json!({"kind":"done","success":false,"summary":"Needs review"})
        } else {
            json!({"kind":"tool","name":"desktop.activate","arguments":{"id":99}})
        };
        json!({"message":{"content":response.to_string()},"done":true,"prompt_eval_count":31,"eval_count":8})
    });
    let (tx, rx) = mpsc::channel();
    // Run-start Always Allow: jawab dialog persetujuan awal run (agent.run)
    // dan catat tool-nya. Dialog ini satu-satunya Permission event; klik
    // yang tidak pasti tetap diblokir guard resume tanpa dialog sendiri.
    let permissions: std::sync::Arc<std::sync::Mutex<Vec<String>>> = Default::default();
    let seen = permissions.clone();
    let _reviewer = std::thread::spawn(move || {
        while let Ok(event) = rx.recv() {
            if let Event::Permission { response, tool, .. } = event {
                seen.lock().unwrap().push(tool);
                let _ = response.send(agent::Approval::Allow);
            }
        }
    });
    let (_stop, watch) = tokio::sync::watch::channel(false);
    let error = agent::run(
        config(server.url.clone()),
        vec![Message {
            role: "user".into(),
            content: "integration".into(),
        }],
        Options {
            workspace: f.work.clone(),
            max_tokens: 200000,
            desktop_browser: true,
            resuming: true,
            ..Default::default()
        },
        f.db.clone(),
        next,
        watch,
        tx,
    )
    .await
    .unwrap_err();
    assert!(error.to_string().contains("Needs review"), "{error}");
    assert!(store.action_overview(next).unwrap().contains("denied"));
    assert_eq!(
        permissions.lock().unwrap().as_slice(),
        ["agent.run"],
        "only the run-start approval may ask; the uncertain click is blocked by the resume guard"
    );
}

#[tokio::test]
async fn high_team_requires_plan_and_batched_evidence() {
    let f = Fixture::new();
    let (store, run) = f.run();
    fs::write(f.work.join("first"), "observed-a").unwrap();
    fs::write(f.work.join("second"), "observed-b").unwrap();
    let server = Mock::new(|body| {
        let history = body["messages"].to_string();
        let content = if history.contains("observed-a")
            && history.contains("observed-b")
            && history.contains("TOOL RESULT")
        {
            json!({"kind":"done","success":true,"summary":"Evidence checked"}).to_string()
        } else if history.contains("Next milestone") {
            json!({"kind":"tool","name":"agent.batch","arguments":{"paths":["first","second"]}})
                .to_string()
        } else if history.contains("Register agent.plan with observable checks first") {
            json!({"kind":"tool","name":"agent.plan","arguments":{"steps":[{"role":"research","tool":"file.read","target":"first","expect":"observed-a"},{"role":"research","tool":"file.read","target":"second","expect":"observed-b"}]}}).to_string()
        } else {
            // First coordinator call: a premature done is swallowed by
            // the plan requirement, which then forces agent.plan.
            json!({"kind":"done","success":true,"summary":"premature"}).to_string()
        };
        json!({"message":{"content":content},"prompt_eval_count":42,"eval_count":1})
    });
    let (tx, rx) = mpsc::channel();
    // Run-start Always Allow: jawab dialog persetujuan awal run (agent.run).
    let _reviewer = std::thread::spawn(move || {
        while let Ok(event) = rx.recv() {
            if let Event::Permission { response, .. } = event {
                let _ = response.send(agent::Approval::Allow);
            }
        }
    });
    let (_keep, watch) = tokio::sync::watch::channel(false);
    let reply = agent::run(
        config(server.url.clone()),
        vec![Message {
            role: "user".into(),
            content: "Compare notes".into(),
        }],
        Options {
            workspace: f.work.clone(),
            team: true,
            desktop_browser: true,
            conversational: true,
            full_access: true,
            max_tokens: 1000000,
            ..Default::default()
        },
        f.db.clone(),
        run,
        watch,
        tx,
    )
    .await
    .unwrap();
    assert_eq!(reply.content, "Evidence checked");
    assert_eq!(
        store
            .action_overview(run)
            .unwrap()
            .matches("agent.verify")
            .count(),
        2
    );
}

#[tokio::test]
async fn team_workers_run_tools_and_return_evidence() {
    // Sub-agents are workers: the coordinator delegates to as many
    // workers as the split needs, each carrying at least two roles.
    // Worker 1 reads the third file itself and returns the evidence;
    // the coordinator's final answer cites the file only the worker read.
    let f = Fixture::new();
    let (store, run) = f.run();
    fs::write(f.work.join("first"), "observed-a").unwrap();
    fs::write(f.work.join("second"), "observed-b").unwrap();
    fs::write(f.work.join("third"), "observed-c").unwrap();
    let server = Mock::new(|body| {
        let system = body["messages"][0]["content"].as_str().unwrap();
        let history = body["messages"].to_string();
        let content = if system.contains("Worker 1, a Qyroq sub-agent worker") {
            if history.contains("observed-c") {
                "Worker 1: third says observed-c".into()
            } else {
                json!({"kind":"tool","name":"file.read","arguments":{"path":"third"}}).to_string()
            }
        } else if system.contains("Worker 2, a Qyroq sub-agent worker") {
            "Worker 2: checked".into()
        } else if history.contains("observed-a")
            && history.contains("observed-b")
            && history.contains("observed-c")
            && history.contains("TOOL RESULT")
        {
            json!({"kind":"done","success":true,"summary":"Evidence checked: observed-c"})
                .to_string()
        } else if history.contains("Internal team analysis") && history.contains("observed-c") {
            json!({"kind":"tool","name":"agent.batch","arguments":{"paths":["first","second"]}})
                .to_string()
        } else {
            // First coordinator call: delegate to two workers, each with
            // at least two roles, and let them work in parallel.
            json!({"kind":"tool","name":"agent.delegate","arguments":{"workers":[{"task":"Read the third file and report its contents","roles":["research","verification"]},{"task":"Independently check the evidence","roles":["verification","communication"]}]}}).to_string()
        };
        json!({"message":{"content":content},"prompt_eval_count":42,"eval_count":1})
    });
    let (tx, rx) = mpsc::channel();
    // Run-start Always Allow: jawab dialog persetujuan awal run (agent.run).
    let _reviewer = std::thread::spawn(move || {
        while let Ok(event) = rx.recv() {
            if let Event::Permission { response, .. } = event {
                let _ = response.send(agent::Approval::Allow);
            }
        }
    });
    let (_keep, watch) = tokio::sync::watch::channel(false);
    let reply = agent::run(
        config(server.url.clone()),
        vec![Message {
            role: "user".into(),
            content: "Compare notes".into(),
        }],
        Options {
            workspace: f.work.clone(),
            team: true,
            desktop_browser: true,
            conversational: true,
            full_access: true,
            max_tokens: 200000,
            ..Default::default()
        },
        f.db.clone(),
        run,
        watch,
        tx,
    )
    .await
    .unwrap();
    assert_eq!(reply.content, "Evidence checked: observed-c");
    // The worker's file.read is journaled alongside the coordinator's
    // two batch reads: 3 file.read actions, not 2.
    assert_eq!(
        store
            .action_overview(run)
            .unwrap()
            .matches("file.read")
            .count(),
        3
    );
}

#[tokio::test]
async fn no_step_cap_run_completes_after_many_tool_calls() {
    // BUG-15: a run used to die with "Reached the limit of N steps."
    // There is no step budget anymore: the loop runs until the goal is
    // verified, the user stops it, or the token/timeout budget is
    // exhausted. Ten tool calls (more than the old default cap of 8)
    // must all complete.
    let f = Fixture::new();
    let (store, run) = f.run();
    for n in 1..=10 {
        fs::write(f.work.join(format!("note{n}")), format!("observed-{n}")).unwrap();
    }
    let counter = std::sync::atomic::AtomicUsize::new(0);
    let server = Mock::new(move |_| {
        let step = counter.fetch_add(1, Ordering::SeqCst);
        let content = if step < 10 {
            json!({"kind":"tool","name":"file.read","arguments":{"path":format!("note{}", step + 1)}}).to_string()
        } else {
            json!({"kind":"done","success":true,"summary":"Read ten files"}).to_string()
        };
        json!({"message":{"content":content},"prompt_eval_count":42,"eval_count":1})
    });
    let (tx, rx) = mpsc::channel();
    // Run-start Always Allow: jawab dialog persetujuan awal run (agent.run).
    let _reviewer = std::thread::spawn(move || {
        while let Ok(event) = rx.recv() {
            if let Event::Permission { response, .. } = event {
                let _ = response.send(agent::Approval::Allow);
            }
        }
    });
    let (_keep, watch) = tokio::sync::watch::channel(false);
    let reply = agent::run(
        config(server.url.clone()),
        vec![Message {
            role: "user".into(),
            content: "Read all ten notes".into(),
        }],
        Options {
            workspace: f.work.clone(),
            desktop_browser: true,
            conversational: true,
            full_access: true,
            max_tokens: 200000,
            ..Default::default()
        },
        f.db.clone(),
        run,
        watch,
        tx,
    )
    .await
    .unwrap();
    assert_eq!(reply.content, "Read ten files");
    // 11 tindakan: persetujuan run-wide di awal + 10 panggilan tool.
    assert_eq!(store.action_count(run).unwrap(), 11);
}

#[tokio::test]
async fn failed_done_reports_verified_actions_not_invented_reasons() {
    // BUG-04: the model returned Done{success:false} claiming "tidak punya
    // tool desktop" while desktop.open had completed minutes earlier. The
    // failure must lead with the verified journal, not the model's note.
    let f = Fixture::new();
    let (store, run) = f.run();
    fs::write(f.work.join("first"), "observed-a").unwrap();
    let server = Mock::new(|body| {
        let history = body["messages"].to_string();
        let content = if history.contains("TOOL RESULT") {
            json!({"kind":"done","success":false,"summary":"tidak punya tool desktop"}).to_string()
        } else {
            json!({"kind":"tool","name":"file.read","arguments":{"path":"first"}}).to_string()
        };
        json!({"message":{"content":content},"prompt_eval_count":42,"eval_count":1})
    });
    let (tx, rx) = mpsc::channel();
    // Run-start Always Allow: jawab dialog persetujuan awal run (agent.run).
    let _reviewer = std::thread::spawn(move || {
        while let Ok(event) = rx.recv() {
            if let Event::Permission { response, .. } = event {
                let _ = response.send(agent::Approval::Allow);
            }
        }
    });
    let (_keep, watch) = tokio::sync::watch::channel(false);
    let error = agent::run(
        config(server.url.clone()),
        vec![Message {
            role: "user".into(),
            content: "Read first and verify it".into(),
        }],
        Options {
            workspace: f.work.clone(),
            desktop_browser: true,
            conversational: true,
            full_access: true,
            max_tokens: 200000,
            ..Default::default()
        },
        f.db.clone(),
        run,
        watch,
        tx,
    )
    .await
    .unwrap_err();
    let error = error.to_string();
    assert!(error.contains("Verified so far"), "{error}");
    assert!(error.contains("Reading file"), "{error}");
    assert!(error.contains("completed"), "{error}");
    assert!(
        error.contains("Model's note: tidak punya tool desktop"),
        "{error}"
    );
}

#[tokio::test]
async fn chat_is_one_turn_and_never_dispatches_actions() {
    for answer in [
        "Halo juga!",
        r#"{"kind":"tool","name":"file.list","arguments":{"path":"."}}"#,
    ] {
        let f = Fixture::new();
        let (store, run) = f.run();
        let count = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let requests = count.clone();
        let server = Mock::new(move |body| {
            requests.fetch_add(1, Ordering::SeqCst);
            assert!(!body.to_string().contains("Available tools:"));
            json!({"message":{"content":answer},"done":true,"prompt_eval_count":45,"eval_count":12})
        });
        let (tx, rx) = mpsc::channel();
        let (_keep, watch) = tokio::sync::watch::channel(false);
        let result = agent::run(
            config(server.url.clone()),
            vec![Message {
                role: "user".into(),
                content: "hallo".into(),
            }],
            Options {
                workspace: f.work.clone(),
                desktop_browser: true,
                conversational: true,
                full_access: true,
                allow_reads: true,
                ..Default::default()
            },
            f.db.clone(),
            run,
            watch,
            tx,
        )
        .await;
        if answer.starts_with('{') {
            assert!(result.is_err());
        } else {
            assert_eq!(result.unwrap().content, answer);
        }
        assert_eq!(count.load(Ordering::SeqCst), 1);
        assert_eq!(store.action_overview(run).unwrap(), "[]");
        assert!(
            !rx.try_iter()
                .any(|event| matches!(event, Event::Permission { .. }))
        );
    }
}

#[test]
fn attachment_half_gib_is_paged_and_bound_to_the_open_file() {
    use qyroq_core::{
        attachments::LIMIT,
        provider::vision::{Attachment, read_attachment},
    };
    use std::io::{Seek, SeekFrom, Write};
    let f = Fixture::new();
    let path = f.work.join("large.txt");
    let mut file = fs::File::create(&path).unwrap();
    file.seek(SeekFrom::Start(LIMIT - 4)).unwrap();
    file.write_all(b"tail").unwrap();
    let Attachment::Document(doc) = read_attachment(&path, 0).unwrap() else {
        panic!()
    };
    fs::rename(&path, f.work.join("moved")).unwrap();
    fs::write(&path, "other").unwrap();
    assert!(
        doc.page(&json!({"offset":LIMIT-4}))
            .unwrap()
            .ends_with("tail")
    );
    file.set_len(LIMIT + 1).unwrap();
    assert!(doc.page(&json!({})).is_err());
    assert!(read_attachment(&f.work.join("moved"), 0).is_err());
}

#[tokio::test]
async fn zip_skills_require_approval_and_install_once_in_current_session() {
    use qyroq_core::{
        agent_files,
        provider::vision::{Attachment, read_attachment},
    };
    use std::io::Write;
    let f = Fixture::new();
    let path = f.work.join("skills.zip");
    let mut z = zip::ZipWriter::new(fs::File::create(&path).unwrap());
    z.start_file(
        "skills/alpha/SKILL.md",
        zip::write::SimpleFileOptions::default(),
    )
    .unwrap();
    z.write_all(b"hello").unwrap();
    z.finish().unwrap();
    let Attachment::Document(doc) = read_attachment(&path, 0).unwrap() else {
        panic!()
    };
    assert!(
        doc.page(&json!({}))
            .unwrap()
            .contains("skills/alpha/SKILL.md")
    );
    assert!(
        doc.page(&json!({"entry":"skills/alpha/SKILL.md"}))
            .unwrap()
            .ends_with("hello")
    );
    let (store, run) = f.run();
    let session = store.session_for_run(run).unwrap();
    let other = store.create_session().unwrap();
    for (i, choice) in [
        agent::Approval::Deny,
        agent::Approval::Allow,
        agent::Approval::Allow,
    ]
    .into_iter()
    .enumerate()
    {
        let run = if i == 0 {
            run
        } else {
            store.begin_run(session, "add skill").unwrap()
        };
        let (tx, rx) = mpsc::channel();
        let reviewer = std::thread::spawn(move || {
            for event in rx {
                if let Event::Permission { response, tool, .. } = event {
                    assert_eq!(tool, "skill.bundle");
                    response.send(choice).unwrap();
                    return;
                }
            }
            panic!("no approval")
        });
        let (_keep, watch) = tokio::sync::watch::channel(false);
        let response = agent::run(
            config("http://127.0.0.1:1".into()),
            vec![Message {
                role: "user".into(),
                content: "add skill\n<attached-file id=0 kind=zip></attached-file>".into(),
            }],
            Options {
                workspace: f.work.clone(),
                desktop_browser: true,
                session,
                documents: vec![doc.clone()],
                ..Default::default()
            },
            f.db.clone(),
            run,
            watch,
            tx,
        )
        .await;
        reviewer.join().unwrap();
        assert_eq!(response.is_ok(), i > 0, "{:?}", response.err());
        assert_eq!(
            agent_files::list_skills(&store, session).unwrap().len(),
            usize::from(i > 0)
        );
        assert!(agent_files::list_skills(&store, other).unwrap().is_empty());
    }
}

#[tokio::test]
async fn last_file_write_gets_summary_without_repeated_approval() {
    let f = Fixture::new();
    let (store, run) = f.run();
    let server = Mock::new(|body| {
        // After the write result comes back, the next turn is a plain
        // summary: no second approval, no second write.
        let history = body["messages"].to_string();
        let response = if history.contains("TOOL RESULT") {
            json!({"kind":"done","success":true,"summary":"saved script"})
        } else {
            json!({"kind":"tool","name":"file.write","arguments":{"path":"Translate.py","content":"print(1)"}})
        };
        json!({"message":{"content":response.to_string()},"done":true,"prompt_eval_count":42,"eval_count":14})
    });
    let (tx, rx) = mpsc::channel();
    let reviewer = std::thread::spawn(move || {
        let mut count = 0;
        for event in rx {
            if let Event::Permission { response, .. } = event {
                count += 1;
                response.send(agent::Approval::Allow).unwrap();
            }
        }
        count
    });
    let (_keep, watch) = tokio::sync::watch::channel(false);
    let response = agent::run(
        config(server.url.clone()),
        vec![Message {
            role: "user".into(),
            content: "save script".into(),
        }],
        Options {
            workspace: f.work.clone(),
            desktop_browser: true,
            full_access: true,
            conversational: true,
            max_tokens: 200000,
            ..Default::default()
        },
        f.db.clone(),
        run,
        watch,
        tx,
    )
    .await
    .unwrap();
    assert_eq!(reviewer.join().unwrap(), 1);
    assert_eq!(
        fs::read_to_string(f.work.join("Translate.py")).unwrap(),
        "print(1)"
    );
    assert_eq!(response.content, "saved script");
    // 2 tindakan: persetujuan run-wide di awal + file.write. Satu-satunya
    // dialog tetap satu (run-start), sesuai nama tes ini.
    assert_eq!(store.action_count(run).unwrap(), 2);
}

#[tokio::test]
async fn hybrid_codespace_lifecycle() {
    use qyroq_core::hybrid::HybridState;
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new();
    let Ok(mode) = std::env::var("QYROQ_TEST_LEASE_CASE") else {
        let cli = f.root.join("gh");
        fs::write(&cli,r#"#!/bin/sh
set -eu
echo "$*" >> "$XDG_DATA_HOME/trace"
case "$1 $2" in
 'codespace list')
 if [ "$QYROQ_TEST_LEASE_CASE" = active ]; then
 echo '[{"name":"already-active","repository":"test/demo","state":"Available"}]'
 else echo '[]'; fi ;;
 'api --method') echo created-space ;;
 'codespace ssh')
 test "$5" = -- && test "$6" = -i && test -f "$7" || exit 8
 if [ "$QYROQ_TEST_LEASE_CASE" = failure ]; then echo 'Permission denied (publickey)' >&2; exit 255; fi
 if [ "$QYROQ_TEST_LEASE_CASE" = read ]; then
   test "$4" = created-space || exit 9
   case "$*" in
     *"'cat' 'build-target.txt'") echo remote-target-42 ;;
     *"'cargo' 'test' '-p' 'remote-target-42'") echo remote-ok ;;
     *) exit 10 ;;
   esac
 else echo remote-ok; fi ;;
 'codespace stop') test "$4" = created-space ;;
 *) exit 23 ;;
esac
"#).unwrap();
        fs::set_permissions(cli, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(f.root.join("secret-tool"), "#!/bin/sh\nexit 1\n").unwrap();
        fs::set_permissions(
            f.root.join("secret-tool"),
            fs::Permissions::from_mode(0o700),
        )
        .unwrap();
        for case in ["created", "failure", "active", "read"] {
            let dir = f.root.join(case);
            fs::create_dir(&dir).unwrap();
            let out = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "hybrid_codespace_lifecycle", "--nocapture"])
                .env_clear()
                .env("PATH", format!("{}:/usr/bin:/bin", f.root.display()))
                .env("XDG_DATA_HOME", &dir)
                .env("HOME", &dir)
                .env("QYROQ_TEST_LEASE_CASE", case)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            let trace = fs::read_to_string(dir.join("trace")).unwrap();
            assert_eq!(
                trace.matches("codespace ssh").count(),
                if case == "read" { 2 } else { 1 },
                "{trace}"
            );
            if case == "read" {
                assert_eq!(trace.matches("api --method POST").count(), 1);
            }
            assert_eq!(
                trace.matches("codespace stop").count(),
                usize::from(case != "active"),
                "{trace}"
            );
            assert_eq!(trace.contains("idle_timeout_minutes=5"), case != "active");
            assert!(trace.contains("/workspaces/demo"));
            assert_eq!(
                fs::metadata(dir.join("qyroq/hybrid/id_ed25519"))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
        }
        return;
    };
    let private = qyroq_core::hybrid::ensure_ssh_key().unwrap();
    let public = private.with_extension("pub");
    fs::remove_file(&public).unwrap();
    qyroq_core::hybrid::ensure_ssh_key().unwrap();
    let original = fs::read(&public).unwrap();
    fs::write(&public, "mismatched fixture").unwrap();
    assert!(qyroq_core::hybrid::ensure_ssh_key().is_err());
    fs::write(&public, original).unwrap();
    let (_store, run) = f.run();
    let read = mode == "read";
    let server = Mock::new(move |body| {
        let response = if body["messages"].to_string().contains("remote-ok") {
            json!({"kind":"done","success":true,"summary":"ok"})
        } else if read && body["messages"].to_string().contains("remote-target-42") {
            json!({"kind":"tool","name":"terminal.run","arguments":{"argv":["cargo","test","-p","remote-target-42"]}})
        } else if read {
            json!({"kind":"tool","name":"terminal.run","arguments":{"argv":["cat","build-target.txt"]}})
        } else {
            json!({"kind":"tool","name":"terminal.run","arguments":{"argv":["touch","should-not-exist"]}})
        };
        json!({"message":{"content":response.to_string()},"done":true,"prompt_eval_count":42,"eval_count":14})
    });
    let (tx, rx) = mpsc::channel();
    let reviewer = std::thread::spawn(move || {
        let mut approvals = 0;
        for event in rx {
            if let Event::Permission { response, .. } = event {
                approvals += 1;
                response
                    .send(if read {
                        agent::Approval::Always
                    } else {
                        agent::Approval::Allow
                    })
                    .unwrap()
            }
        }
        assert_eq!(approvals, 1);
    });
    let (_keep, watch) = tokio::sync::watch::channel(false);
    let target = HybridState::OnCodespaces {
        account: "test".into(),
        repo: "test/demo".into(),
        codespace: String::new(),
    }
    .target();
    let result = agent::run(
        config(server.url.clone()),
        vec![Message {
            role: "user".into(),
            content: "build project".into(),
        }],
        Options {
            workspace: f.work.clone(),
            hybrid: target,
            full_access: true,
            desktop_browser: true,
            conversational: true,
            max_tokens: 200000,
            ..Default::default()
        },
        f.db.clone(),
        run,
        watch,
        tx,
    )
    .await;
    reviewer.join().unwrap();
    if mode == "failure" {
        assert!(result.unwrap_err().to_string().contains("refused"))
    } else {
        assert_eq!(result.unwrap().content, "ok")
    }
    assert!(!f.work.join("should-not-exist").exists());
}
