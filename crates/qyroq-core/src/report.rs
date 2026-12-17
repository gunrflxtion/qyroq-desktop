use crate::Result;
use std::process::Stdio;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub(crate) async fn render(text: &str) -> Result<Vec<u8>> {
    if text.trim().is_empty() || text.len() > 32768 || text.contains('\0') {
        return Err("Report requires 1–32768 bytes of plain text".into());
    }
    #[cfg(unix)]
    let mut cmd = tokio::process::Command::new("/usr/bin/python3");
    #[cfg(unix)]
    cmd.env_clear().current_dir("/");
    #[cfg(windows)]
    let mut cmd = tokio::process::Command::new("python.exe");
    #[cfg(windows)]
    cmd.creation_flags(0x08000000)
        .env_remove("QYROQ_API_KEY")
        .current_dir(std::env::temp_dir());
    let mut child = cmd
        .args(["-I", "-c", include_str!("report.py")])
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
        return Err("PDF creation failed. Check Python, ReportLab and system fonts.".into());
    }
    Ok(bytes)
}
