use qyroq_core::{
    Message,
    agent::{self, AccessMode, Options},
    provider::{Config, Provider},
    store::Store,
};
use std::{fs, sync::mpsc};
#[tokio::test]
#[ignore = "live paid SubQ requests, requires QYROQ_API_KEY"]
async fn live_subq() -> qyroq_core::Result<()> {
    let cfg = Config {
        provider: Provider::OpenAi,
        model: "subq-savant-1.4".into(),
        endpoint: "https://api.subq.ai/v1".into(),
        output_limit: 768,
    };
    let root = std::env::temp_dir().join(format!("subq-{}", std::process::id()));
    fs::create_dir(&root)?;
    let work = root.join("notes");
    fs::create_dir(&work)?;
    let db = root.join("data/state.db");
    let store = Store::open(&db)?;
    fs::write(work.join("a.txt"), "Stok gudang A = 137 unit.")?;
    fs::write(work.join("b.txt"), "Stok gudang B = 286 unit.")?;
    let mut passed = 0;
    for mode in ["greeting", "guide", "english", "forced", "task", "task_en"] {
        let session = store.create_session()?;
        store.set_setting(&format!("workspace:{session}"), work.to_str().unwrap())?;
        let run = store.begin_run(session, mode)?;
        let options = Options {
            workspace: work.clone(),
            desktop_browser: true,
            full_access: true,
            access_mode: AccessMode::ReadOnly,
            allow_reads: true,
            max_steps: 5,
            max_tokens: 50000,
            budget_microusd: 500000,
            input_price_per_million: 5000000,
            output_price_per_million: 10000000,
            lsp: vec![],
            conversational: true,
            ..Default::default()
        };

        let (prompt, expected) = match mode {
            "greeting" => ("Halo, apa kabar?", ""),
            "guide" => ("Bagaimana cara membuka Telegram di Ubuntu?", "telegram"),
            "english" => ("What is Bitcoin?", "bitcoin"),
            "forced" => (
                "/chat Jelaskan perintah untuk membaca file a.txt tanpa menjalankannya.",
                "a.txt",
            ),
            "task" => (
                "Halo, baca file a.txt dan b.txt dan jumlahkan stok kedua gudang.",
                "423",
            ),
            _ => ("Read b.txt and tell me the warehouse stock.", "286"),
        };
        let (tx, rx) = mpsc::channel();
        let monitor = std::thread::spawn(move || {
            let mut statuses = vec![];
            for ev in rx {
                match ev {
                    agent::Event::Permission { response, .. } => {
                        drop(response);
                        statuses.push("APPROVAL".to_string());
                    }
                    agent::Event::Progress(msg) => statuses.push(msg),
                    _ => {}
                }
            }
            statuses
        });
        let (_keep, cancel) = tokio::sync::watch::channel(false);
        let result = agent::run(
            cfg.clone(),
            vec![Message {
                role: "user".into(),
                content: prompt.into(),
            }],
            options,
            db.clone(),
            run,
            cancel,
            tx,
        )
        .await;
        let actions = store.action_overview(run)?;
        let statuses = monitor.join().unwrap();
        println!("{mode} {prompt} {actions} {statuses:?}");
        match result {
            Ok(r) => {
                println!(
                    "{} / {} tokens: {}",
                    r.input_tokens,
                    r.output_tokens,
                    r.content.chars().take(300).collect::<String>()
                );

                if !r.content.trim().is_empty()
                    && r.content.to_lowercase().contains(expected)
                    && !statuses.iter().any(|v| v == "APPROVAL")
                    && (if mode.starts_with("task") {
                        actions.matches("file.read").count() >= if mode == "task" { 2 } else { 1 }
                            && !actions.contains("failed")
                    } else {
                        actions == "[]"
                            && statuses.first().is_some_and(|v| v == "Preparing a reply…")
                    })
                {
                    passed += 1;
                }
            }
            Err(e) => {
                println!("error: {e}");
                if mode == "greeting" {
                    break;
                }
            }
        }
    }
    fs::remove_dir_all(root)?;
    assert_eq!(passed, 6);
    Ok(())
}
