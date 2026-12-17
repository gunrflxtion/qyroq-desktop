use crate::{Result, tools::Call};
use serde_json::{Value, json};
use std::path::PathBuf;
pub const CATALOG: &str = "desktop.apps {} lists supported Windows apps. desktop.open {app} launches a listed application; desktop.inspect {app} reads accessible labels; desktop.calculate {app:Calculator,expression} verifies nonnegative integer addition; desktop.search {app:Telegram,query} searches open Telegram. A launched process does not prove a visible window.";
#[derive(Default)]
pub struct Desktop {
    pub(crate) screenshot: Option<crate::provider::vision::ImageInput>,
    pub(crate) refresh_app: Option<String>,
}
#[derive(Debug)]
pub struct TargetChanged;
impl std::fmt::Display for TargetChanged {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Application changed")
    }
}
impl std::error::Error for TargetChanged {}
fn name(app: &str) -> &str {
    match app.trim() {
        "kalkulator" | "calc" => "calculator",
        other => other,
    }
}
pub(crate) fn app_matches(a: &str, b: &str) -> bool {
    name(&a.to_lowercase()) == name(&b.to_lowercase())
}
fn apps() -> Vec<(&'static str, PathBuf)> {
    let mut list = Vec::new();
    if let Some(root) = std::env::var_os("SystemRoot") {
        let sys = PathBuf::from(root).join("System32");
        for (name, file) in [
            ("Calculator", "calc.exe"),
            ("Notepad", "notepad.exe"),
            ("Paint", "mspaint.exe"),
        ] {
            list.push((name, sys.join(file)));
        }
    }
    if let Some(base) = std::env::var_os("APPDATA") {
        list.push((
            "Telegram",
            PathBuf::from(base).join("Telegram Desktop/Telegram.exe"),
        ));
    }
    list.retain(|(_, p)| p.is_absolute() && p.is_file());
    list
}
pub(crate) mod routines {
    use super::*;
    pub(crate) fn request(prompt: &str) -> Option<Call> {
        let lower = prompt.trim().to_lowercase();
        if let Some(expr) = [
            "buka aplikasi kalkulator dan ketik ",
            "buka kalkulator dan ketik ",
            "buka kalkulator lalu ketik ",
            "open calculator and type ",
        ]
        .iter()
        .find_map(|p| lower.strip_prefix(p))
        {
            let (expr, result) = addition(expr)?;
            return Some(Call {
                name: "desktop.calculate".into(),
                arguments: json!({"app":"Calculator","expression":expr,"result":result}),
            });
        }
        let app = ["buka aplikasi ", "buka ", "open ", "launch "]
            .iter()
            .find_map(|s| lower.strip_prefix(s))?;
        apps()
            .iter()
            .any(|(id, _)| app_matches(id, app))
            .then(|| Call {
                name: "desktop.open".into(),
                arguments: json!({"app":app}),
            })
    }
}
pub fn addition(expr: &str) -> Option<(String, u64)> {
    let (a, b) = expr.split_once('+')?;
    let a = a.trim().parse::<u32>().ok()?;
    let b = b.trim().parse::<u32>().ok()?;
    Some((format!("{a}+{b}"), u64::from(a) + u64::from(b)))
}
pub(crate) fn launch_request(prompt: &str) -> Option<Call> {
    routines::request(prompt)
}
fn target(call: &Call) -> Result<(&'static str, PathBuf)> {
    let requested = call.arguments["app"].as_str().ok_or("Missing app")?;
    apps()
        .into_iter()
        .find(|(app, _)| app_matches(requested, app))
        .ok_or_else(|| "Unsupported Windows application".into())
}
impl Desktop {
    pub(crate) fn element_app(&self, call: &Call) -> Option<String> {
        target(call).ok().map(|(a, _)| a.to_owned())
    }
    pub(crate) fn pending_window(&self) -> Option<&str> {
        None
    }
    pub async fn preview(&mut self, call: &Call) -> Result<Value> {
        match call.name.as_str() {
            "desktop.apps" => Ok(json!(apps().iter().map(|x| x.0).collect::<Vec<_>>())),
            "desktop.open" | "desktop.inspect" | "desktop.calculate" | "desktop.search" => {
                let (app, path) = target(call)?;
                let mut data = json!({"app":app,"path":path,"op":call.name});
                match call.name.as_str() {
                    "desktop.calculate" => {
                        let (expr, result) = call.arguments["expression"]
                            .as_str()
                            .and_then(addition)
                            .filter(|_| app == "Calculator")
                            .ok_or("Use nonnegative integer addition in Calculator")?;
                        data["expression"] = json!(expr);
                        data["result"] = json!(result);
                    }
                    "desktop.search" => {
                        let query = call.arguments["query"]
                            .as_str()
                            .filter(|s| {
                                app == "Telegram"
                                    && !s.trim().is_empty()
                                    && s.len() <= 256
                                    && !s.chars().any(char::is_control)
                            })
                            .ok_or("Invalid Telegram search")?;
                        data["query"] = json!(query);
                    }
                    _ => (),
                }
                Ok(data)
            }
            _ => Err("Windows requires an accessible application target for this operation".into()),
        }
    }
    pub async fn execute(&mut self, call: &Call) -> Result<String> {
        let info = self.preview(call).await?;
        if call.name == "desktop.apps" {
            return Ok(info.to_string());
        }
        if call.name != "desktop.open" {
            return accessible(info).await;
        }
        let (app, path) = target(call)?;
        let child = std::process::Command::new(path).spawn()?;
        Ok(format!(
            "Launched {app} (PID {}). Window not verified.",
            child.id()
        ))
    }
}

// Fixed UI Automation program. Dynamic values are data on stdin, never shell source.
async fn accessible(info: Value) -> Result<String> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use std::process::Stdio;
    use tokio::io::AsyncWriteExt;
    let mut child =
        tokio::process::Command::new(crate::win::system("WindowsPowerShell/v1.0/powershell.exe")?)
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                include_str!("accessibility.ps1"),
            ])
            .env_remove("QYROQ_API_KEY")
            .creation_flags(0x08000000)
            .kill_on_drop(true)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
    let payload = STANDARD.encode(serde_json::to_vec(&info)?) + "\n";
    child
        .stdin
        .take()
        .ok_or("No automation input")?
        .write_all(payload.as_bytes())
        .await?;
    let out = tokio::time::timeout(std::time::Duration::from_secs(16), child.wait_with_output())
        .await??;
    if !out.status.success() || out.stdout.is_empty() || out.stdout.len() > 65536 {
        return Err("Windows UI Automation could not verify the target or result. Check the active window before retrying.".into());
    }
    Ok(String::from_utf8(out.stdout)?.trim().to_owned())
}
