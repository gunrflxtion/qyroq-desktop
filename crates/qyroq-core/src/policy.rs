//! Tiered authorization untuk aksi agent (port dari prototipe `qyroq-obs`
//! karya Claude, dipetakan ke nama tool Qyroq).
//!
//! Masalah yang diatasi: setiap aksi desktop hari ini memunculkan dialog
//! persetujuan, jadi agent tidak bisa berjalan sendiri. Policy ini mengganti
//! persetujuan per aksi dengan tingkatan risiko yang ditegakkan di kode,
//! bukan di prompt:
//! - Tier 0 (observe): baca saja, gratis tanpa dialog.
//! - Tier 1 (reversible): buka/tutup aplikasi, ketik, tekan tombol berlabel
//!   aman. Otomatis, tanpa dialog.
//! - Tier 2 (irreversible): kirim/post/tekan tombol berlabel lain. Disetujui
//!   sekali per kelas di awal run (kuota 3 pakai), lalu otomatis sampai kuota
//!   habis. Model tidak pernah menyetujui dirinya sendiri.
//!
//! Yang TIDAK diubah Policy: semua tool di luar tabel klasifikasi (file.write,
//! terminal.run, browser.navigate, browser.click, skill.learn, dan lain-lain)
//! tetap memakai dialog persetujuan yang sudah ada. Tool yang tidak dikenal
//! juga jatuh ke dialog (fail-safe). Penolakan user sebelumnya tetap menang:
//! pemeriksaan replay-denied di `perform()` berjalan sebelum Policy dipanggil.
//!
//! Dua batas Claude yang sengaja TIDAK dipakai di sini:
//! - Allowlist aplikasi: Qyroq sudah membatasi aplikasi lewat
//!   TaskApproval::Desktop + preview target, jadi Policy tidak menambah
//!   allowlist sendiri.
//! - Budget langkah: Qyroq menghapus step cap (ff2703e); Policy memakai
//!   `u32::MAX` supaya tidak menghidupkannya lagi. Batas run tetap dipegang
//!   token/time budget yang sudah ada; deadline Policy diisi dari
//!   `Options::timeout_secs` saat run dimulai.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::tools::Call;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    T0Observe,
    T1Reversible,
    T2Irreversible,
}

#[derive(Debug, Clone)]
pub enum ActionReq {
    Observe,
    Open { app: String },
    Type { app: String },
    Submit { app: String, label: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    Allow,
    /// Kelas aksi Tier 2 belum disetujui. UI meminta persetujuan sekali untuk kelas ini.
    Pause {
        class: String,
    },
    Deny(String),
    Stop(&'static str),
}

/// Label yang dianggap reversibel. Default untuk label lain adalah Tier 2 (fail-safe).
const SAFE_LABELS: &[&str] = &[
    "next", "lanjut", "back", "kembali", "cancel", "batal", "close", "tutup",
];

/// Kuota pemakaian tiap kali satu kelas Tier 2 disetujui.
pub const GRANT_USES: u32 = 3;

pub fn tier_of(req: &ActionReq) -> Tier {
    match req {
        ActionReq::Observe => Tier::T0Observe,
        ActionReq::Open { .. } | ActionReq::Type { .. } => Tier::T1Reversible,
        ActionReq::Submit { label, .. } => {
            if SAFE_LABELS.contains(&label.trim().to_lowercase().as_str()) {
                Tier::T1Reversible
            } else {
                Tier::T2Irreversible
            }
        }
    }
}

fn class_of(req: &ActionReq) -> Option<String> {
    match req {
        ActionReq::Submit { app, label } => Some(format!(
            "submit:{}:{}",
            app.trim().to_lowercase(),
            label.trim().to_lowercase()
        )),
        _ => None,
    }
}

fn app_of(call: &Call, target: &Value) -> String {
    // Preview target membawa "application"; argumen membawa "app".
    target
        .get("application")
        .and_then(Value::as_str)
        .or_else(|| call.arguments.get("app").and_then(Value::as_str))
        .unwrap_or_default()
        .to_string()
}

fn label_of(call: &Call, target: &Value) -> String {
    // desktop.press: label adalah tombol yang ditekan ("press:enter").
    if call.name == "desktop.press" {
        let key = call
            .arguments
            .get("key")
            .and_then(Value::as_str)
            .unwrap_or_default();
        return format!("press:{key}");
    }
    // desktop.activate / desktop.click: nama elemen dari preview target.
    target
        .get("element")
        .and_then(Value::as_str)
        .or_else(|| target.get("name").and_then(Value::as_str))
        .unwrap_or_default()
        .to_string()
}

fn is_observe(name: &str, call: &Call) -> bool {
    if crate::tools::read_only(name) {
        return true;
    }
    match name {
        // Baca desktop (teks saja, tanpa screenshot).
        "desktop.apps" | "desktop.inspect" | "desktop.read" | "desktop.search" => true,
        // desktop.scan mengirim screenshot hanya bila vision=true.
        "desktop.scan" => call.arguments.get("vision") != Some(&Value::Bool(true)),
        "browser.text" | "browser.network" | "browser.wait" | "browser.fields"
        | "browser.screenshot" => true,
        _ => false,
    }
}

/// Petakan satu tool call Qyroq ke permintaan aksi Policy.
/// `None` berarti Policy tidak mengklasifikasikan tool ini: dialog
/// persetujuan yang sudah ada tetap dipakai.
pub fn classify(call: &Call, target: &Value) -> Option<ActionReq> {
    let name = call.name.as_str();
    if is_observe(name, call) {
        return Some(ActionReq::Observe);
    }
    match name {
        "desktop.open" | "desktop.close" => Some(ActionReq::Open {
            app: app_of(call, target),
        }),
        "desktop.input" | "desktop.key" | "desktop.type" | "browser.type" => {
            Some(ActionReq::Type {
                app: app_of(call, target),
            })
        }
        "desktop.press" | "desktop.activate" | "desktop.click" => Some(ActionReq::Submit {
            app: app_of(call, target),
            label: label_of(call, target),
        }),
        _ => None,
    }
}

/// Semua keputusan diambil di kode. Model hanya mengusulkan aksi.
pub struct Policy {
    quotas: HashMap<String, u32>,
    steps: u32,
    max_steps: u32,
    deadline: Option<Instant>,
    killed: Arc<AtomicBool>,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            quotas: HashMap::new(),
            steps: 0,
            // Tanpa step cap: batas run dipegang token/time budget yang ada.
            max_steps: u32::MAX,
            deadline: None,
            killed: Arc::new(AtomicBool::new(false)),
        }
    }
}

