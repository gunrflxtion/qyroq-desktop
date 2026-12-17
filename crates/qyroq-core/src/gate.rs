//! Gate verifikasi tiga keadaan (port dari prototipe `qyroq-obs` karya
//! Claude, diadaptasi ke observasi teks Qyroq).
//!
//! Masalah yang diatasi: gate lama bersifat biner — sekali model tidak
//! menghasilkan bukti verifikasi, run langsung dimatikan ("No result was
//! verified after the click"), padahal hasilnya sudah benar di layar
//! (run 4/7/8/9/10/11). Gate ini membedakan tiga keadaan:
//! - Pass: kriteria terpenuhi di observasi terakhir.
//! - Fail: observasi ada, kriteria tidak terpenuhi. Coba ulang langkah
//!   sekali, lalu berhenti.
//! - Uncertain: belum ada observasi (app masih sibuk / snapshot kosong).
//!   Bukan bukti kegagalan: observasi ulang sampai 3x, baru tanya pengguna.
//!
//! Adaptasi dari prototipe: kriteria di Qyroq bukan simpul AT-SPI, melainkan
//! string `expect` dari milestone plan (`agent.plan`) atau argumen `expect`
//! pada tool baca. Kriteria terpenuhi bila teks observasi terakhir
//! mengandung string itu (case-insensitive). Aturan ba0987d tetap berlaku:
//! observasi lengkap apa pun atas aplikasi yang ditunggu sudah cukup
//! menghapus status pending — gate ini hanya mengatur apa yang terjadi bila
//! observasi itu tidak kunjung datang atau ekspektasi tidak terpenuhi.

/// Kriteria sukses yang ditentukan Planner di awal, dalam bentuk yang bisa diperiksa.
#[derive(Debug, Clone)]
pub enum Criterion {
    /// Teks observasi harus mengandung string ini.
    Present { needle: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Pass {
        evidence: String,
    },
    Fail {
        reason: String,
    },
    /// Belum ada observasi: bukan bukti kegagalan.
    Uncertain {
        reason: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateAction {
    Continue,
    Reobserve,
    Retry,
    AskUser,
    Abort,
}

fn holds(c: &Criterion, text: &str) -> bool {
    match c {
        Criterion::Present { needle } => text.to_lowercase().contains(&needle.to_lowercase()),
    }
}

fn describe(c: &Criterion) -> String {
    match c {
        Criterion::Present { needle } => format!("teks mengandung '{needle}'"),
    }
}

/// Hasil tiga keadaan. Kegagalan dianggap bukti hanya jika observasi sudah
/// ada. Tanpa observasi, hasilnya selalu Uncertain. Tanpa kriteria, hasil
/// juga Uncertain: gate tidak bisa mengonfirmasi apa pun, verifikasi
/// milestone tanpa `expect` tetap menjadi tugas `plan.observe`.
pub fn evaluate(criteria: &[Criterion], observation: Option<&str>) -> Verdict {
    if criteria.is_empty() {
        return Verdict::Uncertain {
            reason: "tidak ada kriteria".into(),
        };
    }
    let Some(text) = observation else {
        return Verdict::Uncertain {
            reason: "belum ada observasi".into(),
        };
    };
    if text.trim().is_empty() {
        return Verdict::Uncertain {
            reason: "observasi kosong".into(),
        };
    }
    let failed: Vec<String> = criteria
        .iter()
        .filter(|c| !holds(c, text))
        .map(describe)
        .collect();
    if failed.is_empty() {
        return Verdict::Pass {
            evidence: format!("{} kriteria terpenuhi", criteria.len()),
        };
    }
    Verdict::Fail {
        reason: failed.join(", "),
    }
}

/// Keputusan gate. Uncertain tidak pernah langsung membunuh run.
pub fn gate(v: &Verdict, failed_checks: u32) -> GateAction {
    match v {
        Verdict::Pass { .. } => GateAction::Continue,
        Verdict::Uncertain { .. } if failed_checks < 3 => GateAction::Reobserve,
        Verdict::Uncertain { .. } => GateAction::AskUser,
        Verdict::Fail { .. } if failed_checks < 2 => GateAction::Retry,
        Verdict::Fail { .. } => GateAction::Abort,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn crit() -> Vec<Criterion> {
        vec![Criterion::Present {
            needle: "35".into(),
        }]
    }

    #[test]
    fn pass_when_criteria_visible() {
        let v = evaluate(&crit(), Some("Hasilnya 35 (23 + 12)"));
        assert!(matches!(v, Verdict::Pass { .. }));
    }

    #[test]
    fn no_observation_is_uncertain_not_fail() {
        assert!(matches!(evaluate(&crit(), None), Verdict::Uncertain { .. }));
        assert!(matches!(
            evaluate(&crit(), Some("   ")),
            Verdict::Uncertain { .. }
        ));
    }

    #[test]
    fn observation_without_criteria_is_fail() {
        let v = evaluate(&crit(), Some("Hasilnya 12 (5 + 7)"));
        assert!(matches!(v, Verdict::Fail { .. }));
    }

    #[test]
    fn no_criteria_is_uncertain_not_pass() {
        assert!(matches!(
            evaluate(&[], Some("Hasilnya 35 (23 + 12)")),
            Verdict::Uncertain { .. }
        ));
    }

    #[test]
    fn gate_table() {
        let unc = Verdict::Uncertain {
            reason: String::new(),
        };
        let fail = Verdict::Fail {
            reason: String::new(),
        };
        assert_eq!(gate(&unc, 1), GateAction::Reobserve);
        assert_eq!(gate(&unc, 2), GateAction::Reobserve);
        assert_eq!(gate(&unc, 3), GateAction::AskUser);
        assert_eq!(gate(&fail, 1), GateAction::Retry);
        assert_eq!(gate(&fail, 2), GateAction::Abort);
    }
}
