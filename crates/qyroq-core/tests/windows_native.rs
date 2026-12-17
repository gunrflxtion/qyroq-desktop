#![cfg(windows)]
use qyroq_core::{
    Result,
    store::Store,
    tools::{read_file, safe_new, safe_open},
};
use std::{fs, io::Write};
#[test]
fn file_scope() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("Qyroq scope {}", std::process::id()));
    fs::create_dir_all(dir.join("sub"))?;
    let mut f = safe_new(&dir, "sub/report.txt")?;
    f.write_all(b"hello")?;
    drop(f);
    assert_eq!(read_file(&dir, "sub/report.txt")?, b"hello");
    assert!(safe_new(&dir, "sub/report.txt").is_err());
    for path in [
        "../other",
        r"C:\Windows\win.ini",
        "sub/report.txt:stream",
        r"sub\..\report.txt",
    ] {
        assert!(safe_open(&dir, path, false, false).is_err());
    }
    fs::hard_link(dir.join("sub/report.txt"), dir.join("link"))?;
    assert!(safe_open(&dir, "link", false, false).is_err());
    fs::remove_dir_all(dir)?;
    Ok(())
}
#[test]
fn restart() -> Result<()> {
    let db = std::env::temp_dir().join(format!("qyroq-{}.db", std::process::id()));
    let id = {
        let s = Store::open(&db)?;
        let id = s.create_session()?;
        s.rename_session(id, "Test Windows")?;
        id
    };
    let s = Store::open(&db)?;
    assert!(
        s.sessions()?
            .iter()
            .any(|row| row.id == id && row.title == "Test Windows")
    );
    drop(s);
    fs::remove_file(db)?;
    Ok(())
}
#[tokio::test(flavor = "current_thread")]
async fn rejects_unknown_app() {
    let mut desktop = qyroq_core::desktop::Desktop::default();
    let call = qyroq_core::tools::Call {
        name: "desktop.open".into(),
        arguments: serde_json::json!({"app":"cmd.exe /c echo"}),
    };
    assert!(desktop.preview(&call).await.is_err());
    assert!(desktop.execute(&call).await.is_err());
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "requires Windows Calculator installed"]
async fn calculator_validates_expression_before_launch() -> Result<()> {
    let mut desktop = qyroq_core::desktop::Desktop::default();
    let mut call = qyroq_core::tools::Call {
        name: "desktop.calculate".into(),
        arguments: serde_json::json!({"app":"Calculator","expression":"1 + 1","result":99}),
    };
    assert_eq!(desktop.preview(&call).await?["result"], 2);
    call.arguments["expression"] = serde_json::json!("1+1;exit");
    assert!(desktop.preview(&call).await.is_err());
    Ok(())
}
#[test]
fn bounded_document() -> Result<()> {
    let p = std::env::temp_dir().join(format!("test-{}.txt", std::process::id()));
    fs::write(&p, "native document")?;
    let doc = qyroq_core::attachments::Document::new(fs::File::open(&p)?, false)?;
    let args = serde_json::json!({});
    assert!(doc.page(&args)?.contains("native document"));
    assert_eq!(doc.page(&args)?, doc.page(&args)?);
    drop(doc);
    fs::remove_file(p)?;
    Ok(())
}

#[test]
fn validates_math_without_shell() {
    use qyroq_core::desktop::addition;
    assert_eq!(addition("1 + 1"), Some(("1+1".to_owned(), 2)));
    for invalid in ["1+1;exit", "1+2+3", "2+-2", "one+two"] {
        assert!(addition(invalid).is_none())
    }
}
#[tokio::test(flavor = "current_thread")]
async fn notepad_discovery() -> Result<()> {
    let mut desktop = qyroq_core::desktop::Desktop::default();
    let call = qyroq_core::tools::Call {
        name: "desktop.open".into(),
        arguments: serde_json::json!({"app":"Notepad"}),
    };
    let target = desktop.preview(&call).await?;
    assert_eq!(target["app"], "Notepad");
    assert!(std::path::Path::new(target["path"].as_str().unwrap()).is_file());
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn managed_command_output() -> Result<()> {
    use qyroq_core::sandbox;
    let mut cmd = tokio::process::Command::new("cmd.exe");
    cmd.args(["/D", "/C", "echo native-test"]);
    let out = sandbox::capture(cmd, 10).await?;
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "native-test");
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "opens Notepad in an isolated test desktop"]
async fn launch_notepad() -> Result<()> {
    let mut desktop = qyroq_core::desktop::Desktop::default();
    let call = qyroq_core::tools::Call {
        name: "desktop.open".into(),
        arguments: serde_json::json!({"app":"Notepad"}),
    };
    assert!(
        desktop
            .execute(&call)
            .await?
            .starts_with("Launched Notepad")
    );
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn tab_pipe_and_revocation() -> Result<()> {
    use qyroq_core::shared_tab;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let worker = tokio::spawn(async {
        let mut pipe = tokio::net::windows::named_pipe::ClientOptions::new()
            .open(r"\\.\pipe\io.qyroq.Tab.v1")?;
        let hello = br#"{"origin":"https://example.org","tab":1}"#;
        pipe.write_u32_le(hello.len() as u32).await?;
        pipe.write_all(hello).await?;
        for i in 0..2 {
            let size = pipe.read_u32_le().await? as usize;
            assert!(size < 1024);
            let mut bytes = vec![0; size];
            pipe.read_exact(&mut bytes).await?;
            let frame: serde_json::Value = serde_json::from_slice(&bytes)?;
            if i == 0 {
                assert_eq!(frame["paired"], true);
                continue;
            }
            assert_eq!(frame["op"], "text");
            let reply =
                serde_json::to_vec(&serde_json::json!({"id":frame["id"],"text":"fixture"}))?;
            pipe.write_u32_le(reply.len() as u32).await?;
            pipe.write_all(&reply).await?;
        }
        Ok::<_, qyroq_core::Error>(())
    });
    let (key, _) =
        tokio::time::timeout(std::time::Duration::from_secs(5), shared_tab::pair()).await??;
    assert!(shared_tab::request(key, "browser.navigate").await.is_err());
    assert_eq!(shared_tab::request(key, "browser.text").await?, "fixture");
    worker.await??;
    shared_tab::revoke(key);
    assert!(shared_tab::target(key).is_err());
    Ok(())
}
