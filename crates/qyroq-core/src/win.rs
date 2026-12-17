use crate::Result;
use std::{
    fs::File,
    os::windows::{
        ffi::OsStrExt,
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle},
    },
    path::{Path, PathBuf},
};
use windows_sys::{
    Wdk::{
        Foundation::OBJECT_ATTRIBUTES,
        Storage::FileSystem::{
            FILE_CREATE, FILE_OPEN, FILE_OPEN_IF, FILE_SYNCHRONOUS_IO_NONALERT, NtCreateFile,
        },
    },
    Win32::{Foundation::UNICODE_STRING, Storage::FileSystem::*},
};

pub trait FileExt {
    fn read_at(&self, buf: &mut [u8], offset: u64) -> std::io::Result<usize>;
}
impl FileExt for File {
    fn read_at(&self, buf: &mut [u8], offset: u64) -> std::io::Result<usize> {
        std::os::windows::fs::FileExt::seek_read(self, buf, offset)
    }
}

pub fn open(
    root: &Path,
    path: &Path,
    writable: bool,
    create: bool,
    exclusive: bool,
    delete: bool,
) -> Result<File> {
    let root = File::options()
        .read(true)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(root)?;
    let m = root.metadata()?;
    if !m.is_dir()
        || m.is_symlink()
        || std::os::windows::fs::MetadataExt::file_attributes(&m) & FILE_ATTRIBUTE_REPARSE_POINT
            != 0
    {
        return Err("Unsafe workspace".into());
    }
    let mut parts = Vec::new();
    for c in path.components() {
        match c {
            std::path::Component::CurDir => continue,
            std::path::Component::Normal(s) if !s.to_string_lossy().contains([':', '\0']) => {
                parts.push(s)
            }
            _ => return Err("Invalid workspace path".into()),
        }
    }
    if parts.is_empty() {
        if writable {
            return Err("Expected a file".into());
        }
        return Ok(root);
    }
    let mut name = parts
        .iter()
        .collect::<PathBuf>()
        .as_os_str()
        .encode_wide()
        .collect::<Vec<_>>();
    let size = u16::try_from(name.len() * 2)?;
    let unicode = UNICODE_STRING {
        Length: size,
        MaximumLength: size,
        Buffer: name.as_mut_ptr(),
    };
    // OBJ_CASE_INSENSITIVE | OBJ_DONT_REPARSE. Resolve beneath the open root in one kernel call.
    let attributes = OBJECT_ATTRIBUTES {
        Length: std::mem::size_of::<OBJECT_ATTRIBUTES>() as _,
        RootDirectory: root.as_raw_handle(),
        ObjectName: &unicode,
        Attributes: 0x40 | 0x1000,
        ..Default::default()
    };
    let mut handle = std::ptr::null_mut();
    let mut status = Default::default();
    let access = FILE_GENERIC_READ
        | if delete { DELETE } else { 0 }
        | if writable { FILE_GENERIC_WRITE } else { 0 };
    let disposition = if exclusive {
        FILE_CREATE
    } else if create {
        FILE_OPEN_IF
    } else {
        FILE_OPEN
    };
    // All pointers stay live through the synchronous call. File takes ownership only on success.
    let result = unsafe {
        NtCreateFile(
            &mut handle,
            access,
            &attributes,
            &mut status,
            std::ptr::null(),
            FILE_ATTRIBUTE_NORMAL,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            disposition,
            FILE_SYNCHRONOUS_IO_NONALERT,
            std::ptr::null(),
            0,
        )
    };
    if result < 0 {
        return Err(std::io::Error::from_raw_os_error(unsafe {
            windows_sys::Win32::Foundation::RtlNtStatusToDosError(result)
        } as i32)
        .into());
    }
    let file = unsafe { File::from_raw_handle(handle) };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    if unsafe { GetFileInformationByHandle(handle, &mut info) } == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || (file.metadata()?.is_file() && info.nNumberOfLinks != 1)
    {
        return Err("Rejected linked file".into());
    }
    Ok(file)
}

pub fn browser() -> Option<PathBuf> {
    ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"]
        .iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .flat_map(|base| {
            [
                "Microsoft/Edge/Application/msedge.exe",
                "Google/Chrome/Application/chrome.exe",
                "Chromium/Application/chrome.exe",
            ]
            .map(|app| base.join(app))
        })
        .find(|p| p.is_absolute() && p.is_file())
}
pub fn browser_env(cmd: &mut tokio::process::Command) {
    for key in [
        "SystemRoot",
        "WINDIR",
        "TEMP",
        "TMP",
        "USERPROFILE",
        "LOCALAPPDATA",
        "APPDATA",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramData",
    ] {
        if let Some(v) = std::env::var_os(key) {
            cmd.env(key, v);
        }
    }
    cmd.env_remove("PATH");
}

