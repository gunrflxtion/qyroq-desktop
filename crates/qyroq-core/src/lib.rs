pub mod agent;
pub mod agent_files;
pub mod attachments;
pub mod automation;
pub mod browser_profile;
pub mod checkpoints;
pub mod cloud_sync;
#[cfg_attr(windows, path = "windows/desktop.rs")]
pub mod desktop;
mod dsml;
pub mod engine;
pub mod hybrid;
pub mod integrations;
pub mod intent;
mod native_tools;
mod persistence;
mod plan;
pub mod plugins;
pub mod provider;
pub mod red_team;
mod report;
mod runtime;
pub mod sandbox;
#[cfg_attr(windows, path = "windows/tab.rs")]
pub mod shared_tab;
pub mod skill_import;
pub mod store;
pub mod tools;
#[cfg(windows)]
mod win;

pub type Error = Box<dyn std::error::Error + Send + Sync>;
pub type Result<T> = std::result::Result<T, Error>;

pub fn release_idle_memory() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    unsafe {
        libc::malloc_trim(0);
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Message {
    pub role: String,
    pub content: String,
}

pub const SYSTEM_PROMPT: &str = "You are Qyroq, a desktop AI assistant. Respond in English. \
    Chat mode supports conversation only. You cannot read files, execute commands, change the computer, \
    or browse the web. Only describe actions you actually performed. If the user requests an action, provide a clear plan.";

#[cfg(unix)]
const OPEN_FLAGS: i32 = libc::O_NONBLOCK | libc::O_NOFOLLOW;
#[cfg(windows)]
const OPEN_FLAGS: u32 = windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
