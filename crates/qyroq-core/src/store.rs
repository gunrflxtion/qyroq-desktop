use crate::{Message, Result};
use rusqlite::{Connection, params};
use std::path::{Path, PathBuf};

pub struct Store(pub(crate) Connection);

#[derive(Debug, Clone)]
pub struct Session {
    pub id: i64,
    pub title: String,
    pub profile_id: Option<u64>,
}

pub fn data_path() -> Result<PathBuf> {
    let base = if let Some(value) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        let path = PathBuf::from(value);
        if !path.is_absolute() {
            return Err("XDG_DATA_HOME must be an absolute path".into());
        }
        path
    } else {
        PathBuf::from(std::env::var_os("HOME").ok_or("HOME is unavailable")?).join(".local/share")
    };
    Ok(base.join("qyroq/qyroq.db"))
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700))?;
            }
        }
        let connection = Connection::open(path)?;
        let version: u32 = connection.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if matches!(version, 1..=4) {
            let directory = path
                .parent()
                .ok_or("The data directory is unavailable")?
                .join("backups");
            std::fs::create_dir_all(&directory)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700))?;
            }
            let backup = directory.join(format!(
                "qyroq-v{version}-{}.db",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)?
                    .as_nanos()
            ));
            connection.execute("VACUUM INTO ?", [backup.to_string_lossy().as_ref()])?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(backup, std::fs::Permissions::from_mode(0o600))?;
            }
        }
        let store = Self::initialize(connection)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
        }
        Ok(store)
    }

    fn initialize(connection: Connection) -> Result<Self> {
        connection.busy_timeout(std::time::Duration::from_secs(2))?;
        let version: u32 = connection.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version > 5 {
            return Err("The database was created by a newer version of Qyroq".into());
        }
        connection.execute_batch(
            "PRAGMA foreign_keys=ON;
             PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS sessions (
               id INTEGER PRIMARY KEY, title TEXT NOT NULL, created_at INTEGER NOT NULL DEFAULT (unixepoch())
             );
             CREATE TABLE IF NOT EXISTS messages (
               id INTEGER PRIMARY KEY, session_id INTEGER NOT NULL REFERENCES sessions(id),
               role TEXT NOT NULL, content TEXT NOT NULL
             );
             CREATE INDEX IF NOT EXISTS messages_session ON messages(session_id, id);
             CREATE TABLE IF NOT EXISTS runs (
               id INTEGER PRIMARY KEY, session_id INTEGER NOT NULL REFERENCES sessions(id),
               state TEXT NOT NULL, detail TEXT NOT NULL DEFAULT '',
               input_tokens INTEGER NOT NULL DEFAULT 0, output_tokens INTEGER NOT NULL DEFAULT 0,
               created_at INTEGER NOT NULL DEFAULT (unixepoch())
             );
             CREATE TABLE IF NOT EXISTS refusal_audits(run_id INTEGER NOT NULL REFERENCES runs(id) ON DELETE CASCADE, expires_at INTEGER NOT NULL, observed_at INTEGER NOT NULL DEFAULT (unixepoch()), PRIMARY KEY(run_id,expires_at));
             CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS run_owners(run_id INTEGER PRIMARY KEY REFERENCES runs(id), pid INTEGER NOT NULL, identity TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS run_workspaces(run_id INTEGER PRIMARY KEY REFERENCES runs(id),scope TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS actions(id INTEGER PRIMARY KEY, run_id INTEGER NOT NULL REFERENCES runs(id), tool TEXT NOT NULL, arguments TEXT NOT NULL, state TEXT NOT NULL, output TEXT NOT NULL DEFAULT '', created_at INTEGER DEFAULT (unixepoch()));
             CREATE TABLE IF NOT EXISTS backups(action_id INTEGER PRIMARY KEY REFERENCES actions(id), path TEXT NOT NULL, content BLOB, written_hash TEXT NOT NULL DEFAULT '');
             CREATE TABLE IF NOT EXISTS usage(run_id INTEGER NOT NULL REFERENCES runs(id), input_tokens INTEGER, output_tokens INTEGER, reserved_microusd INTEGER NOT NULL, actual_microusd INTEGER, role TEXT NOT NULL);
             CREATE VIRTUAL TABLE IF NOT EXISTS memory USING fts5(scope UNINDEXED, content);
             CREATE TABLE IF NOT EXISTS workflows(id INTEGER PRIMARY KEY, name TEXT NOT NULL, workspace TEXT NOT NULL, spec TEXT NOT NULL, approved INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE IF NOT EXISTS schedules(workflow_id INTEGER PRIMARY KEY REFERENCES workflows(id), calendar TEXT NOT NULL, enabled INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE IF NOT EXISTS workflow_locks(workflow_id INTEGER PRIMARY KEY REFERENCES workflows(id),pid INTEGER NOT NULL,identity TEXT NOT NULL);
             CREATE INDEX IF NOT EXISTS actions_run ON actions(run_id,id);
             CREATE INDEX IF NOT EXISTS usage_run ON usage(run_id);",
        )?;
        if version < 4 {
            connection.execute("ALTER TABLE sessions ADD COLUMN profile_id INTEGER", [])?;
        }
        if version < 5 {
            connection.execute_batch("PRAGMA foreign_keys=OFF; BEGIN IMMEDIATE;")?;
            let current: u32 = connection.query_row("PRAGMA user_version", [], |r| r.get(0))?;
            if current < 5 {
                connection.execute_batch(
                    "CREATE TABLE sessions_v5 (
                    id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL,
                    created_at INTEGER NOT NULL DEFAULT (unixepoch()), profile_id INTEGER);
                    INSERT INTO sessions_v5 SELECT id,title,created_at,profile_id FROM sessions;
                    DROP TABLE sessions;
                    ALTER TABLE sessions_v5 RENAME TO sessions;
                    PRAGMA user_version=5;",
                )?;
                if connection.prepare("PRAGMA foreign_key_check")?.exists([])? {
                    return Err("Invalid session references during migration".into());
                }
            }
            connection.execute_batch("COMMIT; PRAGMA foreign_keys=ON;")?;
        }
        Ok(Self(connection))
    }

    pub fn recover(&self) -> Result<usize> {
        let rows = self.0.prepare("SELECT runs.id,run_owners.pid,run_owners.identity FROM runs LEFT JOIN run_owners ON run_id=runs.id WHERE state='running'")?
            .query_map([], |r| Ok((r.get::<_,i64>(0)?, r.get::<_,Option<u32>>(1)?, r.get::<_,Option<String>>(2)?)))?.collect::<std::result::Result<Vec<_>,_>>()?;
        let mut count = 0;
        for (id, pid, identity) in rows {
            if pid.zip(identity).is_some_and(|(pid, identity)| {
                crate::persistence::process_identity(pid).is_some_and(|current| current == identity)
            }) {
                continue;
            }
            if self.interrupt_run(id, "The process was interrupted. Review the journal and checkpoints before continuing.")? {
                count += 1;
            }
        }
        Ok(count)
    }

    pub fn interrupt_run(&self, run: i64, detail: &str) -> Result<bool> {
        let transaction = self.0.unchecked_transaction()?;
        let changed = transaction.execute(
            "UPDATE runs SET state='interrupted',detail=? WHERE id=? AND state='running'",
            params![detail, run],
        )?;
        if changed != 0 {
            transaction.execute(
                "UPDATE actions SET state=CASE state WHEN 'started' THEN 'uncertain' ELSE 'cancelled' END
                 WHERE run_id=? AND state IN ('started','pending')",
                [run],
            )?;
        }
        transaction.commit()?;
        Ok(changed != 0)
    }

    pub fn resumable_workspace(&self, session: i64) -> Result<Option<PathBuf>> {
        use rusqlite::OptionalExtension;
        Ok(self
            .0
            .query_row(
                "SELECT scope FROM runs JOIN run_workspaces ON run_id=runs.id
             WHERE runs.id=(SELECT max(id) FROM runs WHERE session_id=?)
             AND runs.state IN ('interrupted','cancelled')",
                [session],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            .map(PathBuf::from))
    }

    pub fn sessions(&self) -> Result<Vec<Session>> {
        let mut statement = self
            .0
            .prepare("SELECT id, CASE title WHEN 'Sesi baru' THEN 'New chat' ELSE title END, profile_id FROM sessions ORDER BY id DESC")?;
        let rows = statement.query_map([], |row| {
            Ok(Session {
                id: row.get(0)?,
                title: row.get(1)?,
                profile_id: row.get::<_, Option<i64>>(2)?.map(|id| id as u64),
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn create_session(&self) -> Result<i64> {
        // With N sessions, at least one of the first N+1 labels is free.
        // Allocate it atomically while keeping the session ID independent.
        self.0.execute(
            "WITH candidates(n) AS (
                SELECT 1 UNION ALL SELECT row_number() OVER () + 1 FROM sessions
             )
             INSERT INTO sessions(title)
             SELECT 'Agent ' || min(n) FROM candidates
             WHERE 'Agent ' || n NOT IN (SELECT title FROM sessions WHERE title IS NOT NULL)",
            [],
        )?;
        Ok(self.0.last_insert_rowid())
    }

    pub fn rename_session(&self, id: i64, title: &str) -> Result<()> {
        self.0
            .execute("UPDATE sessions SET title=? WHERE id=?", params![title, id])?;
        Ok(())
    }

    pub fn set_session_profile(&self, id: i64, profile: Option<u64>) -> Result<()> {
        self.0.execute(
            "UPDATE sessions SET profile_id=? WHERE id=?",
            params![profile.map(|p| p as i64), id],
        )?;
        Ok(())
    }

    pub fn delete_session(&self, id: i64) -> Result<()> {
        if !self.setting(&format!("browser:key:{id}"), "")?.is_empty() {
            return Err("Delete this agent’s local profile in Settings → Browser before deleting the agent.".into());
        }
        crate::browser_profile::clear_local(self, id)?;
        let transaction = self.0.unchecked_transaction()?;
        transaction.execute(
            "DELETE FROM backups WHERE action_id IN (SELECT id FROM actions WHERE run_id IN (SELECT id FROM runs WHERE session_id=?))",
            [id],
        )?;
        transaction.execute(
            "DELETE FROM actions WHERE run_id IN (SELECT id FROM runs WHERE session_id=?)",
            [id],
        )?;
        transaction.execute(
            "DELETE FROM usage WHERE run_id IN (SELECT id FROM runs WHERE session_id=?)",
            [id],
        )?;
        transaction.execute(
            "DELETE FROM run_owners WHERE run_id IN (SELECT id FROM runs WHERE session_id=?)",
            [id],
        )?;
        transaction.execute(
            "DELETE FROM run_workspaces WHERE run_id IN (SELECT id FROM runs WHERE session_id=?)",
            [id],
        )?;
        transaction.execute("DELETE FROM runs WHERE session_id=?", [id])?;
        transaction.execute("DELETE FROM messages WHERE session_id=?", [id])?;
        transaction.execute(
            "DELETE FROM settings WHERE key=?",
            [format!("browser:bookmarks:{id}")],
        )?;
        transaction.execute("DELETE FROM sessions WHERE id=?", [id])?;
        transaction.commit()?;
        Ok(())
    }

    pub fn messages(&self, session: i64) -> Result<Vec<Message>> {
        let mut statement = self
            .0
            .prepare("SELECT role, content FROM messages WHERE session_id=? ORDER BY id")?;
        let rows = statement.query_map([session], |row| {
            Ok(Message {
                role: row.get(0)?,
                content: row.get(1)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn last_user_message(&self, session: i64) -> Result<Option<String>> {
        use rusqlite::OptionalExtension;
        Ok(self.0.query_row(
            "SELECT content FROM messages WHERE session_id=? AND role='user' ORDER BY id DESC LIMIT 1",
            [session],
            |row| row.get(0),
        ).optional()?)
    }

    pub fn begin_run(&self, session: i64, prompt: &str) -> Result<i64> {
        self.start_attempt(session, prompt, false)
    }
    pub fn resume_run(&self, session: i64, prompt: &str) -> Result<i64> {
        if self.resumable_workspace(session)?.is_none()
            || self.last_user_message(session)?.as_deref() != Some(prompt)
        {
            return Err("The interrupted task has changed.".into());
        }
        self.start_attempt(session, prompt, true)
    }
    fn start_attempt(&self, session: i64, prompt: &str, resuming: bool) -> Result<i64> {
        let transaction = self.0.unchecked_transaction()?;
        let title: String = prompt.chars().take(42).collect();
        transaction.execute(
            "UPDATE sessions SET title=? WHERE id=? AND title IN ('Sesi baru','New chat')",
            params![title, session],
        )?;
        if !resuming {
            transaction.execute(
                "INSERT INTO messages(session_id,role,content) VALUES (?,'user',?)",
                params![session, prompt],
            )?;
        }
        transaction.execute(
            "INSERT INTO runs(session_id,state) VALUES (?,'running')",
            [session],
        )?;
        let id = transaction.last_insert_rowid();
        transaction.execute(
            "INSERT INTO run_owners VALUES (?,?,?)",
            params![
                id,
                std::process::id(),
                crate::persistence::process_identity(std::process::id()).unwrap_or_default()
            ],
        )?;
        transaction.commit()?;
        Ok(id)
    }

    pub fn complete_run(&self, run: i64, reply: &crate::provider::Reply) -> Result<()> {
        let transaction = self.0.unchecked_transaction()?;
        let session: i64 = transaction.query_row(
            "SELECT session_id FROM runs WHERE id=? AND state='running'",
            [run],
            |r| r.get(0),
        )?;
        transaction.execute(
            "INSERT INTO messages(session_id,role,content) VALUES (?,'assistant',?)",
            params![session, reply.content],
        )?;
        transaction.execute(
            "UPDATE runs SET state='completed',input_tokens=?,output_tokens=? WHERE id=?",
            params![reply.input_tokens, reply.output_tokens, run],
        )?;
        transaction.commit()?;
        Ok(())
    }

    /// Chat session (agent) that owns a run. Errors when the run is
    /// unknown or already finished.
    pub fn session_for_run(&self, run: i64) -> Result<i64> {
        Ok(self.0.query_row(
            "SELECT session_id FROM runs WHERE id=? AND state='running'",
            [run],
            |r| r.get(0),
        )?)
    }

    pub fn fail_run(&self, run: i64, cancelled: bool, detail: &str) -> Result<()> {
        let tx = self.0.unchecked_transaction()?;
        let changed=tx.execute("UPDATE runs SET state=?,detail=?,
            input_tokens=COALESCE((SELECT sum(input_tokens) FROM usage WHERE run_id=runs.id),input_tokens),
            output_tokens=COALESCE((SELECT sum(output_tokens) FROM usage WHERE run_id=runs.id),output_tokens)
            WHERE id=? AND state='running'",params![if cancelled {"cancelled"} else {"failed"},detail,run])?;
        if changed == 1 && !cancelled {
            let message = if detail.contains("Action denied") {
                "Action denied. Task stopped.".to_owned()
            } else {
                format!(
                    "Task stopped. {}\n\nCheck the last result before retrying.",
                    detail.chars().take(512).collect::<String>()
                )
            };
            tx.execute("INSERT INTO messages(session_id,role,content) SELECT session_id,'assistant',? FROM runs WHERE id=?",params![message,run])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Record a visible callback in the chat for a running task (plan
    /// milestone reached, budget extended). The message persists as an
    /// assistant message so the user sees it in chat history, not only as
    /// a transient progress line. Never changes the run state.
    pub fn note_run(&self, run: i64, message: &str) -> Result<()> {
        self.0.execute(
            "INSERT INTO messages(session_id,role,content) SELECT session_id,'assistant',? FROM runs WHERE id=?",
            params![message, run],
        )?;
        Ok(())
    }

    /// Chat session (agent) that owns a run, whatever its state.
    pub fn session_of_run(&self, run: i64) -> Result<i64> {
        Ok(self
            .0
            .query_row("SELECT session_id FROM runs WHERE id=?", [run], |r| {
                r.get(0)
            })?)
    }

    pub fn task_history(&self, session: i64) -> Result<Vec<Message>> {
        let mut history = self.messages(session)?;
        // Runs and displayed turns can differ after resumes. Never send earlier
        // instructions following a denial, cancellation or failed run.
        let failed: i64=self.0.query_row("SELECT count(*) FROM runs WHERE session_id=? AND state IN ('failed','cancelled','interrupted')",[session],|r|r.get(0))?;
        if failed > 0 {
            let recent:i64=self.0.query_row("SELECT count(*) FROM runs WHERE session_id=?1 AND state='completed' AND id>(SELECT max(id) FROM runs WHERE session_id=?1 AND state IN ('failed','cancelled','interrupted'))",[session],|r|r.get(0))?;
            let start = history.len().saturating_sub(recent as usize * 2);
            history.drain(..start);
        }
        Ok(history)
    }
    pub fn chat_status(&self, session: i64) -> Result<String> {
        use rusqlite::OptionalExtension;
        Ok(self.0.query_row(
            "SELECT CASE WHEN state IN ('failed','cancelled','interrupted') THEN detail WHEN state='completed' THEN 'Completed' ELSE 'Ready' END FROM runs WHERE session_id=? ORDER BY id DESC LIMIT 1",
            [session], |row| row.get(0),
        ).optional()?.unwrap_or_else(|| "Ready".into()))
    }

    pub fn status(&self, session: i64) -> Result<String> {
        use rusqlite::OptionalExtension;
        Ok(self.0.query_row("SELECT state || CASE WHEN detail='' THEN '' ELSE ': ' || detail END FROM runs WHERE session_id=? ORDER BY id DESC LIMIT 1", [session], |r| r.get(0)).optional()?.unwrap_or_else(|| "Ready · No tasks yet".into()))
    }

    pub fn setting(&self, key: &str, default: &str) -> Result<String> {
        use rusqlite::OptionalExtension;
        Ok(self
            .0
            .query_row("SELECT value FROM settings WHERE key=?", [key], |r| {
                r.get(0)
            })
            .optional()?
            .unwrap_or_else(|| default.into()))
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.0.execute("INSERT INTO settings(key,value) VALUES (?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![key, value])?;
        Ok(())
    }

    pub fn clear_saved_approvals(&self) -> Result<()> {
        self.0
            .execute("DELETE FROM settings WHERE key GLOB 'approval:v1:*'", [])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checkpoint_is_atomic_and_recovers_without_replaying() {
        let store = Store::initialize(Connection::open_in_memory().unwrap()).unwrap();
        let session = store.create_session().unwrap();
        let run = store.begin_run(session, "checkpoint test").unwrap();
        store.bind_workspace(run, "/example/workspace").unwrap();
        let started = store
            .action_begin(run, "file.write", &serde_json::json!({"path":"first.rs"}))
            .unwrap();
        store.action_state(started, "started", "").unwrap();
        store
            .action_begin(run, "file.write", &serde_json::json!({"path":"second.rs"}))
            .unwrap();
        assert_eq!(store.recover().unwrap(), 0);
        assert_eq!(store.resumable_workspace(session).unwrap(), None);
        store
            .0
            .execute("DELETE FROM run_owners WHERE run_id=?", [run])
            .unwrap();
        assert_eq!(store.recover().unwrap(), 1);
        assert!(store.status(session).unwrap().starts_with("interrupted"));
        assert_eq!(
            store.resumable_workspace(session).unwrap(),
            Some(PathBuf::from("/example/workspace"))
        );
        assert_eq!(
            store.last_user_message(session).unwrap().as_deref(),
            Some("checkpoint test")
        );
        let journal = store.action_overview(run).unwrap();
        assert!(journal.contains("uncertain"));
        assert!(journal.contains("first.rs"));
        assert!(journal.contains("cancelled"));
        let reply = crate::provider::Reply {
            content: "result".into(),
            input_tokens: 2,
            output_tokens: 3,
            metered: true,
        };
        assert!(store.complete_run(run, &reply).is_err());
        assert_eq!(store.messages(session).unwrap().len(), 1);
        let run = store.begin_run(session, "lanjutkan").unwrap();
        store.complete_run(run, &reply).unwrap();
        assert_eq!(store.resumable_workspace(session).unwrap(), None);
        assert!(store.complete_run(run, &reply).is_err());
        assert_eq!(store.messages(session).unwrap().len(), 3);
        assert_eq!(store.recover().unwrap(), 0);
    }

    #[test]
    fn delete_session_removes_messages_runs_and_session() {
        let store = Store::initialize(Connection::open_in_memory().unwrap()).unwrap();
        let first = store.create_session().unwrap();
        let second = store.create_session().unwrap();
        let run = store.begin_run(first, "delete test").unwrap();
        let reply = crate::provider::Reply {
            content: "result".into(),
            input_tokens: 1,
            output_tokens: 1,
            metered: false,
        };
        store.complete_run(run, &reply).unwrap();
        assert_eq!(store.messages(first).unwrap().len(), 2);
        store.delete_session(first).unwrap();
        let remaining = store.sessions().unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, second);
        assert!(store.messages(first).unwrap().is_empty());
        store.delete_session(second).unwrap();
        let fresh = store.create_session().unwrap();
        assert!(fresh > second);
        let run = store.begin_run(fresh, "old").unwrap();
        store.fail_run(run, false, "Action denied").unwrap();
        store.fail_run(run, false, "duplicate").unwrap();
        assert_eq!(store.messages(fresh).unwrap().len(), 2);
        assert!(store.task_history(fresh).unwrap().is_empty());
    }

    #[test]
    fn run_notes_persist_as_chat_messages() {
        // Own temp DB: the other store tests share one file per process and
        // run in parallel, so this test must not write into it.
        let path =
            std::env::temp_dir().join(format!("qyroq-test-notes-{}/state.db", std::process::id()));
        let store = Store::open(&path).unwrap();
        let session = store.create_session().unwrap();
        let run = store.begin_run(session, "noted").unwrap();
        store.note_run(run, "Rencana: Next milestone test").unwrap();
        assert_eq!(store.session_of_run(run).unwrap(), session);
        let messages = store.messages(session).unwrap();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[1].role, "assistant");
        assert!(messages[1].content.contains("Rencana:"));
    }

    #[test]
    fn sessions_and_settings_persist() {
        let path = std::env::temp_dir().join(format!("qyroq-test-{}/state.db", std::process::id()));
        {
            let store = Store::open(&path).unwrap();
            let session = store.create_session().unwrap();
            store.begin_run(session, "saved chat").unwrap();
            store.set_setting("model", "qwen3:4b").unwrap();
        }
        let store = Store::open(&path).unwrap();
        let sessions = store.sessions().unwrap();
        assert_eq!(sessions[0].title, format!("Agent {}", sessions[0].id));
        assert_eq!(store.setting("model", "").unwrap(), "qwen3:4b");
        drop(store);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