fn credential_name(scope: &str) -> Vec<u16> {
    format!("Qyroq/{}", crate::persistence::digest(scope.as_bytes()))
        .encode_utf16()
        .chain([0])
        .collect()
}
pub fn save(scope: &str, secret: &str) -> Result<()> {
    use windows_sys::Win32::Security::Credentials::*;
    let mut target = credential_name(scope);
    let mut bytes = secret.trim().as_bytes().to_vec();
    if bytes.is_empty() || bytes.len() > CRED_MAX_CREDENTIAL_BLOB_SIZE as usize {
        return Err("Invalid credential length for Windows Credential Manager".into());
    }
    let credential = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: target.as_mut_ptr(),
        CredentialBlobSize: bytes.len() as u32,
        CredentialBlob: bytes.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };
    // Credential Manager copies the blob and target before returning.
    if unsafe { CredWriteW(&credential, 0) } == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}
pub fn load(scope: &str) -> Result<String> {
    use windows_sys::Win32::Security::Credentials::*;
    let mut entry = std::ptr::null_mut();
    // Read only this application's named credential. Copy before releasing the OS buffer.
    unsafe {
        if CredReadW(
            credential_name(scope).as_ptr(),
            CRED_TYPE_GENERIC,
            0,
            &mut entry,
        ) == 0
        {
            return Err("Save your key in Qyroq first.".into());
        }
        let bytes = if (*entry).CredentialBlob.is_null() {
            Vec::new()
        } else {
            std::slice::from_raw_parts(
                (*entry).CredentialBlob,
                (*entry).CredentialBlobSize as usize,
            )
            .to_vec()
        };
        CredFree(entry.cast());
        if bytes.is_empty() {
            return Err("Empty credential".into());
        }
        String::from_utf8(bytes).map_err(|_| "Invalid credential encoding".into())
    }
}
pub fn identity(pid: u32) -> Option<String> {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, FILETIME},
        System::Threading::*,
    };
    let [mut created, mut exit, mut kernel, mut user] = [FILETIME::default(); 4];
    // The creation timestamp distinguishes processes when a PID has been reused.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let ok = GetProcessTimes(h, &mut created, &mut exit, &mut kernel, &mut user);
        CloseHandle(h);
        (ok != 0 && exit.dwLowDateTime == 0 && exit.dwHighDateTime == 0)
            .then(|| format!("{pid}:{}:{}", created.dwHighDateTime, created.dwLowDateTime))
    }
}
pub fn system(name: &str) -> Result<PathBuf> {
    let path = PathBuf::from(std::env::var_os("SystemRoot").ok_or("Missing SystemRoot")?)
        .join("System32")
        .join(name);
    if !path.is_absolute() || !path.is_file() {
        return Err(format!("Windows component missing: {name}").into());
    }
    Ok(path)
}

// Apply a private inheritable DACL before creating the dedicated OpenSSH identity.
pub fn private_directory(dir: &Path) -> Result<()> {
    use std::os::windows::{fs::MetadataExt, process::CommandExt};
    if dir.symlink_metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err("Invalid key directory".into());
    }
    let status=std::process::Command::new(system("WindowsPowerShell/v1.0/powershell.exe")?)
 .creation_flags(0x08000000).env("QYROQ_KEY_DIR",dir).args(["-NoProfile","-NonInteractive","-Command",r#"
$ErrorActionPreference = 'Stop'
$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User
$acl = [Security.AccessControl.DirectorySecurity]::new()
$acl.SetAccessRuleProtection($true,$false)
$acl.SetOwner($sid)
$acl.AddAccessRule([Security.AccessControl.FileSystemAccessRule]::new($sid,'FullControl','ContainerInherit,ObjectInherit','None','Allow'))
Set-Acl -LiteralPath $env:QYROQ_KEY_DIR -AclObject $acl
"#]).status()?;
    if !status.success() {
        return Err("Cannot secure OpenSSH directory".into());
    }
    Ok(())
}

// Delete through the exact handle checked by the checkpoint digest, never by path.
pub fn remove_checked(file: &File) -> Result<()> {
    let info = FILE_DISPOSITION_INFO { DeleteFile: true };
    let ok = unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfo,
            (&info as *const FILE_DISPOSITION_INFO).cast(),
            std::mem::size_of_val(&info) as u32,
        )
    };
    if ok == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

pub fn manage(child: &tokio::process::Child) -> Result<std::os::windows::io::OwnedHandle> {
    use std::os::windows::io::OwnedHandle;
    use windows_sys::Win32::System::JobObjects::*;
    let process = child.raw_handle().ok_or("Process handle unavailable")?;
    // A non-inheritable job handle is held for the lifetime of the managed process.
    unsafe {
        let raw = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if raw.is_null() {
            return Err(std::io::Error::last_os_error().into());
        }
        let job = OwnedHandle::from_raw_handle(raw);
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(
            raw,
            JobObjectExtendedLimitInformation,
            (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of_val(&info) as u32,
        ) == 0
            || AssignProcessToJobObject(raw, process) == 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(job)
    }
}
