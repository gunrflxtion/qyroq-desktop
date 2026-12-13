use super::*;

pub(super) async fn open_file(workspace: PathBuf) -> Result<Option<(PathBuf, String)>, String> {
    let Some(file) = rfd::AsyncFileDialog::new()
        .set_title("Open File")
        .set_directory(workspace)
        .pick_file()
        .await
    else {
        return Ok(None);
    };
    let path = file.path().to_owned();
    tokio::task::spawn_blocking(move || {
        let text = qyroq_core::tools::read_text_file(&path).map_err(|e| e.to_string())?;
        Ok(Some((path, text)))
    })
    .await
    .map_err(|e| e.to_string())?
}

pub(super) async fn command(workspace: PathBuf, input: String) -> Result<String, String> {
    let mut command = tokio::process::Command::new("/bin/sh");
    command.args(["-c", &input]).current_dir(workspace);
    qyroq_core::sandbox::output(command, 30)
        .await
        .map_err(|e| e.to_string())
}
