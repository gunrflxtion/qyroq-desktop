use qyroq_core::{
    Message,
    agent::{self, AccessMode, Options},
    provider::{
        Config, Provider,
        vision::{self, Attachment},
    },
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
    for mode in ["text", "team", "vision"] {
        let session = store.create_session()?;
        store.set_setting(&format!("workspace:{session}"), work.to_str().unwrap())?;
        let run = store.begin_run(session, mode)?;
        let mut options = Options {
            workspace: work.clone(),
            team: mode == "team",
            access_mode: AccessMode::ReadOnly,
            allow_reads: true,
            max_steps: 5,
            max_tokens: 50000,
            budget_microusd: 500000,
            input_price_per_million: 5000000,
            output_price_per_million: 10000000,
            lsp: vec![],
            conversational: mode != "team",
            ..Default::default()
        };
        let (prompt, expected) = match mode {
            "text" => ("Hitung 17 kali 23. Jawab hanya dengan angka.", "391"),
            "team" => (
                "Baca file a.txt dan b.txt masing-masing dengan file.read. Hitung stok total kedua gudang. Cantumkan angka total pada ringkasan akhir.",
                "423",
            ),
            _ => {
                let Attachment::Image(image) = vision::read_attachment(
                    std::path::Path::new("../../docs/tests/v4/inbox.png"),
                    vision::MAX_IMAGE_BYTES,
                )?
                else {
                    unreachable!()
                };
                options.images.push(image);
                (
                    "Lihat gambar. Siapa pengirim pesan di kotak masuk dan jam berapa rapat? Jawab hanya nama dan jam.",
                    "Rina",
                )
            }
        };
        let (tx, _rx) = mpsc::channel();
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
        println!("{mode} {actions}");
        match result {
            Ok(r) => {
                println!(
                    "{} / {} tokens: {}",
                    r.input_tokens,
                    r.output_tokens,
                    r.content.chars().take(300).collect::<String>()
                );
                if r.content.contains(expected)
                    && (mode != "vision" || r.content.contains("10"))
                    && (mode != "team" || actions.matches("file.read").count() >= 2)
                {
                    passed += 1;
                }
            }
            Err(e) => {
                println!("error: {e}");
                if mode == "text" {
                    break;
                }
            }
        }
    }
    fs::remove_dir_all(root)?;
    assert_eq!(passed, 3);
    Ok(())
}
