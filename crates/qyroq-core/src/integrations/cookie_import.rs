//! Import sign-in cookies from the user's installed browsers into Qyroq's
//! browser, so the agent can use the user's existing sessions.
//!
//! Two sources, each with the approach that fits it:
//! - Firefox: cookies live in plaintext in `cookies.sqlite`, so read them
//!   and set them into the running browser with CDP (`Network.setCookie`)
//!   or BiDi (`storage.setCookie`). Selective by domain.
//! - Chrome: cookie values are encrypted, so do not decrypt them. Instead,
//!   copy the whole `Cookies` file from the live Chrome profile into
//!   Qyroq's dedicated Chrome profile, only when Chrome is not running
//!   (a live copy could be corrupt) and only on first launch. The
//!   encryption key is per-user, so the copied values still decrypt.

use super::Result;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct ImportedCookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
    pub secure: bool,
    pub http_only: bool,
    /// "Strict" | "Lax" | "None", or None when unset.
    pub same_site: Option<String>,
    /// Unix seconds, or None for a session cookie.
    pub expires: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CookieSource {
    Chrome,
    Firefox,
}

impl CookieSource {
    pub fn from_name(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "chrome" | "chromium" | "google-chrome" => Some(Self::Chrome),
            "firefox" | "mozilla" => Some(Self::Firefox),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Chrome => "Chrome",
            Self::Firefox => "Firefox",
        }
    }
}

fn config_home() -> Result<PathBuf> {
    if let Some(value) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        let path = PathBuf::from(value);
        if path.is_absolute() {
            return Ok(path);
        }
    }
    Ok(PathBuf::from(std::env::var_os("HOME").ok_or("HOME is unavailable")?).join(".config"))
}

/// The live Chrome profile directory (`.../google-chrome/Default`).
pub fn chrome_profile_dir() -> Result<PathBuf> {
    let base = std::env::var_os("CHROME_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| config_home().unwrap_or_default().join("google-chrome"));
    Ok(base.join("Default"))
}

/// Whether a Chrome/Chromium process is currently running.
pub fn chrome_running() -> bool {
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return false;
    };
    entries.flatten().any(|entry| {
        std::fs::read_to_string(entry.path().join("comm")).is_ok_and(|name| {
            matches!(
                name.trim(),
                "chrome"
                    | "google-chrome"
                    | "google-chrome-stable"
                    | "chromium"
                    | "chromium-browser"
            )
        })
    })
}

/// Copy the live Chrome `Cookies` file into the dedicated profile, so the
/// dedicated Chrome starts with the user's Chrome sessions. Only safe while
/// Chrome is not running. Returns the number of cookies in the copied file.
pub fn copy_chrome_cookies(dedicated: &Path) -> Result<usize> {
    if chrome_running() {
        return Err(
            "Close Chrome first: its Cookies file cannot be copied safely while Chrome is running."
                .into(),
        );
    }
    let live = chrome_profile_dir()?.join("Cookies");
    if !live.is_file() {
        return Err("No Chrome Cookies file was found to import.".into());
    }
    let target_dir = dedicated.join("Default");
    std::fs::create_dir_all(&target_dir)?;
    let target = target_dir.join("Cookies");
    if target.is_file() {
        return Err(
            "The dedicated Chrome profile already has cookies. Remove them first to re-import."
                .into(),
        );
    }
    std::fs::copy(&live, &target)?;
    let connection = rusqlite::Connection::open(&target)?;
    let count: i64 = connection.query_row("SELECT COUNT(*) FROM cookies", [], |r| r.get(0))?;
    Ok(count.max(0) as usize)
}

/// Find the default Firefox profile directory via `profiles.ini`.
/// Firefox keeps profiles in `~/.mozilla/firefox` on Linux.
pub fn firefox_profile_dir() -> Result<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME").ok_or("HOME is unavailable")?);
    let base = home.join(".mozilla").join("firefox");
    let base = if base.is_dir() {
        base
    } else {
        // Older Firefox used ~/.firefox.
        home.join(".firefox")
    };
    let ini = std::fs::read_to_string(base.join("profiles.ini"))?;
    let mut current_path: Option<String> = None;
    let mut current_default = false;
    let mut default_path: Option<String> = None;
    let mut first_path: Option<String> = None;
    for line in ini.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            if current_default {
                if let Some(path) = current_path.take() {
                    default_path = Some(path);
                }
            } else if let Some(path) = current_path.take() {
                first_path.get_or_insert(path);
            }
            current_default = false;
            current_path = None;
        } else if let Some((key, value)) = line.split_once('=') {
            match key.trim() {
                "Path" => current_path = Some(value.trim().to_owned()),
                "Default" => current_default = value.trim() == "1",
                _ => {}
            }
        }
    }
    if current_default {
        if let Some(path) = current_path {
            default_path = Some(path);
        }
    } else if let Some(path) = current_path {
        first_path.get_or_insert(path);
    }
    let relative = default_path
        .or(first_path)
        .ok_or("No Firefox profile was found.")?;
    let path = PathBuf::from(&relative);
    Ok(if path.is_absolute() {
        path
    } else {
        base.join(path)
    })
}

