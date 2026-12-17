use crate::Result;
use std::process::Stdio;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub(crate) async fn render(text: &str) -> Result<Vec<u8>> {
    if text.trim().is_empty() || text.len() > 32768 || text.contains('\0') {
        return Err("Report requires 1–32768 bytes of plain text".into());
    }
    let mut child = tokio::process::Command::new("/usr/bin/python3")
        .args(["-I", "-c", include_str!("report.py")])
        .env_clear()
        .current_dir("/")
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut stdin = child.stdin.take().ok_or("Missing report input")?;
    let mut stdout = child
        .stdout
        .take()
        .ok_or("Missing report output")?
        .take(262145);
    let mut bytes = vec![];
    let send = async move { stdin.write_all(text.as_bytes()).await };
    let receive = async {
        if stdout.read_to_end(&mut bytes).await? > 262144 {
            return Err(std::io::Error::other("PDF exceeds workspace limit"));
        }
        Ok(())
    };
    let (_, _, status) = tokio::try_join!(send, receive, child.wait())?;
    if !status.success() || !bytes.starts_with(b"%PDF-") || !bytes.ends_with(b"%%EOF\n") {
        return Err(
            "PDF creation failed. Check python3-reportlab, DejaVu Sans and long unbroken words."
                .into(),
        );
    }
    Ok(bytes)
}
