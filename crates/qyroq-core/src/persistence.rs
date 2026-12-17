use crate::{Result, store::Store};
use rusqlite::{OptionalExtension, params};
use sha2::{Digest, Sha256};

#[cfg(windows)]
pub fn process_identity(pid: u32) -> Option<String> {
    crate::win::identity(pid)
}
#[cfg(unix)]
pub fn process_identity(pid: u32) -> Option<String> {
    let boot = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let start = stat.rsplit_once(')')?.1.split_whitespace().nth(19)?;
    Some(format!("{}:{start}", boot.trim()))
}

pub fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

impl Store {
    pub fn action_overview(&self, run: i64) -> Result<String> {
        let mut statement = self.0.prepare(
            "SELECT id,substr(tool,1,80),state,
                CASE WHEN tool IN ('file.write','file.patch','report.pdf')
                    THEN substr(json_extract(arguments,'$.path'),1,256) END AS path
             FROM actions WHERE run_id=? ORDER BY id DESC LIMIT 64",
        )?;
        let rows = statement.query_map([run], |row| {
            let mut action = serde_json::json!({
                "id": row.get::<_, i64>(0)?,
                "tool": row.get::<_, String>(1)?,
                "state": row.get::<_, String>(2)?,
            });
            if let Some(path) = row.get::<_, Option<String>>(3)? {
                action["path"] = path.into();
            }
            Ok(action)
        })?;
        let mut entries = Vec::new();
        let mut bytes = 2;
        for row in rows {
            let encoded = row?.to_string();
            bytes += encoded.len() + 1;
            if bytes > 8192 {
                break;
            }
            entries.push(encoded);
        }
        Ok(format!("[{}]", entries.join(",")))
    }
    pub fn action_count(&self, run: i64) -> Result<u32> {
        Ok(self
            .0
            .query_row("SELECT count(*) FROM actions WHERE run_id=?", [run], |r| {
                r.get(0)
            })?)
    }
    pub fn bind_workspace(&self, run: i64, scope: &str) -> Result<()> {
        self.0.execute(
            "INSERT OR IGNORE INTO run_workspaces VALUES (?,?)",
            params![run, scope],
        )?;
        let bound: String = self.0.query_row(
            "SELECT scope FROM run_workspaces WHERE run_id=?",
            [run],
            |r| r.get(0),
        )?;
        if bound != scope {
            return Err("The workspace cannot change after the task starts".into());
        }
        Ok(())
    }
    pub fn mark_uncertain(&self, run: i64) -> Result<()> {
        self.0.execute(
            "UPDATE actions SET state='uncertain' WHERE run_id=? AND state='started'",
            [run],
        )?;
        Ok(())
    }
    pub fn action_begin(&self, run: i64, tool: &str, args: &serde_json::Value) -> Result<i64> {
        self.0.execute(
            "INSERT INTO actions(run_id,tool,arguments,state) VALUES (?,?,?,'pending')",
            params![run, tool, args.to_string()],
        )?;
        Ok(self.0.last_insert_rowid())
    }
    pub fn action_state(&self, id: i64, state: &str, output: &str) -> Result<()> {
        self.0.execute(
            "UPDATE actions SET state=?,output=? WHERE id=?",
            params![state, output, id],
        )?;
        Ok(())
    }
    pub fn run_edited_workspace(&self, run: i64) -> Result<bool> {
        Ok(self.0.query_row(
            "SELECT EXISTS(SELECT 1 FROM actions WHERE run_id=? AND state='completed' AND tool IN ('file.write','file.patch','report.pdf','checkpoint.restore'))",
            [run],
            |row| row.get(0),
        )?)
    }
    pub fn recent_actions(&self, run: i64, limit: u32) -> Result<Vec<String>> {
        Ok(self.0.prepare("SELECT id||' · '||tool||' · '||state||char(10)||substr(output,1,180) FROM actions WHERE run_id=? ORDER BY id DESC LIMIT ?")?.query_map(params![run,limit.clamp(1,32)],|r|r.get(0))?.collect::<std::result::Result<_,_>>()?)
    }
    pub fn journal(&self, run: i64) -> Result<Vec<String>> {
        Ok(self.0.prepare("SELECT entry FROM (
            SELECT created_at AS ts, id AS seq, id||' · '||tool||' · '||state||char(10)||arguments||char(10)||output AS entry FROM actions WHERE run_id=?1
            UNION ALL SELECT observed_at, 0, 'Refusal audit active at '||datetime(observed_at,'unixepoch')||' UTC' FROM refusal_audits WHERE run_id=?1
        ) ORDER BY ts,seq")?.query_map([run],|r|r.get(0))?.collect::<std::result::Result<_,_>>()?)
    }
    pub fn save_backup(&self, action: i64, path: &str, content: Option<&[u8]>) -> Result<()> {
        self.0.execute(
            "INSERT INTO backups(action_id,path,content) VALUES (?,?,?)",
            params![action, path, content],
        )?;
        Ok(())
    }
    pub fn backup_hash(&self, action: i64, bytes: &[u8]) -> Result<()> {
        self.0.execute(
            "UPDATE backups SET written_hash=? WHERE action_id=?",
            params![digest(bytes), action],
        )?;
        Ok(())
    }
    pub fn backup(
        &self,
        action: i64,
        workspace: &str,
    ) -> Result<(String, Option<Vec<u8>>, String)> {
        Ok(self.0.query_row("SELECT b.path,b.content,b.written_hash FROM backups b JOIN actions a ON a.id=b.action_id JOIN run_workspaces w ON w.run_id=a.run_id WHERE b.action_id=? AND w.scope=?",params![action,workspace],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?)
    }
    pub fn remember(&self, scope: &str, content: &str) -> Result<i64> {
        if content.len() > 8192 || content.trim().is_empty() {
            return Err("Memory entries must be 1–8192 bytes".into());
        }
        let count: u32 =
            self.0
                .query_row("SELECT count(*) FROM memory WHERE scope=?", [scope], |r| {
                    r.get(0)
                })?;
        if count >= 1000 {
            return Err("This workspace has reached its 1,000-entry memory limit".into());
        }
        self.0.execute(
            "INSERT INTO memory(scope,content) VALUES (?,?)",
            params![scope, content],
        )?;
        Ok(self.0.last_insert_rowid())
    }
    pub fn recall(&self, scope: &str, query: &str) -> Result<Vec<(i64, String)>> {
        let text = if query.trim().is_empty() {
            "SELECT rowid,content FROM memory WHERE scope=?1 ORDER BY rowid DESC LIMIT 10"
        } else {
            "SELECT rowid,content FROM memory WHERE scope=?1 AND memory MATCH ?2 ORDER BY rank LIMIT 10"
        };
        let mut statement = self.0.prepare(text)?;
        let mut rows = if query.trim().is_empty() {
            statement.query([scope])?
        } else {
            statement.query(params![scope, query])?
        };
        let mut result = vec![];
        while let Some(row) = rows.next()? {
            result.push((row.get(0)?, row.get(1)?));
        }
        Ok(result)
    }
    pub fn forget(&self, scope: &str, id: i64) -> Result<()> {
        self.0.execute(
            "DELETE FROM memory WHERE scope=? AND rowid=?",
            params![scope, id],
        )?;
        Ok(())
    }
    pub fn record_usage(
        &self,
        run: i64,
        role: &str,
        reply: &crate::provider::Reply,
        reserved: u64,
        actual: Option<u64>,
    ) -> Result<()> {
        self.0.execute(
            "INSERT INTO usage VALUES (?,?,?,?,?,?)",
            params![
                run,
                reply.metered.then_some(reply.input_tokens),
                reply.metered.then_some(reply.output_tokens),
                reserved.min(i64::MAX as u64) as i64,
                actual.map(|n| n.min(i64::MAX as u64) as i64),
                role
            ],
        )?;
        Ok(())
    }
    pub fn last_run(&self, session: i64) -> Result<Option<i64>> {
        Ok(self
            .0
            .query_row(
                "SELECT max(id) FROM runs WHERE session_id=?",
                [session],
                |r| r.get(0),
            )
            .optional()?
            .flatten())
    }
    pub fn cost_summary(&self, run: Option<i64>) -> Result<String> {
        let (count,input,output,actual,reserved,unknown):(i64,i64,i64,i64,i64,i64)=self.0.query_row("SELECT count(*),coalesce(sum(input_tokens),0),coalesce(sum(output_tokens),0),coalesce(sum(actual_microusd),0),coalesce(sum(CASE WHEN actual_microusd IS NULL THEN reserved_microusd ELSE 0 END),0),coalesce(sum(actual_microusd IS NULL),0) FROM usage WHERE ?1 IS NULL OR run_id=?1",[run],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?)))?;
        Ok(format!(
            "{count} calls recorded · {input} input / {output} output tokens reported · {actual} microUSD at configured rates · {unknown} calls without a reported cost, with {reserved} microUSD reserved"
        ))
    }
    pub fn has_usage(&self, run: i64) -> Result<bool> {
        Ok(self.0.query_row(
            "SELECT EXISTS(SELECT 1 FROM usage WHERE run_id=?)",
            [run],
            |r| r.get(0),
        )?)
    }
}

impl Store {
    pub(crate) fn last_completed(&self, run: i64, tool: &str) -> Result<bool> {
        Ok(self.0.query_row("SELECT COALESCE((SELECT state='completed' AND tool=?2 FROM actions WHERE run_id=?1 ORDER BY id DESC LIMIT 1),0)",rusqlite::params![run,tool],|row|row.get(0))?)
    }
}
