use crate::Result;
#[cfg(unix)]
use std::path::PathBuf;
use std::{path::Path, process::Stdio, time::Duration};
use tokio::{
    io::AsyncReadExt,
    process::{Child, Command},
};

pub const OUTPUT_LIMIT: usize = 64 * 1024;

pub struct Process {
    pub child: Child,
    #[cfg(windows)]
    _job: std::os::windows::io::OwnedHandle,
    #[cfg(unix)]
    group: u32,
    #[cfg(unix)]
    identity: Option<String>,
}
#[cfg(unix)]
impl Drop for Process {
    fn drop(&mut self) {
        // Kill the complete managed process group even when an async task is cancelled.
        let current = crate::persistence::process_identity(self.group);
        if current.is_none() || (self.identity.is_some() && self.identity == current) {
            unsafe {
                libc::kill(-(self.group as i32), libc::SIGKILL);
            }
        }
    }
}

#[cfg(windows)]
pub fn command(_: &Path, _: &[String], _: bool, _: bool) -> Result<Command> {
    Err("Restricted command execution requires a Windows sandbox. No command was run.".into())
}
#[cfg(unix)]
pub fn command(
    workspace: &Path,
    argv: &[String],
    writable: bool,
    network: bool,
) -> Result<Command> {
    if argv.is_empty()
        || argv.len() > 64
        || argv.iter().any(|a| a.len() > 16384 || a.contains('\0'))
    {
        return Err("Invalid command arguments".into());
    }
    let workspace = workspace.canonicalize()?;
    if !workspace.is_dir() || workspace == Path::new("/") {
        return Err("Choose a workspace directory other than the filesystem root".into());
    }
    let mut command = Command::new("/usr/bin/bwrap");
    command.args(["--die-with-parent", "--new-session", "--unshare-all"]);
    if network {
        command.arg("--share-net");
    }
    for path in [
        "/usr",
        "/bin",
        "/sbin",
        "/lib",
        "/lib64",
        "/etc/ssl",
        "/etc/resolv.conf",
        "/etc/hosts",
        "/etc/nsswitch.conf",
        "/etc/passwd",
        "/etc/group",
        "/etc/alternatives",
        "/etc/ld.so.cache",
    ] {
        if Path::new(path).exists() {
            command.args(["--ro-bind", path, path]);
        }
    }
    command.args([
        "--proc",
        "/proc",
        "--dev",
        "/dev",
        "--tmpfs",
        "/tmp",
        "--dir",
        "/tmp/home",
    ]);
    let mut path = "/usr/bin:/bin".to_string();
    if let Some(home) = std::env::var_os("HOME") {
        let toolchains = PathBuf::from(home).join(".rustup/toolchains");
        if toolchains.is_dir() {
            for entry in std::fs::read_dir(toolchains)?.flatten() {
                if entry.file_name().to_string_lossy().starts_with("stable-") {
                    command.arg("--ro-bind").arg(entry.path()).arg("/opt/rust");
                    path = format!("/opt/rust/bin:{path}");
                    break;
                }
            }
        }
    }
    command
        .arg(if writable { "--bind" } else { "--ro-bind" })
        .arg(&workspace)
        .arg(&workspace);
    command.arg("--chdir").arg(&workspace).args([
        "--clearenv",
        "--setenv",
        "PATH",
        &path,
        "--setenv",
        "HOME",
        "/tmp/home",
        "--setenv",
        "CARGO_HOME",
        "/tmp/cargo",
        "--setenv",
        "LANG",
        "C.UTF-8",
        "--",
    ]);
    command.args(argv).env_clear();
    Ok(command)
}

pub fn spawn(mut command: Command) -> Result<Process> {
    command.stderr(Stdio::null());
    spawn_pipes(command)
}
#[cfg(windows)]
fn spawn_pipes(mut command: Command) -> Result<Process> {
    let child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .creation_flags(0x08000000)
        .spawn()?;
    let job = crate::win::manage(&child)?;
    Ok(Process { child, _job: job })
}
#[cfg(unix)]
fn spawn_pipes(mut command: Command) -> Result<Process> {
    let parent = std::process::id() as i32;
    // Also terminate the direct child if the host process crashes before Drop can run.
    unsafe {
        command.pre_exec(move || {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            if libc::getppid() != parent {
                libc::raise(libc::SIGKILL);
            }
            Ok(())
        });
    }
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .process_group(0);
    let child = command.spawn()?;
    let group = child.id().ok_or("The process has no PID")?;
    let identity = crate::persistence::process_identity(group);
    Ok(Process {
        child,
        group,
        identity,
    })
}

pub async fn output(command: Command, seconds: u64) -> Result<String> {
    let output = capture(command, seconds).await?;
    Ok(format!(
        "exit={}\n{}\n{}",
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    ))
}

pub async fn capture(mut command: Command, seconds: u64) -> Result<std::process::Output> {
    command.stderr(Stdio::piped());
    let mut process = spawn_pipes(command)?;
    process.child.stdin.take();
    let mut stdout = process
        .child
        .stdout
        .take()
        .ok_or("Standard output is unavailable")?;
    let mut stderr = process
        .child
        .stderr
        .take()
        .ok_or("Standard error is unavailable")?;
    let output = tokio::time::timeout(Duration::from_secs(seconds), async {
        let mut bytes = vec![];
        let mut errors = vec![];
        let mut out_buf=[0;4096];let mut err_buf=[0;4096];let mut out_done=false;let mut err_done=false;
        while !out_done || !err_done {
            tokio::select! {
                count=stdout.read(&mut out_buf),if !out_done=>{let count=count?;out_done=count==0;bytes.extend_from_slice(&out_buf[..count]);},
                count=stderr.read(&mut err_buf),if !err_done=>{let count=count?;err_done=count==0;errors.extend_from_slice(&err_buf[..count]);},
            }
            if bytes.len()+errors.len()>OUTPUT_LIMIT{return Err::<_,crate::Error>("Output exceeded 64 KiB. The process was stopped.".into());}
        }
        let status = process.child.wait().await?;
        Ok(std::process::Output { status, stdout: bytes, stderr: errors })
    })
    .await
    .map_err(|_| "Command timed out and was stopped")??;
    Ok(output)
}
