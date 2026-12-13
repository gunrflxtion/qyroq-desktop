use qyroq_core::{
    automation::{self, Step, Workflow},
    store::Store,
    tools::Call,
};
use serde_json::json;
use std::{path::PathBuf, process::Command};

struct Cleanup {
    root: PathBuf,
    name: Option<String>,
}
impl Drop for Cleanup {
    fn drop(&mut self) {
        if let Some(name) = &self.name {
            let _ = Command::new("systemctl")
                .args(["--user", "disable", "--now", &format!("{name}.timer")])
                .output();
            let _ = Command::new("systemctl")
                .args(["--user", "stop", &format!("{name}.service")])
                .output();
            let base = std::env::var_os("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap()).join(".config"))
                .join("systemd/user");
            for suffix in ["service", "timer"] {
                let _ = std::fs::remove_file(base.join(format!("{name}.{suffix}")));
            }
            let _ = Command::new("systemctl")
                .args(["--user", "daemon-reload"])
                .output();
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "requires a live systemd user manager and the release desktop executable"]
async fn real_systemd_timer_runs_headless_workflow_and_can_be_disabled() {
    let root = std::env::temp_dir().join(format!("qyroq-systemd-test-{}", std::process::id()));
    let mut cleanup = Cleanup {
        root: root.clone(),
        name: None,
    };
    std::fs::create_dir_all(root.join("work")).unwrap();
    let database = root.join("data/qyroq/qyroq.db");
    let store = Store::open(&database).unwrap();
    let workflow = Workflow {
        name: "systemd integration".into(),
        workspace: root.join("work"),
        steps: vec![Step {
            id: "save".into(),
            after: vec![],
            tool: Call {
                name: "memory.save".into(),
                arguments: json!({"content":"scheduled integration passed"}),
            },
        }],
        mcp: vec![],
        lsp: vec![],
    };
    let id = store.save_workflow(&workflow, true).unwrap();
    let executable = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/release/qyroq")
        .canonicalize()
        .unwrap();
    let name = automation::unit_name(&database, id).unwrap();
    cleanup.name = Some(name.clone());
    automation::schedule(&database, id, "2099-01-01 00:00:00", true, &executable)
        .await
        .unwrap();
    assert!(
        Command::new("systemctl")
            .args(["--user", "is-enabled", &format!("{name}.timer")])
            .output()
            .unwrap()
            .status
            .success()
    );
    let status = Command::new("systemctl")
        .args(["--user", "start", &format!("{name}.service")])
        .status()
        .unwrap();
    assert!(status.success());
    assert_eq!(
        store
            .recall(workflow.workspace.to_str().unwrap(), "scheduled")
            .unwrap()
            .len(),
        1
    );
    automation::schedule(&database, id, "2099-01-01 00:00:00", false, &executable)
        .await
        .unwrap();
    assert!(
        !Command::new("systemctl")
            .args(["--user", "is-enabled", &format!("{name}.timer")])
            .output()
            .unwrap()
            .status
            .success()
    );
}
