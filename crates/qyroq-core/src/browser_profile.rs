//! User-selected exports only. Site origins and extension IDs never enter chat context.
use crate::{
    Result,
    integrations::{Browser, BrowserSession},
    store::Store,
};
use serde::{Deserialize, Serialize};
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
#[cfg(windows)]
use std::os::windows::fs::OpenOptionsExt;
use std::{collections::BTreeSet, io::Read, path::Path};

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
pub struct Data {
    pub sites: BTreeSet<String>,
    pub extensions: BTreeSet<String>,
}
#[derive(Deserialize)]
struct Export {
    #[serde(default, rename = "Browser History", alias = "history")]
    history: Vec<Visit>,
    #[serde(default, alias = "Extensions")]
    extensions: Vec<Extension>,
}
#[derive(Deserialize)]
struct Visit {
    url: String,
}
#[derive(Deserialize)]
struct Extension {
    id: String,
}

impl Data {
    pub fn read(path: &Path) -> Result<Self> {
        const MAX: u64 = 8 * 1024 * 1024;
        let file = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(crate::OPEN_FLAGS)
            .open(path)?;
        let meta = file.metadata()?;
        if !meta.is_file() || meta.len() > MAX {
            return Err("Choose a regular JSON file up to 8 MiB.".into());
        }
        let mut bytes = vec![];
        file.take(MAX + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX {
            return Err("Export exceeds 8 MiB.".into());
        }
        Self::parse(&bytes)
    }
    fn parse(bytes: &[u8]) -> Result<Self> {
        let export: Export = serde_json::from_slice(bytes)
            .map_err(|_| "Invalid browser history or extension JSON.")?;
        let mut data = Self::default();
        for item in export.history {
            if let Ok(url) = Browser::web_url(&item.url) {
                data.sites.insert(url.origin().ascii_serialization());
                if data.sites.len() > 512 {
                    return Err("Select up to 512 distinct sites.".into());
                }
            }
        }
        for item in export.extensions {
            if item.id.len() != 32 || !item.id.bytes().all(|b| matches!(b, b'a'..=b'p')) {
                return Err("Invalid Chromium extension ID.".into());
            }
            data.extensions.insert(item.id);
            if data.extensions.len() > 128 {
                return Err("Select up to 128 extensions.".into());
            }
        }
        if data.sites.is_empty() && data.extensions.is_empty() {
            return Err("No eligible sites or extensions.".into());
        }
        Ok(data)
    }
    pub fn summary(&self) -> String {
        format!(
            "{} sites · {} extension IDs",
            self.sites.len(),
            self.extensions.len()
        )
    }
    pub fn load(store: &Store, id: i64) -> Result<Self> {
        Ok(serde_json::from_str(&store.setting(
            &format!("browser:data:{id}"),
            r#"{"sites":[],"extensions":[]}"#,
        )?)?)
    }
    pub fn save(&self, store: &Store, id: i64) -> Result<()> {
        store.set_setting(&format!("browser:data:{id}"), &serde_json::to_string(self)?)
    }
}
pub fn selection(store: &Store, id: i64) -> Result<BrowserSession> {
    let value = store.setting(&format!("browser:selection:{id}"), "")?;
    Ok(match value.as_str() {
        "chrome" => BrowserSession::Chrome,
        "chromium" => BrowserSession::Chromium,
        "edge" => BrowserSession::Edge,
        "persistent" => BrowserSession::Persistent(u128::from_str_radix(
            &store.setting(&format!("browser:key:{id}"), "")?,
            16,
        )?),
        _ => value
            .parse::<u16>()
            .ok()
            .filter(|port| *port >= 1024)
            .map(BrowserSession::Firefox)
            .unwrap_or_default(),
    })
}

pub fn local_id(store: &Store, id: i64) -> Result<u128> {
    let key = format!("browser:key:{id}");
    let mut value = store.setting(&key, "")?;
    if value.is_empty() {
        value = store
            .0
            .query_row("SELECT hex(randomblob(16))", [], |r| r.get(0))?;
        store.set_setting(&key, &value)?;
    }
    Ok(u128::from_str_radix(&value, 16)?)
}
pub(crate) fn directory(key: u128) -> Result<std::path::PathBuf> {
    Ok(crate::store::data_path()?.with_file_name(format!("chromium-{key:032x}")))
}
pub fn clear_local(store: &Store, id: i64) -> Result<()> {
    let key = store.setting(&format!("browser:key:{id}"), "")?;
    if !key.is_empty() {
        let dir = directory(u128::from_str_radix(&key, 16)?)?;
        if dir.try_exists()? {
            let guard = lock_profile(&dir)?;
            std::fs::remove_dir_all(dir)?;
            drop(guard);
        }
    }
    store.0.execute(
        "DELETE FROM settings WHERE key IN (?1,?2,?3)",
        rusqlite::params![
            format!("browser:key:{id}"),
            format!("browser:selection:{id}"),
            format!("browser:data:{id}")
        ],
    )?;
    Ok(())
}
#[cfg(windows)]
pub(crate) fn lock_profile(dir: &Path) -> Result<std::fs::File> {
    use std::os::windows::fs::MetadataExt;
    let m = dir.symlink_metadata()?;
    if !m.is_dir() || m.file_attributes() & 0x400 != 0 {
        return Err("Invalid profile directory".into());
    }
    let file = std::fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .custom_flags(crate::OPEN_FLAGS)
        .open(dir.join(".qyroq.lock"))?;
    file.try_lock().map_err(|_| "Profile already in use")?;
    Ok(file)
}
#[cfg(unix)]
pub(crate) fn lock_profile(dir: &Path) -> Result<std::fs::File> {
    use std::os::unix::fs::MetadataExt;
    let m = dir.symlink_metadata()?;
    if !m.is_dir() || m.mode() & 0o077 != 0 || m.uid() != unsafe { libc::geteuid() } {
        return Err("Unsafe Chromium profile directory".into());
    }
    let file = std::fs::File::open(dir)?;
    file.try_lock()
        .map_err(|_| "Profile in use. Close the Browser tab or wait for its task.")?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_export_fields_never_persist() -> Result<()> {
        let data=Data::parse(br#"{"Browser History":[{"url":"http://localhost:8000/private?x=secret#hash"},{"url":"http://localhost:8000/again"},{"url":"https://user:password@example.org"},{"url":"file:///private"}],"extensions":[{"id":"abcdefghijklmnopabcdefghijklmnop","data":"secret"}],"cookies":["secret"]}"#)?;
        assert_eq!(data.sites, BTreeSet::from(["http://localhost:8000".into()]));
        assert_eq!(data.extensions.len(), 1);
        assert!(!serde_json::to_string(&data)?.contains("secret"));
        assert!(Data::parse(br#"{"extensions":[{"id":"bad"}]}"#).is_err());
        assert!(Data::parse(br#"{"cookies":["secret"]}"#).is_err());
        Ok(())
    }
    #[test]
    fn history_is_local_to_one_agent() -> Result<()> {
        let root = std::env::temp_dir().join(format!("qyroq-export-{}", std::process::id()));
        let path = root.join("test.db");
        let store = Store::open(&path)?;
        let id = store.create_session()?;
        let other = store.create_session()?;
        let key = local_id(&store, id)?;
        store.set_setting(&format!("browser:selection:{id}"), "persistent")?;
        assert_eq!(selection(&store, other)?, BrowserSession::Temporary);
        let data = Data::parse(br#"{"history":[{"url":"https://example.org"}]}"#)?;
        data.save(&store, id)?;
        drop(store);
        let store = Store::open(&path)?;
        assert_eq!(selection(&store, id)?, BrowserSession::Persistent(key));
        assert_eq!(Data::load(&store, id)?.sites, data.sites);
        assert!(Data::load(&store, other)?.sites.is_empty());
        assert!(store.delete_session(id).is_err());
        clear_local(&store, id)?;
        store.delete_session(id)?;
        assert!(Data::load(&store, id)?.sites.is_empty());
        drop(store);
        std::fs::remove_dir_all(root)?;
        Ok(())
    }
}
