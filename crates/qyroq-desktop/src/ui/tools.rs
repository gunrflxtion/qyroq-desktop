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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GitView {
    Status,
    #[default]
    Changes,
    Staged,
    History,
}

impl GitView {
    pub(super) const ALL: [(Self, &'static str); 4] = [
        (Self::Status, "Status"),
        (Self::Changes, "Changes"),
        (Self::Staged, "Staged"),
        (Self::History, "History"),
    ];
}

pub(super) async fn review(workspace: PathBuf, view: GitView) -> Result<String, String> {
    async fn git(
        workspace: &std::path::Path,
        args: &[&str],
    ) -> Result<std::process::Output, String> {
        let mut command = tokio::process::Command::new("git");
        command
            .current_dir(workspace)
            .env("LC_ALL", "C")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .args(["--no-pager", "-c", "core.fsmonitor=false"])
            .args(args);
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
    let (args, empty): (&[&str], _) = match view {
        GitView::Status => (
            &["status", "--short", "--branch", "--untracked-files=normal"],
            "Working tree clean.",
        ),
        GitView::Changes => (
            &["diff", "--no-color", "--no-ext-diff", "--no-textconv"],
            "No unstaged changes.",
        ),
        GitView::Staged => (
            &[
                "diff",
                "--cached",
                "--no-color",
                "--no-ext-diff",
                "--no-textconv",
            ],
            "No staged changes.",
        ),
        GitView::History => (
            &["log", "-20", "--format=%h  %as  %s", "--date=short"],
            "No commits yet.",
        ),
    };
    if view == GitView::History
        && !git(&workspace, &["rev-parse", "--verify", "HEAD"])
            .await?
            .status
            .success()
    {
        return Ok(empty.into());
    }
    let output = git(&workspace, args).await?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    if output.stdout.is_empty() {
        return Ok(empty.into());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn review_handles_a_plain_folder_and_a_git_worktree() {
        let workspace = std::env::temp_dir().join(format!("qyroq-review-{}", std::process::id()));
        std::fs::create_dir(&workspace).unwrap();
        assert_eq!(
            review(workspace.clone(), GitView::Changes).await.unwrap(),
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
            review(workspace.clone(), GitView::Changes).await.unwrap(),
            "No unstaged changes."
        );
        std::fs::write(workspace.join("note"), "before\n").unwrap();
        assert!(git(&["add", "note"]));
        std::fs::write(workspace.join("note"), "after\n").unwrap();
        let diff = review(workspace.clone(), GitView::Changes).await.unwrap();
        assert!(diff.starts_with("diff --git a/note b/note"));
        assert!(diff.contains("-before\n+after"));
        let staged = review(workspace.clone(), GitView::Staged).await.unwrap();
        assert!(staged.contains("+before"));
        assert!(!staged.contains("+after"));
        assert!(
            review(workspace.clone(), GitView::Status)
                .await
                .unwrap()
                .contains("AM note")
        );
        assert_eq!(
            review(workspace.clone(), GitView::History).await.unwrap(),
            "No commits yet."
        );
        std::fs::remove_dir_all(workspace).unwrap();
    }

    #[test]
    fn switching_panels_ignores_late_results() {
        let root = std::env::temp_dir().join(format!("qyroq-panel-state-{}", std::process::id()));
        let database = root.join("qyroq.db");
        let store = Store::open(&database).unwrap();
        let mut app = App::new(store, database, Instant::now()).unwrap();
        let _ = app.update(Message::Diff);
        let review = app.panel_request;
        let _ = app.update(Message::Terminal);
        let _ = app.update(Message::DiffResult(review, Ok("outdated".into())));
        assert!(matches!(app.workspace_panel, WorkspacePanel::Terminal));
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
        assert!(app.terminal.is_some());
        let _ = app.update(Message::OpenFile);
        let request = app.panel_request;
        let _ = app.update(Message::Dismiss);
        let _ = app.update(Message::OpenedFile(
            request,
            Ok(Some(("old".into(), "ignored".into()))),
        ));
        assert!(matches!(app.workspace_panel, WorkspacePanel::Chat));
        let _ = app.update(Message::OpenFile);
        let _ = app.update(Message::OpenedFile(
            app.panel_request,
            Ok(Some(("example.txt".into(), "sample".into()))),
        ));
        let _ = app.update(Message::AgentSettings);
        let _ = app.update(Message::SwitchTab(ToolTab::Browser));
        assert_eq!(
            app.tabs,
            [
                ToolTab::Review,
                ToolTab::Terminal,
                ToolTab::File,
                ToolTab::Settings,
                ToolTab::Browser
            ]
        );
        let _ = app.update(Message::SwitchTab(ToolTab::File));
        assert!(matches!(&app.workspace_panel,WorkspacePanel::File{text,..} if text=="sample"));
        let _ = app.update(Message::CloseTab(ToolTab::Browser));
        assert_eq!(app.current_tab(), ToolTab::File);
        let _ = app.update(Message::SwitchTab(ToolTab::Review));
        assert!(matches!(&app.workspace_panel,WorkspacePanel::Review{text,..} if text=="current"));
        let _ = app.update(Message::CloseTab(ToolTab::Review));
        assert_eq!(app.current_tab(), ToolTab::Chat);
        assert_eq!(
            app.tabs,
            [ToolTab::Terminal, ToolTab::File, ToolTab::Settings]
        );
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }
}
