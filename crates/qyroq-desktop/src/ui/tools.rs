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

pub(super) async fn review(workspace: PathBuf) -> Result<String, String> {
    async fn git(
        workspace: &std::path::Path,
        args: &[&str],
    ) -> Result<std::process::Output, String> {
        let mut command = tokio::process::Command::new("git");
        command.current_dir(workspace).env("LC_ALL", "C").args(args);
        qyroq_core::sandbox::capture(command, 10)
            .await
            .map_err(|e| e.to_string())
    }

    let check = git(&workspace, &["rev-parse", "--is-inside-work-tree"]).await?;
    if !check.status.success() {
        let error = String::from_utf8_lossy(&check.stderr);
        if error.contains("not a git repository") {
            return Ok("This folder is not a Git repository.".into());
        }
        return Err(error.trim().to_owned());
    }
    if check.stdout != b"true\n" {
        return Ok("This folder has no Git working tree.".into());
    }
    let output = git(
        &workspace,
        &["diff", "--no-color", "--no-ext-diff", "--no-textconv"],
    )
    .await?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    if output.stdout.is_empty() {
        return Ok("No unstaged changes.".into());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

pub(super) async fn command(workspace: PathBuf, input: String) -> Result<String, String> {
    let mut command = tokio::process::Command::new("/bin/sh");
    command.args(["-c", &input]).current_dir(workspace);
    qyroq_core::sandbox::output(command, 30)
        .await
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn review_handles_a_plain_folder_and_a_git_worktree() {
        let workspace = std::env::temp_dir().join(format!("qyroq-review-{}", std::process::id()));
        std::fs::create_dir(&workspace).unwrap();
        assert_eq!(
            review(workspace.clone()).await.unwrap(),
            "This folder is not a Git repository."
        );
        let git = |args: &[&str]| {
            std::process::Command::new("git")
                .current_dir(&workspace)
                .args(args)
                .output()
                .unwrap()
                .status
                .success()
        };
        assert!(git(&["init", "--quiet"]));
        assert_eq!(
            review(workspace.clone()).await.unwrap(),
            "No unstaged changes."
        );
        std::fs::write(workspace.join("note"), "before\n").unwrap();
        assert!(git(&["add", "note"]));
        std::fs::write(workspace.join("note"), "after\n").unwrap();
        let diff = review(workspace.clone()).await.unwrap();
        assert!(diff.starts_with("diff --git a/note b/note"));
        assert!(diff.contains("-before\n+after"));
        std::fs::remove_dir_all(workspace).unwrap();
    }

    #[test]
    fn switching_panels_ignores_late_results_and_keeps_the_terminal_prompt() {
        let root = std::env::temp_dir().join(format!("qyroq-panel-state-{}", std::process::id()));
        let database = root.join("qyroq.db");
        let store = Store::open(&database).unwrap();
        let mut app = App::new(store, database, Instant::now()).unwrap();
        let _ = app.update(Message::Diff);
        let review = app.panel_request;
        let _ = app.update(Message::Terminal);
        let _ = app.update(Message::DiffResult(review, Ok("outdated".into())));
        assert!(matches!(app.workspace_panel, WorkspacePanel::Terminal));
        let _ = app.update(Message::TerminalEdit(text_editor::Action::Edit(
            text_editor::Edit::Insert('x'),
        )));
        let _ = app.update(Message::OpenFile);
        let file = app.panel_request;
        let _ = app.update(Message::Diff);
        let current = app.panel_request;
        let _ = app.update(Message::OpenedFile(
            file,
            Ok(Some(("old".into(), "outdated".into()))),
        ));
        assert!(
            matches!(app.workspace_panel, WorkspacePanel::Review { request, .. } if request == current)
        );
        let _ = app.update(Message::OpenFile);
        let _ = app.update(Message::OpenedFile(app.panel_request, Ok(None)));
        let _ = app.update(Message::DiffResult(current, Ok("current".into())));
        assert!(
            matches!(&app.workspace_panel, WorkspacePanel::Review { text, .. } if text == "current")
        );
        let _ = app.update(Message::Terminal);
        assert_eq!(app.terminal_editor.text(), "$ x");
        let _ = app.update(Message::OpenFile);
        let request = app.panel_request;
        let _ = app.update(Message::Dismiss);
        let _ = app.update(Message::OpenedFile(
            request,
            Ok(Some(("old".into(), "ignored".into()))),
        ));
        assert!(matches!(app.workspace_panel, WorkspacePanel::Chat));
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }
}
