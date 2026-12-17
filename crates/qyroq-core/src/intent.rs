// Only high-confidence conversational turns bypass the normal agent loop.
// Ambiguous follow-ups retain context and the existing permission checks.
pub fn chat_only(prompt: &str) -> bool {
    let lower = prompt.trim().to_lowercase();
    let lower = lower.as_str();
    let lower = lower
        .strip_prefix("oke")
        .or_else(|| lower.strip_prefix("ok"))
        .filter(|s| s.starts_with([' ', ',', '.', '!', ':', '\n']))
        .map(|s| s.trim_start_matches([' ', ',', '.', '!', ':', '\n']))
        .filter(|s| !s.is_empty())
        .unwrap_or(lower);
    if lower.starts_with("/chat ")
        || lower.starts_with("chat only:")
        || lower.starts_with("hanya chat:")
    {
        return true;
    }
    if lower.starts_with('/') || lower.contains("<attached-file") {
        return false;
    }
    let words: Vec<_> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect();
    let mut rest = words.as_slice();
    while matches!(
        rest.first(),
        Some(&("halo" | "hallo" | "hello" | "hey" | "hai" | "hi" | "qyroq" | "kak" | "bro"))
    ) {
        rest = &rest[1..];
    }
    let text = rest.join(" ");
    if !words.is_empty()
        && matches!(
            text.as_str(),
            "" | "ok"
                | "oke"
                | "ok siap"
                | "oke siap"
                | "siap"
                | "baik"
                | "iya saya udah tau"
                | "iya saya sudah tahu"
                | "saya sudah tahu"
                | "sudah paham"
                | "mengerti"
                | "got it"
                | "understood"
                | "ok thanks"
                | "apa kabar"
                | "apa kabarmu"
                | "siapa kamu"
                | "kamu siapa"
                | "terima kasih"
                | "makasih"
                | "thanks"
                | "thank you"
                | "how are you"
                | "who are you"
                | "selamat pagi"
                | "selamat malam"
                | "good morning"
                | "apa yang bisa kamu lakukan"
                | "what can you do"
        )
    {
        return true;
    }
    if text.starts_with("jangan jalankan ") || text.starts_with("do not execute ") {
        return true;
    }
    if rest.iter().any(|w| {
        matches!(
            *w,
            "lalu"
                | "kemudian"
                | "sekalian"
                | "tolong"
                | "please"
                | "then"
                | "sekarang"
                | "today"
                | "terbaru"
                | "latest"
                | "current"
                | "live"
                | "terkini"
                | "now"
        )
    }) || text.contains("hari ini")
        || text.contains("saat ini")
    {
        return false;
    }
    let how = [
        "cara ",
        "bagaimana cara ",
        "bagaimana caranya ",
        "gimana cara ",
        "how to ",
        "how do i ",
        "how can i ",
    ]
    .iter()
    .any(|p| text.starts_with(p));
    if how {
        return !rest.iter().any(|w| matches!(*w, "dan" | "and"))
            && !lower.trim_end_matches('?').contains([';', '\n', '?']);
    }
    [
        "siapa saya ",
        "apa itu ",
        "apa arti ",
        "apa bedanya ",
        "what is ",
        "what are ",
        "what does ",
        "jelaskan konsep ",
        "menurut kamu ",
        "ceritakan lelucon ",
        "tell me a joke",
        "saya ingin ngobrol",
        "aku mau curhat",
    ]
    .iter()
    .any(|p| text.starts_with(p))
        && !rest.iter().any(|w| {
            matches!(
                *w,
                "buka"
                    | "open"
                    | "buat"
                    | "buatkan"
                    | "kirim"
                    | "send"
                    | "run"
                    | "jalankan"
                    | "cari"
                    | "search"
                    | "cek"
                    | "check"
                    | "read"
                    | "baca"
                    | "save"
                    | "simpan"
                    | "create"
                    | "write"
                    | "generate"
                    | "fix"
                    | "perbaiki"
                    | "hapus"
                    | "delete"
                    | "my"
                    | "workspace"
            )
        })
}

#[test]
fn routes_by_intent() {
    for t in [
        "ok cari info tentang eth dan buatkan pdf",
        "oke, buka firefox masuk ke x lalu cari airdrop terbaru",
    ] {
        assert!(!chat_only(t));
    }
    for prompt in [
        "ok siap",
        "iya saya udah tau",
        "siapa saya,warna dan makan kesukaan saya apa",
        "hallo",
        "Hai Qyroq, apa kabar?",
        "Apa itu Bitcoin?",
        "Bagaimana cara buka Telegram?",
        "How do I create a PDF?",
        "What is a browser?",
        "/chat buat contoh perintah",
    ] {
        assert!(chat_only(prompt), "{prompt}");
    }
    for prompt in [
        "Halo, buka Telegram",
        "buatkan PDF",
        "Apa itu BTC lalu buat PDF",
        "bagaimana cara buka Telegram? buka sekarang",
        "What is the latest BTC price?",
        "Hi, open Chrome",
        "lanjutkan",
        "/team halo",
    ] {
        assert!(!chat_only(prompt), "{prompt}");
    }
}
