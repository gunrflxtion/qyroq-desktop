//! Execution checks shared by interactive agent runs.
use crate::{Result, store::Store, tools::Call};
use serde_json::{Value, json};
use std::path::Path;

pub(crate) async fn batch_read(
    store: &Store,
    run: i64,
    workspace: &Path,
    args: &Value,
) -> Result<String> {
    let Some(paths) = args["paths"].as_array().filter(|paths| {
        (1..=4).contains(&paths.len())
            && paths.iter().all(|p| {
                p.as_str()
                    .is_some_and(|s| !s.trim().is_empty() && s.len() <= 1024)
            })
    }) else {
        return Ok("TOOL FAILED: supply one to four relative text file paths".into());
    };
    let mut requests = vec![];
    for path in paths {
        let id = store.action_begin(run, "file.read", &json!({"path":path}))?;
        store.action_state(id, "started", "")?;
        requests.push((id, path.as_str().unwrap()));
    }
    let results = futures_util::future::join_all(
        requests
            .iter()
            .map(|(_, p)| crate::agent::worker_read(workspace, p)),
    )
    .await;
    let mut items = vec![];
    for ((id, path), result) in requests.into_iter().zip(results) {
        match result {
            Ok(text) => {
                store.action_state(id, "completed", "Read workspace excerpt")?;
                items.push(json!({"path":path,"text":crate::agent::clip(&text,1400)}));
            }
            Err(e) => {
                store.action_state(id, "failed", "Workspace read failed")?;
                items.push(json!({"path":path,"error":e.to_string()}));
            }
        }
    }
    Ok(Value::Array(items).to_string())
}

impl Store {
    // Walk consecutive interrupted attempts in this session and workspace.
    // IDs can change between launches, so never rely on matching an old UI ID.
    pub(crate) fn replay_risk(&self, run: i64, call: &Call) -> Result<bool> {
        if crate::tools::read_only(&call.name)
            || matches!(
                call.name.as_str(),
                "desktop.inspect"
                    | "desktop.read"
                    | "desktop.scan"
                    | "browser.text"
                    | "browser.wait"
                    | "browser.network"
                    | "browser.fields"
            )
        {
            return Ok(false);
        }
        let ui = call.name.starts_with("desktop.") || call.name.starts_with("browser.");
        let mut stmt=self.0.prepare("SELECT a.tool,a.arguments,a.state FROM actions a
            JOIN runs r ON r.id=a.run_id JOIN run_workspaces w ON w.run_id=r.id
            WHERE r.session_id=(SELECT session_id FROM runs WHERE id=?1)
            AND r.id<?1 AND r.id>COALESCE((SELECT max(id) FROM runs WHERE session_id=r.session_id AND id<?1 AND state NOT IN ('interrupted','cancelled')),0)
            AND w.scope=(SELECT scope FROM run_workspaces WHERE run_id=?1)
            AND a.state IN ('uncertain','started','completed')")?;
        let encoded = call.arguments.to_string();
        let mut rows = stmt.query([run])?;
        while let Some(row) = rows.next()? {
            let name: String = row.get(0)?;
            let prior_ui = matches!(
                name.as_str(),
                "desktop.press"
                    | "desktop.activate"
                    | "desktop.click"
                    | "desktop.key"
                    | "browser.click"
                    | "desktop.close"
            );
            if ui
                && prior_ui
                && matches!(
                    call.name.as_str(),
                    "desktop.press"
                        | "desktop.activate"
                        | "desktop.click"
                        | "desktop.key"
                        | "browser.click"
                        | "desktop.close"
                )
            {
                return Ok(true);
            }
            if name == call.name
                && (ui
                    || row.get::<_, String>(2)? != "completed"
                    || row.get::<_, String>(1)? == encoded)
            {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
