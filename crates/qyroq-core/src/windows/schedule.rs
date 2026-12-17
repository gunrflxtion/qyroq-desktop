use super::*;
use tokio::process::Command;

fn trigger(calendar: &str) -> Result<Vec<&str>> {
    let (kind, time) = match calendar.trim() {
        "hourly" => return Ok(vec!["/SC", "HOURLY"]),
        "daily" => ("daily", "00:00"),
        value => value.split_once(' ').unwrap_or(("daily", value)),
    };
    let bytes = time.as_bytes();
    if bytes.len() != 5
        || bytes[2] != b':'
        || ![0, 1, 3, 4].iter().all(|i| bytes[*i].is_ascii_digit())
        || &bytes[..2] > b"23".as_slice()
        || &bytes[3..] > b"59".as_slice()
    {
        return Err("Use hourly, daily, HH:MM or Mon..Fri HH:MM".into());
    }
    match kind {
        "daily" => Ok(vec!["/SC", "DAILY", "/ST", time]),
        "Mon..Fri" => Ok(vec![
            "/SC",
            "WEEKLY",
            "/D",
            "MON,TUE,WED,THU,FRI",
            "/ST",
            time,
        ]),
        _ => Err("Unsupported Windows schedule".into()),
    }
}
fn scheduler() -> Result<Command> {
    let mut task = Command::new(crate::win::system("schtasks.exe")?);
    task.creation_flags(0x08000000)
        .kill_on_drop(true)
        .stdin(std::process::Stdio::null());
    Ok(task)
}
pub async fn schedule(
    database: &Path,
    id: i64,
    calendar: &str,
    enabled: bool,
    executable: &Path,
) -> Result<()> {
    let store = Store::open(database)?;
    let prev = store.workflow_schedule(id)?;
    let name = unit_name(database, id)?;
    if database.canonicalize()? != crate::store::data_path()?.canonicalize()?
        || executable.canonicalize()? != std::env::current_exe()?.canonicalize()?
    {
        return Err("Invalid scheduler target".into());
    }
    let mut cmd = scheduler()?;
    if enabled {
        if !store.workflow(id)?.1 {
            return Err("Approve all workflow steps before scheduling".into());
        }
        if prev.enabled {
            return if prev.calendar == calendar {
                Ok(())
            } else {
                Err("Disable the existing schedule before editing".into())
            };
        }
        let exe = executable.to_str().ok_or("Invalid executable path")?;
        cmd.args([
            "/Create",
            "/TN",
            &name,
            "/IT",
            "/RL",
            "LIMITED",
            "/TR",
            &format!("\"{exe}\" --run-scheduled-workflow {id}"),
        ])
        .args(trigger(calendar)?);
    } else {
        if !prev.enabled {
            return Ok(());
        }
        cmd.args(["/Delete", "/TN", &name, "/F"]);
    }
    let out = tokio::time::timeout(std::time::Duration::from_secs(20), cmd.output()).await??;
    if !out.status.success() {
        return Err(format!(
            "Task Scheduler: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )
        .into());
    }
    let saved=store.0.execute("INSERT INTO schedules VALUES (?,?,?) ON CONFLICT(workflow_id) DO UPDATE SET calendar=excluded.calendar,enabled=excluded.enabled",params![id,if enabled{calendar}else{&prev.calendar},enabled]);
    if let Err(err) = saved {
        if enabled {
            let _ = scheduler()?
                .args(["/Delete", "/TN", &name, "/F"])
                .output()
                .await;
        }
        return Err(err.into());
    }
    Ok(())
}
