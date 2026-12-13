pub mod agent;
pub mod automation;
pub mod engine;
pub mod hybrid;
pub mod integrations;
mod native_tools;
mod persistence;
pub mod provider;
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

pub const SYSTEM_PROMPT: &str = "Anda Qyroq, asisten AI desktop. Jawab dalam bahasa Indonesia. \
    Mode Chat hanya percakapan: Anda tidak dapat membaca berkas, menjalankan perintah, \
    mengubah komputer, atau menelusuri web. Jangan mengklaim telah menjalankan tindakan. \
    Berikan rencana yang jelas jika pengguna meminta tindakan.";
