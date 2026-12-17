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
                "desktop.scan" | "desktop.inspect" | "browser.text" | "file.read"
                    if m.expect.as_ref().is_some_and(|s| valid_expect(s)) => {}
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
            "desktop.inspect" => "app",
            "browser.text" | "browser.type" => "selector",
            _ => "path",
        };
        if call.arguments[key] != m.target {
            return false;
        }
        let verified = match m.tool.as_str() {
            "desktop.inspect" => m
                .expect
                .as_deref()
                .is_some_and(|e| assess(&call.name, output, e) == Verdict::Pass),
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

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    Pass,
    Uncertain,
    Fail,
}

pub(crate) fn valid_expect(s: &str) -> bool {
    !s.trim().is_empty() && s.chars().count() <= 512
}

pub(crate) fn assess(tool: &str, output: &str, expect: &str) -> Verdict {
    use Verdict::*;
    if !valid_expect(expect) || output.starts_with("TOOL FAILED:") {
        return Uncertain;
    }
    let data = serde_json::from_str::<Value>(output).unwrap_or_default();
    let text = match tool {
        "desktop.inspect" => data["elements"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|e| [e["name"].as_str(), e["text"].as_str()])
            .flatten()
            .collect::<Vec<_>>()
            .join("\n"),
        "desktop.scan" => data["verified_text"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| {
                data["words_xy_text"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|w| w[2].as_str())
                    .collect::<Vec<_>>()
                    .join(" ")
            }),
        "file.read" | "browser.text" => output.to_owned(),
        _ => return Uncertain,
    };
    let expected = expect.trim().to_lowercase();
    let mut found = false;
    for line in text.lines() {
        let line = line.trim().to_lowercase();
        if line.is_empty() {
            continue;
        }
        if ["not ", "never ", "tidak ", "belum "]
            .iter()
            .any(|n| line.contains(&format!("{n}{expected}")))
        {
            return Fail;
        }
        if let (Some((lhs, a)), Some((rhs, b))) = (expected.rsplit_once('='), line.rsplit_once('='))
            && lhs.trim() == rhs.trim()
            && let (Ok(x), Ok(y)) = (a.trim().parse::<f64>(), b.trim().parse::<f64>())
            && x != y
        {
            return Fail;
        }
        if line.match_indices(&expected).any(|(i, _)| {
            let end = i + expected.len();
            !line[..i].ends_with(char::is_alphanumeric)
                && !line[end..].starts_with(char::is_alphanumeric)
        }) {
            found = true
        }
    }
    if found { Pass } else { Uncertain }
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

#[cfg(test)]
mod gate_tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn inspect_requires_visible_evidence_for_the_planned_application() {
        let args = |expect: Value| json!({"steps":[{"role":"desktop","tool":"desktop.inspect","target":"Calculator","expect":expect}]});
        for bad in [Value::Null, json!(" "), json!("é".repeat(513))] {
            assert!(Plan::default().start(&args(bad)).is_err());
        }
        Plan::default()
            .start(&args(json!("é".repeat(512))))
            .unwrap();
        let mut plan = Plan::default();
        plan.start(&args(json!("1+1 = 2"))).unwrap();
        let inspect = |app: &str| Call {
            name: "desktop.inspect".into(),
            arguments: json!({"app":app}),
        };
        let output = r#"{"elements":[{"text":"1+1 = 2"}]}"#;
        assert!(!plan.observe(&inspect("Other"), output));
        assert!(!plan.observe(&inspect("Calculator"), r#"{"window":"1+1 = 2"}"#));
        assert!(plan.observe(&inspect("Calculator"), output));
        assert!(plan.next().is_none());
    }
    #[test]
    fn contradictory_and_missing_results_never_pass() {
        use Verdict::*;
        for (actual, expected, result) in [
            ("not sent", "sent", Fail),
            ("1+1 = 3", "1+1 = 2", Fail),
            ("12", "2", Uncertain),
            ("sent", "", Uncertain),
            ("queued", "sent", Uncertain),
            ("Sent", "sent", Pass),
        ] {
            let data = json!({"elements":[{"text":actual}]}).to_string();
            assert_eq!(assess("desktop.inspect", &data, expected), result);
        }
    }
}
