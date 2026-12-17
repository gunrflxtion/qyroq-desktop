//! One working file per run: the agent's own workspace for the task.
//!
//! BUG-16: the agent could not read its own task. The goal lived only in
//! the prompt, the plan only in memory, and once context was trimmed the
//! agent had nothing to re-read. The runtime maintains one file per run
//! (`.qyroq/tasks/{run}.md` in the workspace) with the goal and the
//! progress notes; the agent reads it back through `run.journal` or
//! `file.read` after a resume or a context trim.
use crate::Result;
use std::path::{Path, PathBuf};

pub fn path(workspace: &Path, run: i64) -> PathBuf {
    workspace
        .join(".qyroq")
        .join("tasks")
        .join(format!("{run}.md"))
}

pub fn init(workspace: &Path, run: i64, goal: &str) -> Result<()> {
    let file = path(workspace, run);
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&file, format!("# Task {run}\n\nGoal: {goal}\n\n---\n"))?;
    Ok(())
}

pub fn note(workspace: &Path, run: i64, line: &str) -> Result<()> {
    let file = path(workspace, run);
    if !file.exists() {
        init(workspace, run, "")?;
    }
    let mut content = std::fs::read_to_string(&file)?;
    content.push_str("- ");
    content.push_str(line);
    content.push('\n');
    std::fs::write(file, content)?;
    Ok(())
}

pub fn read(workspace: &Path, run: i64) -> Result<String> {
    match std::fs::read_to_string(path(workspace, run)) {
        Ok(content) => Ok(content),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(e.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_file_round_trip() {
        let dir = std::env::temp_dir().join(format!(
            "qyroq-taskfile-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        assert_eq!(read(&dir, 7).unwrap(), "");
        init(&dir, 7, "Read first and verify it").unwrap();
        let content = read(&dir, 7).unwrap();
        assert!(content.contains("Goal: Read first and verify it"));
        note(&dir, 7, "Rencana: Next milestone test").unwrap();
        let content = read(&dir, 7).unwrap();
        assert!(content.contains("- Rencana: Next milestone test"));
        assert_eq!(read(&dir, 8).unwrap(), "");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