impl Policy {
    pub fn new(max_steps: u32, timeout: Duration) -> Self {
        Self {
            quotas: HashMap::new(),
            steps: 0,
            max_steps,
            deadline: Some(Instant::now() + timeout),
            killed: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Dipanggil saat run dimulai: tenggat dari `Options::timeout_secs`.
    pub fn set_deadline(&mut self, timeout: Duration) {
        self.deadline = Some(Instant::now() + timeout);
    }

    /// Dipanggil UI setelah pengguna menyetujui satu kelas Tier 2.
    pub fn grant(&mut self, class: &str, uses: u32) {
        *self.quotas.entry(class.to_string()).or_insert(0) += uses;
    }

    /// Simpan handle ini di UI. Menyetel `true` menghentikan run di langkah berikutnya.
    pub fn kill_switch(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.killed)
    }

    pub fn authorize(&mut self, req: &ActionReq) -> Decision {
        if self.killed.load(Ordering::SeqCst) {
            return Decision::Stop("kill switch aktif");
        }
        if self.steps >= self.max_steps {
            return Decision::Stop("budget langkah habis");
        }
        if let Some(deadline) = self.deadline
            && Instant::now() >= deadline
        {
            return Decision::Stop("budget waktu habis");
        }
        match tier_of(req) {
            Tier::T0Observe | Tier::T1Reversible => {
                self.steps += 1;
                Decision::Allow
            }
            Tier::T2Irreversible => {
                let class = class_of(req).unwrap_or_default();
                match self.quotas.get_mut(&class) {
                    Some(q) if *q > 0 => {
                        *q -= 1;
                        self.steps += 1;
                        Decision::Allow
                    }
                    _ => Decision::Pause { class },
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn call(name: &str, arguments: Value) -> Call {
        Call {
            name: name.to_string(),
            arguments,
        }
    }

    fn pol() -> Policy {
        Policy::new(10, Duration::from_secs(60))
    }

    #[test]
    fn observe_is_allowed() {
        assert_eq!(pol().authorize(&ActionReq::Observe), Decision::Allow);
    }

    #[test]
    fn safe_label_is_tier1_without_grant() {
        let r = ActionReq::Submit {
            app: "Thunderbird".into(),
            label: "Next".into(),
        };
        assert_eq!(tier_of(&r), Tier::T1Reversible);
        assert_eq!(pol().authorize(&r), Decision::Allow);
    }

    #[test]
    fn irreversible_pauses_until_granted_then_quota_runs_out() {
        let mut p = pol();
        let r = ActionReq::Submit {
            app: "Thunderbird".into(),
            label: "Kirim".into(),
        };
        assert!(matches!(p.authorize(&r), Decision::Pause { .. }));
        p.grant("submit:thunderbird:kirim", 2);
        assert_eq!(p.authorize(&r), Decision::Allow);
        assert_eq!(p.authorize(&r), Decision::Allow);
        assert!(matches!(p.authorize(&r), Decision::Pause { .. }));
    }

    #[test]
    fn step_budget_stops_run() {
        let mut p = Policy::new(1, Duration::from_secs(60));
        assert_eq!(p.authorize(&ActionReq::Observe), Decision::Allow);
        assert_eq!(
            p.authorize(&ActionReq::Observe),
            Decision::Stop("budget langkah habis")
        );
    }

    #[test]
    fn kill_switch_stops_immediately() {
        let mut p = pol();
        p.kill_switch().store(true, Ordering::SeqCst);
        assert_eq!(
            p.authorize(&ActionReq::Observe),
            Decision::Stop("kill switch aktif")
        );
    }

    #[test]
    fn classify_reads_are_observe() {
        for name in [
            "desktop.inspect",
            "desktop.read",
            "desktop.scan",
            "browser.text",
            "file.read",
        ] {
            let c = classify(&call(name, json!({})), &Value::Null);
            assert!(matches!(c, Some(ActionReq::Observe)), "{name}");
        }
    }

    #[test]
    fn classify_vision_scan_is_not_observe() {
        let c = classify(&call("desktop.scan", json!({"vision": true})), &Value::Null);
        assert!(c.is_none());
    }

    #[test]
    fn classify_press_uses_key_as_label() {
        let c = classify(
            &call("desktop.press", json!({"key": "Enter"})),
            &json!({"application": "Calculator"}),
        );
        assert!(matches!(
            c,
            Some(ActionReq::Submit { label, .. }) if label == "press:Enter"
        ));
    }

    #[test]
    fn classify_unlisted_tools_fall_through_to_dialog() {
        for name in [
            "file.write",
            "terminal.run",
            "browser.navigate",
            "browser.click",
            "skill.learn",
        ] {
            assert!(
                classify(&call(name, json!({})), &Value::Null).is_none(),
                "{name}"
            );
        }
    }
}
