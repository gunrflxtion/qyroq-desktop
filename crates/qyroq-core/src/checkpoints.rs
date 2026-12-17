#[cfg(unix)]
use crate::tools::safe_open;
use crate::{Result, persistence::digest, store::Store, tools::Call};
use rusqlite::{OptionalExtension, params};
use serde_json::json;
use std::{
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
};

#[derive(Debug, Clone)]
pub struct Checkpoint {
    pub action_id: i64,
    pub path: String,
    pub created_file: bool,
    pub interrupted: bool,
}

pub(crate) fn workspace_write(workspace: &Path, call: &Call) -> Result<Option<Call>> {
    let path = call.arguments["path"].as_str().ok_or("Missing file path")?;
    let target = workspace.join(path);
    let target = match target.canonicalize() {
        Ok(target) => target,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && call.name == "file.write" => {
            let parent = target.parent().ok_or("Missing parent directory")?;
            if target.symlink_metadata().is_ok() {
                return Err("Cannot checkpoint a dangling symlink.".into());
            }
            std::fs::create_dir_all(parent)?;
            parent
                .canonicalize()?
                .join(target.file_name().ok_or("Missing file name")?)
        }
        Err(error) => return Err(error.into()),
    };
    let Ok(relative) = target.strip_prefix(workspace) else {
        return Ok(None);
    };
    let mut call = call.clone();
    call.arguments["path"] = json!(relative.to_str().ok_or("Workspace path is not UTF-8")?);
    Ok(Some(call))
}

pub fn list(store: &Store, workspace: &Path, session: i64) -> Result<Vec<Checkpoint>> {
    let scope = workspace.canonicalize()?;
    let mut statement = store.0.prepare(
        "SELECT a.id,b.path,b.content IS NULL,a.state FROM backups b
         JOIN actions a ON a.id=b.action_id
         JOIN runs r ON r.id=a.run_id
         JOIN run_workspaces w ON w.run_id=r.id
         WHERE r.session_id=?1 AND w.scope=?2
           AND a.tool IN ('file.write','file.patch','report.pdf')
           AND a.state IN ('completed','uncertain') AND b.written_hash!=''
         ORDER BY a.id DESC LIMIT 100",
    )?;
    let rows = statement.query_map(
        params![session, scope.to_str().ok_or("Invalid workspace path")?],
        |row| {
            Ok(Checkpoint {
                action_id: row.get(0)?,
                path: row.get(1)?,
                created_file: row.get(2)?,
                interrupted: row.get::<_, String>(3)? == "uncertain",
            })
        },
    )?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

pub fn restore(store: &Store, workspace: &Path, session: i64, checkpoint: i64) -> Result<String> {
    let workspace = workspace.canonicalize()?;
    let scope = workspace.to_str().ok_or("Invalid workspace path")?;
    let run: i64 = store
        .0
        .query_row(
            "SELECT a.run_id FROM actions a JOIN runs r ON r.id=a.run_id
         JOIN backups b ON b.action_id=a.id JOIN run_workspaces w ON w.run_id=r.id
         WHERE a.id=?1 AND r.session_id=?2 AND w.scope=?3
           AND a.tool IN ('file.write','file.patch','report.pdf')
           AND a.state IN ('completed','uncertain') AND b.written_hash!=''
           AND NOT EXISTS (
               SELECT 1 FROM runs active JOIN run_workspaces aw ON aw.run_id=active.id
               WHERE aw.scope=?3 AND active.state='running'
           )",
            params![checkpoint, session, scope],
            |row| row.get(0),
        )
        .optional()?
        .ok_or("Checkpoint unavailable or workspace is busy.")?;

    let action = store.action_begin(run, "checkpoint.restore", &json!({"action_id":checkpoint}))?;
    store.action_state(action, "started", "")?;
    match restore_file(store, &workspace, checkpoint, action) {
        Ok(message) => {
            let tx = store.0.unchecked_transaction()?;
            tx.execute(
                "UPDATE actions SET state='restored' WHERE id=?",
                [checkpoint],
            )?;
            tx.execute(
                "UPDATE actions SET state='completed',output=?1 WHERE id=?2",
                params![message, action],
            )?;
            tx.commit()?;
            Ok(message)
        }
        Err(error) => {
            store.action_state(action, "failed", &error.to_string())?;
            Err(error)
        }
    }
}

pub(crate) fn restore_file(
    store: &Store,
    workspace: &Path,
    id: i64,
    action: i64,
) -> Result<String> {
    let (path, original, hash) =
        store.backup(id, workspace.to_str().ok_or("Invalid workspace path")?)?;
    #[cfg(windows)]
    let mut file = crate::win::open(
        workspace,
        Path::new(&path),
        original.is_some(),
        false,
        false,
        original.is_none(),
    )?;
    #[cfg(unix)]
    let mut file = safe_open(workspace, &path, original.is_some(), false)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err("Checkpoint target must be a regular file.".into());
    }
    let mut current = Vec::new();
    Read::by_ref(&mut file)
        .take(1024 * 1024 + 1)
        .read_to_end(&mut current)?;
    if current.len() > 1024 * 1024 || hash.is_empty() || digest(&current) != hash {
        return Err("File changed after the checkpoint. Restore was blocked.".into());
    }
    store.save_backup(action, &path, Some(&current))?;
    if let Some(original) = original {
        store.backup_hash(action, &original)?;
        file.seek(SeekFrom::Start(0))?;
        file.write_all(&original)?;
        file.set_len(original.len() as u64)?;
        file.sync_all()?;
        Ok(format!("Restored {path}"))
    } else {
        #[cfg(windows)]
        {
            crate::win::remove_checked(&file)?;
            Ok(format!("Removed file created by the agent: {path}"))
        }
        #[cfg(unix)]
        {
            use std::{
                ffi::CString,
                os::{fd::AsRawFd, unix::fs::MetadataExt},
            };
            let relative = Path::new(&path);
            let parent = relative
                .parent()
                .filter(|path| !path.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            let directory = safe_open(
                workspace,
                parent.to_str().ok_or("Invalid parent path")?,
                false,
                false,
            )?;
            let name = relative.file_name().ok_or("Missing file name")?;
            let sibling = std::fs::symlink_metadata(
                std::path::PathBuf::from(format!("/proc/self/fd/{}", directory.as_raw_fd()))
                    .join(name),
            )?;
            if (sibling.dev(), sibling.ino()) != (metadata.dev(), metadata.ino()) {
                return Err("File changed while restoring. Restore was blocked.".into());
            }
            let filename = CString::new(name.as_encoded_bytes())?;
            if unsafe { libc::unlinkat(directory.as_raw_fd(), filename.as_ptr(), 0) } < 0 {
                return Err(std::io::Error::last_os_error().into());
            }
            directory.sync_all()?;
            Ok(format!("Removed file created by the agent: {path}"))
        }
    }
}
