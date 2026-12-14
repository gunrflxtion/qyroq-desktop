pub mod agent;
pub mod automation;
pub mod checkpoints;
pub mod cloud_sync;
pub mod desktop;
pub mod engine;
pub mod hybrid;
pub mod integrations;
mod native_tools;
mod persistence;
pub mod plugins;
pub mod provider;
pub mod red_team;
pub mod sandbox;
pub mod store;
pub mod tools;

pub type Error = Box<dyn std::error::Error + Send + Sync>;
pub type Result<T> = std::result::Result<T, Error>;

pub fn release_idle_memory() {
    #[cfg(target_env = "gnu")]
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
