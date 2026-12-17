//! Ordered, observable milestones. A plan never authorizes a tool call.
use crate::{Result, tools::Call};
use serde::Deserialize;
use serde_json::Value;
use std::collections::VecDeque;

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct Milestone {
    role: String,
    tool: String,
    target: String,
    #[serde(default)]
    expect: Option<String>,
}

#[derive(Default)]
pub(crate) struct Plan {
    pub(crate) started: bool,
    remaining: VecDeque<Milestone>,
}

impl Plan {
    pub(crate) fn start(&mut self, args: &Value) -> Result<()> {
        if self.started {
            return Err("A plan is already active".into());
        }
        let steps: VecDeque<Milestone> = serde_json::from_value(args["steps"].clone())?;
        if !(1..=16).contains(&steps.len()) {
            return Err("Use 1–16 milestones".into());
        }
        for m in &steps {
            if !matches!(
                m.role.as_str(),
                "research" | "coding" | "browser" | "desktop" | "communication"
            ) || m.target.trim().is_empty()
                || m.target.len() > 512
            {
                return Err("Invalid role or target".into());
            }
            match m.tool.as_str() {
                "desktop.scan" | "browser.text" | "file.read"
                    if m.expect
                        .as_ref()
                        .is_some_and(|s| !s.trim().is_empty() && s.len() <= 512) => {}
                "file.write" | "file.patch" | "report.pdf" | "browser.type"
                    if m.expect.is_none() => {}
                _ => {
                    return Err(
                        "Use an evidence-producing tool and supply expect only for reads".into(),
                    );
                }
            }
        }
        self.remaining = steps;
        self.started = true;
        Ok(())
    }
    pub(crate) fn next_tool(&self) -> Option<&str> {
        self.remaining.front().map(|m| m.tool.as_str())
    }
    /// String `expect` dari milestone terdepan, bila ada. Dipakai gate
    /// verifikasi sebagai kriteria yang bisa diperiksa.
    pub(crate) fn next_expect(&self) -> Option<String> {
        self.remaining.front().and_then(|m| m.expect.clone())
    }
    pub(crate) fn remaining(&self) -> usize {
        self.remaining.len()
    }
    pub(crate) fn next(&self) -> Option<String> {
        self.remaining.front().map(|m| {
            format!(
                "{}: {} on {:?}, expected {:?} ({} remaining)",
                m.role,
                m.tool,
                m.target,
                m.expect,
                self.remaining.len()
            )
        })
    }
    pub(crate) fn observe(&mut self, call: &Call, output: &str) -> bool {
        let Some(m) = self.remaining.front() else {
            return false;
        };
        if call.name != m.tool || output.starts_with("TOOL FAILED:") {
            return false;
        }
        let key = match m.tool.as_str() {
            "desktop.scan" => "window",
            "browser.text" | "browser.type" => "selector",
            _ => "path",
        };
        if call.arguments[key] != m.target {
            return false;
        }
        let verified = match m.tool.as_str() {
            "desktop.scan" => serde_json::from_str::<Value>(output)
                .is_ok_and(|v| v["verified_text"].as_str() == m.expect.as_deref()),
            "browser.type" => output == "Field value verified",
            "browser.text" | "file.read" => m.expect.as_ref().is_some_and(|e| output.contains(e)),
            _ => output.starts_with("Saved ") && output.contains("Checkpoint action_id="),
        };
        if verified {
            self.remaining.pop_front();
        }
        verified
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn rejects_wrong_target_failure_and_replacement() {
        let mut p = Plan::default();
        let args = json!({"steps":[{"role":"communication","tool":"desktop.scan","target":"Inbox","expect":"Delivered"}]});
        p.start(&args).unwrap();
        assert!(p.start(&args).is_err());
        let scan = |window: &str| Call {
            name: "desktop.scan".into(),
            arguments: json!({"window":window}),
        };
        let proof = r#"{"verified_text":"Delivered"}"#;
        assert!(!p.observe(&scan("Other"), proof));
        assert!(!p.observe(&scan("Inbox"), "TOOL FAILED: Delivered"));
        assert!(!p.observe(&scan("Inbox"), "{}"));
        assert!(p.observe(&scan("Inbox"), proof));
        assert!(p.next().is_none());
    }
}
