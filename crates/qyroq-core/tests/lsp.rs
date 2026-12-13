#[tokio::test(flavor = "current_thread")]
async fn real_rust_analyzer_hover_and_sandboxed_cargo_test() {
    use qyroq_core::{integrations, sandbox, tools::Call};
    let root = std::env::temp_dir().join(format!("qyroq-lsp-test-{}", std::process::id()));
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(
        root.join("Cargo.toml"),
        "[package]\nname=\"qyroq-lsp-fixture\"\nversion=\"0.0.0\"\nedition=\"2024\"\n",
    )
    .unwrap();
    std::fs::write(
        root.join("src/lib.rs"),
        "pub fn add(x: i32) -> i32 { x + 1 }\n#[test] fn works() { assert_eq!(add(1), 2); }\n",
    )
    .unwrap();
    let result = async {
        let output = sandbox::output(
            sandbox::command(
                &root,
                &["cargo".into(), "test".into(), "--offline".into()],
                true,
                false,
            )?,
            20,
        )
        .await?;
        assert!(output.starts_with("exit=0\n"), "{output}");
        let hover = integrations::lsp(
            &root,
            &["rust-analyzer".into()],
            &Call {
                name: "lsp.hover".into(),
                arguments: serde_json::json!({"path":"src/lib.rs","line":0,"character":8}),
            },
        )
        .await?;
        assert!(hover.contains("add"), "{hover}");
        Ok::<_, qyroq_core::Error>(())
    }
    .await;
    let _ = std::fs::remove_dir_all(root);
    result.unwrap();
}
