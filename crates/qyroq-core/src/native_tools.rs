use crate::{Result, sandbox, tools::Call};
use serde_json::json;
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
#[cfg(windows)]
use std::os::windows::fs::OpenOptionsExt;
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub const CATALOG: &str = "file.list {path?}; file.read {path,start_line?:0,max_lines?:200}; file.search {path,query}; file.write {path,content}; report.pdf {path,content} creates a new verified PDF from plain text at a relative workspace path; file.patch {path,old,new}; terminal.run {argv:[program,args]}; git.status {}; git.diff {}; git.log {}; skill.add {url, name?} fetches a skill (SKILL.md) from a GitHub link (a file, a folder, or a repo) or any direct markdown URL and adds it to this agent's own skills; the name is derived from the link unless name is given; browser.navigate {url}; browser.click {selector}; browser.fields {} lists editable fields and CSS selectors; browser.type {selector,text} fills one field; browser.text {selector?}; browser.wait {selector}; browser.screenshot {path}";

fn value<'a>(call: &'a Call, key: &str) -> Result<&'a str> {
    call.arguments
        .get(key)
        .and_then(|v| v.as_str())
        .ok_or_else(|| format!("Missing text argument: {key}").into())
}
fn path(workspace: &Path, value: &str) -> PathBuf {
    let target = Path::new(value);
    if target.is_absolute() {
        target.to_owned()
    } else {
        workspace.join(target)
    }
}
pub(crate) fn read(path: &Path) -> Result<String> {
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(crate::OPEN_FLAGS)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Err("Expected a regular file".into());
    }
    let mut bytes = vec![];
    file.take(262145).read_to_end(&mut bytes)?;
    if bytes.len() > 262144 {
        return Err("File exceeds 256 KiB; use a targeted terminal command".into());
    }
    Ok(String::from_utf8(bytes)?)
}

pub async fn execute(workspace: &Path, call: &Call) -> Option<Result<String>> {
    if !matches!(
        call.name.as_str(),
        "file.list"
            | "file.read"
            | "file.search"
            | "file.write"
            | "file.patch"
            | "terminal.run"
            | "git.status"
            | "git.diff"
            | "git.log"
    ) {
        return None;
    }
    Some(run(workspace, call).await)
}

pub(crate) fn command_timeout(call: &Call) -> Result<u64> {
    let Some(timeout) = call.arguments.get("timeout_secs") else {
        return Ok(30);
    };
    let timeout = timeout
        .as_u64()
        .filter(|seconds| (1..=600).contains(seconds))
        .ok_or("timeout_secs must be an integer from 1 to 600")?;
    let argv = call.arguments["argv"].as_array();
    let cargo_verification = argv.is_some_and(|argv| {
        argv.first().and_then(serde_json::Value::as_str) == Some("cargo")
            && matches!(
                argv.get(1).and_then(serde_json::Value::as_str),
                Some("build" | "check" | "test" | "clippy")
            )
    });
    if !cargo_verification {
        return Err("timeout_secs is supported for cargo build, check, test, and clippy".into());
    }
    Ok(timeout)
}

async fn run(workspace: &Path, call: &Call) -> Result<String> {
    let args = &call.arguments;
    match call.name.as_str() {
        "file.list" => {
            let target = path(
                workspace,
                args.get("path").and_then(|v| v.as_str()).unwrap_or("."),
            );
            let mut entries = std::fs::read_dir(target)?
                .take(201)
                .map(|e| e.map(|e| e.file_name().to_string_lossy().into_owned()))
                .collect::<std::io::Result<Vec<_>>>()?;
            if entries.len() > 200 {
                return Err("More than 200 entries; select a subdirectory".into());
            }
            entries.sort();
            Ok(entries.join("\n"))
        }
        "file.read" => {
            let text = read(&path(workspace, value(call, "path")?))?;
            let start = args.get("start_line").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let count = args
                .get("max_lines")
                .and_then(|v| v.as_u64())
                .unwrap_or(200)
                .clamp(1, 200) as usize;
            Ok(json!({"start_line":start,"total_lines":text.lines().count(),"content":text.lines().skip(start).take(count).collect::<Vec<_>>().join("\n")}).to_string())
        }
        "file.search" => {
            let text = read(&path(workspace, value(call, "path")?))?;
            let query = value(call, "query")?;
            Ok(text
                .lines()
                .enumerate()
                .filter(|(_, line)| line.contains(query))
                .take(200)
                .map(|(i, line)| format!("{}:{line}", i + 1))
                .collect::<Vec<_>>()
                .join("\n"))
        }
        "file.write" | "file.patch" => {
            let target = path(workspace, value(call, "path")?);
            let content = if call.name == "file.patch" {
                let text = read(&target)?;
                let old = value(call, "old")?;
                if old.is_empty() || text.find(old) != text.rfind(old) || !text.contains(old) {
                    return Err("Patch requires exactly one matching nonempty fragment".into());
                }
                text.replacen(old, value(call, "new")?, 1)
            } else {
                value(call, "content")?.to_owned()
            };
            if content.len() > 262144 {
                return Err("Write exceeds 256 KiB".into());
            }
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(false)
                .custom_flags(crate::OPEN_FLAGS)
                .open(&target)?;
            if !file.metadata()?.is_file() {
                return Err("Expected a regular file".into());
            }
            file.set_len(0)?;
            file.write_all(content.as_bytes())?;
            file.sync_all()?;
            Ok(format!(
                "Wrote {} bytes to {}",
                content.len(),
                target.display()
            ))
        }
        _ => {
            let argv = match call.name.as_str() {
                "git.status" => vec!["git".into(), "status".into(), "--short".into()],
                "git.diff" => vec![
                    "git".into(),
                    "diff".into(),
                    "--no-ext-diff".into(),
                    "--no-textconv".into(),
                ],
                "git.log" => vec!["git".into(), "log".into(), "-10".into(), "--oneline".into()],
                _ => args
                    .get("argv")
                    .and_then(|v| v.as_array())
                    .ok_or("argv must be an array")?
                    .iter()
                    .map(|v| {
                        v.as_str()
                            .map(str::to_owned)
                            .ok_or_else(|| "argv must contain strings".into())
                    })
                    .collect::<Result<Vec<String>>>()?,
            };
            if argv.is_empty()
                || argv.len() > 64
                || argv.iter().any(|s| s.contains('\0') || s.len() > 16384)
            {
                return Err("Invalid command arguments".into());
            }
            let mut command = tokio::process::Command::new(&argv[0]);
            if call.name.starts_with("git.") {
                command.args([
                    "--no-pager",
                    "--no-optional-locks",
                    "-c",
                    "core.fsmonitor=false",
                ]);
            }
            command
                .args(&argv[1..])
                .current_dir(workspace)
                .env_remove("QYROQ_API_KEY");
            let timeout = if call.name == "terminal.run" {
                command_timeout(call)?
            } else {
                30
            };
            sandbox::output(command, timeout).await
        }
    }
}
