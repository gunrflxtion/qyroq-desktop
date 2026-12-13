# Cakupan desktop v1 / renderer v0.3

- Native Rust Iced/wgpu, Taffy, cosmic-text, SVG; tanpa GTK/WebView.
- Empat keadaan workspace: kedua panel terbuka, kiri ringkas, kanan tertutup,
  kiri ringkas sekaligus kanan tertutup.
- Settings: General (English), Appearance (System/Light/Dark), Providers.
- Provider/API key/endpoint/model/list/test/save; streaming chat dan auto restore.
- Composer satu baris: attachment, Full Access, project, model, Send.
- Popup model menyatukan profil/model dan Reasoning Effort Low/High/Max.
- Agent terhubung ke alat host dan jurnal nyata; pemilih mode Chat/Team tidak ditampilkan.

Phase 2: MCP/LSP, workflow/scheduler, checkpoint/recovery, memory management,
editor/terminal interaktif dan CLI publik. Modul eksperimen sebelumnya disimpan
untuk pengembangan berikutnya; tidak dihadirkan sebagai menu Settings v1.

Validasi model/akun nyata membutuhkan kredensial pengguna. Performa renderer GPU
harus diukur ulang; angka GTK tidak boleh dipakai untuk mengklaim target native.
Linux amd64 diuji dahulu; hook macOS/Windows belum merupakan rilis tervalidasi.
