# Qyroq Desktop 0.3.7 — native Rust GPU

Aplikasi agent desktop Linux amd64. UI menggunakan Iced/wgpu, pembentukan teks
cosmic-text, layout panel Taffy dan ikon SVG. Tidak ada GTK, WebView, Electron,
HTML/CSS atau JavaScript untuk antarmuka.

## Jalankan

```bash
./scripts/build.sh
./scripts/run.sh
```

Settings hanya tiga halaman sesuai blueprint final:

- **General**: Language, English untuk v1.
- **Appearance**: System (default), Light, Dark; perubahan tema OS diikuti.
- **Providers**: Provider, API Key, Base URL, Model, Test Connection, Save.

Test Connection mengambil daftar model dari API; tidak mengirim prompt atau
membeli token generasi. Model dapat diketik untuk provider yang membatasi listing.
OpenAI, Anthropic, Gemini dan OpenAI-compatible didukung. Ollama tersedia sebagai
provider, tanpa halaman pengelolaan model lokal tersendiri. Model tidak dibundel.
Kunci API disimpan melalui Secret Service per provider dan endpoint; env
QYROQ_API_KEY tetap didukung. Kunci tidak disimpan di SQLite.

## Ruang kerja

Sidebar kiri hanya memuat New Chat, Agents, dan Settings. Rail dapat diringkas
menjadi 52 px atau dibuka 220 px. Panel kanan 260 px dapat disembunyikan dan hanya memuat Review, Terminal, Open File.
Tidak ada Recent, judul pembuka, pemilih Chat/Agent/Team, atau baris provider kedua.

Composer mempunyai satu toolbar: lampiran, pilihan akses, project, model, Send.
Kontrol mengikuti referensi ringkas: Full Access 90x24 px, project dan model
110x24 px, Send 44x24 px. Ruang kosong memisahkan project dari model.
Pada jendela sempit lebarnya diperkecil bersama agar tetap satu baris.
Folder dipilih melalui dialog native.
Dropdown model terbuka ke atas; berisi model dari profil provider yang disimpan
serta Reasoning Effort Low/High/Max di bagian bawah. Pilihan model ikut mengganti
provider/endpoint yang sesuai. Settings tetap hanya General, Appearance, Providers.
Session, profil, dan riwayat tetap tersimpan; sesi terakhir dibuka otomatis.

Pilihan akses: Full Access menjalankan alat langsung; Ask Before Edit meminta
Allow Once/Deny sebelum perubahan, terminal, dan browser; Read Only hanya
mengizinkan pembacaan berkas dan status/diff/log Git. Mode diterapkan pada
executor, bukan hanya label. Default tetap Full Access. Hak administrator tidak
ditambahkan. Stop membatalkan pekerjaan/proses terkelola.

Providers memuat form dengan API key selebar field lain, Saved Providers,
Add Provider, dan Edit. Beberapa profil dengan jenis yang sama dan endpoint
berbeda dapat disimpan. Edit memperbarui profil terpilih; dropdown model memakai
semua profil tersimpan. Kunci tetap disimpan di Secret Service per endpoint,
bukan SQLite. Konfigurasi sebelumnya dimigrasikan otomatis.

Review membuka Git diff. Terminal menjalankan perintah shell di workspace dan
menampilkan output; saat ini berupa command runner, bukan terminal PTY interaktif.
Open File memakai dialog native dan membuka teks UTF-8 hingga 256 KiB.

Reasoning Effort diteruskan ke parameter API yang didukung: reasoning_effort pada
OpenAI-compatible/SubQ, thinking/output_config pada Claude, thinkingConfig pada
Gemini, dan think pada Ollama GPT-OSS. Model yang diketahui tidak mendukungnya
menampilkan pilihan nonaktif. Max memakai tingkat tertinggi yang didukung model;
beberapa API hanya menyediakan high. Batas output aplikasi 2048/4096/8192 token,
langkah 4/12/32 dan timeout 120/600/1800 detik tetap berlaku untuk Low/High/Max.