fn host_matches(host: &str, domains: &[String]) -> bool {
    if domains.is_empty() {
        return true;
    }
    let host = host.trim_start_matches('.');
    domains.iter().any(|domain| {
        let domain = domain.trim().trim_start_matches('.').to_ascii_lowercase();
        host.eq_ignore_ascii_case(&domain)
            || host.to_ascii_lowercase().ends_with(&format!(".{domain}"))
    })
}

/// Read cookies from a Firefox profile's `cookies.sqlite` (plaintext).
/// The database is copied to a temp file first because Firefox may hold it.
/// `domains` filters by host; empty means all sites.
pub fn read_firefox_cookies(profile: &Path, domains: &[String]) -> Result<Vec<ImportedCookie>> {
    let source = profile.join("cookies.sqlite");
    if !source.is_file() {
        return Err("No Firefox cookies.sqlite was found to import.".into());
    }
    let temp = std::env::temp_dir().join(format!(
        "qyroq-cookies-{}-{}.sqlite",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::copy(&source, &temp)?;
    let result = (|| {
        let connection = rusqlite::Connection::open(&temp)?;
        let mut statement = connection.prepare(
            "SELECT name, value, host, path, expiry, isSecure, isHttpOnly, sameSite FROM moz_cookies",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, i64>(5)?,
                row.get::<_, i64>(6)?,
                row.get::<_, i64>(7)?,
            ))
        })?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let mut cookies = Vec::new();
        for row in rows {
            let (name, value, host, path, expiry, secure, http_only, same_site) = row?;
            if name.is_empty() || host.is_empty() {
                continue;
            }
            // Skip expired cookies.
            if expiry > 0 && expiry < now {
                continue;
            }
            if !host_matches(&host, domains) {
                continue;
            }
            // Firefox nsCookie sameSite: 0=None, 1=Lax, 2=Strict, 3=unset.
            let same_site = match same_site {
                0 => Some("None".to_owned()),
                1 => Some("Lax".to_owned()),
                2 => Some("Strict".to_owned()),
                _ => None,
            };
            cookies.push(ImportedCookie {
                name,
                value,
                domain: host.trim_start_matches('.').to_owned(),
                path: if path.is_empty() {
                    "/".to_owned()
                } else {
                    path
                },
                secure: secure != 0,
                http_only: http_only != 0,
                same_site,
                expires: if expiry > 0 { Some(expiry) } else { None },
            });
        }
        Ok::<_, crate::Error>(cookies)
    })();
    let _ = std::fs::remove_file(&temp);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn firefox_profile_and_cookies_round_trip() -> Result<()> {
        let root = std::env::temp_dir().join(format!("qyroq-cookie-import-{}", std::process::id()));
        std::fs::create_dir_all(&root)?;
        let firefox = root.join(".mozilla").join("firefox");
        std::fs::create_dir_all(&firefox)?;
        let profile = firefox.join("abcd.default-release");
        std::fs::create_dir_all(&profile)?;
        std::fs::write(
            firefox.join("profiles.ini"),
            "[Profile0]\nName=default-release\nIsRelative=1\nPath=abcd.default-release\nDefault=1\n",
        )?;
        // Point HOME at the temp root so discovery finds it.
        unsafe {
            std::env::set_var("HOME", &root);
            std::env::remove_var("XDG_DATA_HOME");
        }
        assert_eq!(firefox_profile_dir()?, profile);
        let db = profile.join("cookies.sqlite");
        {
            let connection = rusqlite::Connection::open(&db)?;
            connection.execute_batch(
                "CREATE TABLE moz_cookies (id INTEGER PRIMARY KEY, originAttributes TEXT NOT NULL DEFAULT '', name TEXT, value TEXT, host TEXT, path TEXT, expiry INTEGER, lastAccessed INTEGER, creationTime INTEGER, isSecure INTEGER, isHttpOnly INTEGER, inBrowserElement INTEGER DEFAULT 0, sameSite INTEGER DEFAULT 0, rawSameSite INTEGER DEFAULT 0, schemeMap INTEGER DEFAULT 0);",
            )?;
            connection.execute(
                "INSERT INTO moz_cookies (name, value, host, path, expiry, isSecure, isHttpOnly, sameSite) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                rusqlite::params!["fixture_session", "active", "127.0.0.1", "/", 9_999_999_999i64, 0i64, 1i64, 1i64],
            )?;
            connection.execute(
                "INSERT INTO moz_cookies (name, value, host, path, expiry, isSecure, isHttpOnly, sameSite) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                rusqlite::params!["other", "x", "example.com", "/", 9_999_999_999i64, 0i64, 0i64, 0i64],
            )?;
            connection.execute(
                "INSERT INTO moz_cookies (name, value, host, path, expiry, isSecure, isHttpOnly, sameSite) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                rusqlite::params!["stale", "x", "127.0.0.1", "/", 1i64, 0i64, 0i64, 0i64],
            )?;
        }
        let all = read_firefox_cookies(&profile, &[])?;
        assert_eq!(all.len(), 2, "expired cookie must be skipped");
        let filtered = read_firefox_cookies(&profile, &["127.0.0.1".to_owned()])?;
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].name, "fixture_session");
        assert_eq!(filtered[0].value, "active");
        assert_eq!(filtered[0].same_site.as_deref(), Some("Lax"));
        assert!(filtered[0].http_only);
        std::fs::remove_dir_all(&root)?;
        Ok(())
    }
}