Referensi parameter: [OpenAI](https://developers.openai.com/api/docs/guides/reasoning),
[Claude](https://platform.claude.com/docs/en/build-with-claude/effort),
[Gemini](https://aistudio.google.com/docs/thinking),
[SubQ](https://docs.subq.ai/endpoints/chat-completions-api/).

Alat v1: list/read/search/write/patch berkas, terminal argv, Git status/diff/log,
dan browser Chrome/Chromium melalui CDP. Respons Markdown dan kode dirender native.
Reasoning hanya muncul bila provider benar-benar mengirim blok `<think>`.
View Diff dan Run Integration Tests muncul pada hasil dengan jurnal tindakan;
tidak ada aksi maupun status persetujuan palsu. Perubahan Full Access sudah
langsung diterapkan. Lampiran saat ini berupa UTF-8, maksimum 8 berkas, 16 KiB per
berkas dan 32 KiB pesan total; unggahan gambar belum tersedia.
Alat berkas dibatasi pada berkas biasa sampai 256 KiB. Output terminal/Git
dibatasi 64 KiB; perintah terminal mempunyai timeout 30 detik.

## Hybrid

Aktifkan Hybrid di composer dan pilih Codespaces atau Google Cloud Shell. Tugas
medium dan high merutekan perintah terminal ke cloud. Codespaces menggunakan
checkout repo yang dipilih. Alat berkas dan Git memakai workspace lokal, sehingga
perubahan yang belum dikirim ke repo tidak otomatis tersedia di cloud.

Codespaces menggunakan sesi GitHub CLI atau token di Secret Service dan kunci
SSH khusus aplikasi. Koneksi dimulai ketika ada perintah cloud. Codespace baru
memakai batas idle lima menit.

Google Cloud Shell membutuhkan OAuth client Desktop di menu Hybrid. Untuk
merutekan tugas high ke Cloud Run, jalankan Qyroq dengan
`QYROQ_CLOUD_RUN_JOB=projects/PROJECT/locations/REGION/jobs/JOB`.
Job harus sudah ada, memakai satu kontainer dengan entrypoint yang meneruskan
argumen sebagai argv, dan memiliki proyek yang dibutuhkan di image atau volume.
Akun OAuth perlu izin `run.jobs.runWithOverrides`, membaca operasi Cloud Run,
dan membaca Cloud Logging. Request membatasi eksekusi ke satu task dan 120
detik. Tanpa konfigurasi job, perintah pendek high tetap melalui Cloud Shell.

Linux mencoba Vulkan dahulu dan beralih ke OpenGL bila inisialisasi grafis gagal.
`WGPU_BACKEND` dapat diatur saat meluncurkan aplikasi.

## Glass dan kompositor

Jendela transparan meminta blur native lewat winit (Wayland/macOS), atom blur KDE
pada X11, serta Mica/Acrylic pada Windows. Efek blur bergantung pada dukungan
kompositor. Cinnamon/Xvfb tidak menjamin blur; aplikasi tidak menggantinya dengan
gradien palsu. Linux adalah platform yang dibangun dan diuji di proyek ini;
hook macOS/Windows belum diuji lintas target.

## Build dan paket

Rust >=1.92, driver Vulkan/OpenGL dan SQLite >=3.45. Tidak memerlukan SDK GTK untuk
UI. SDK lokal lama tetap membantu penautan SQLite pada mesin pengembangan ini.
Target paket: Ubuntu 24.04/Mint 22 amd64, glibc >=2.39.

```bash
source scripts/env.sh
cargo check --locked --workspace
cargo test --locked -p qyroq-core
cargo test --locked -p qyroq-desktop
./scripts/package-deb.sh
python3 scripts/smoke-gui.py
./scripts/test-deb.sh
```

Data tetap di $XDG_DATA_HOME/qyroq atau ~/.local/share/qyroq. Skema 3 dan riwayat
versi GTK dipertahankan. Backup migrasi skema 1/2 dibuat sebelum perubahan.
Arsip .deb dan SHA-256 ada di dist. Pengukuran GTK v0.2 tidak berlaku untuk
renderer wgpu; hasil native baru dan batasnya dicatat di docs/VALIDATION.md.

## Phase 2

MCP/LSP, workflow/scheduler, checkpoint/recovery dan pengelolaan memory tidak
menjadi halaman UI v1. Modul core eksperimen dan pengujiannya tetap tersedia;
entrypoint internal --run-workflow dipertahankan untuk kompatibilitas data/unit
lama. Jalur legacy tersebut masih memakai aturan sandbox/grant lamanya, bukan
mode eksekusi yang ditawarkan UI v1. CLI publik menyusul setelah desktop stabil.

[Arsitektur](docs/ARCHITECTURE.md) · [Keamanan](docs/SECURITY.md) ·
[Roadmap](docs/ROADMAP.md) · [Validasi](docs/VALIDATION.md)
