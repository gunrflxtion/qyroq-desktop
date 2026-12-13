# Arsitektur native v0.3

```text
Iced + winit (native window/events)
  ├── Taffy: 220/52 px rail, flexible canvas, 260/0 px inspector
  ├── wgpu: GPU surfaces, glass RGBA, SVG atlas, Markdown/code
  ├── cosmic-text: shaping/font fallback
  ├── ThemeMode + dark-light subscription
  ├── SQLite: saved sessions/profiles/theme/sidebar state
  └── temporary worker + Tokio current-thread
       ├── provider streaming / model discovery
       └── agent JSON loop / planner + reviewer / executor
            ├── native filesystem + host process execution
            ├── Git
            └── Chrome/Chromium CDP
```

Satu UI native; source GTK dan stylesheet dihapus. Tidak ada renderer HTML/DOM.
Layout tiga kolom dihitung Taffy saat ukuran berubah. Iced mengatur widget di
masing-masing panel. Window transparan, dekorasi custom 36 px, radius 12 px dan
hairline 1 px. Warna berada di ThemeTokens; token berganti mengikuti ThemeMode.

Iced/winit mengirim permintaan blur ke kompositor yang mendukungnya. Jalur X11
memasang _KDE_NET_WM_BLUR_BEHIND_REGION. Ini permintaan kompositor, bukan jaminan
blur pada Cinnamon/Mutter/Xvfb. Tidak ada pengambilan wallpaper diam untuk
meniru backdrop. Hook cfg macOS/Windows terpisah; belum diuji lintas platform.

Tidak ada timer UI pekerjaan saat idle. Tick 30 ms hanya aktif selama agent/chat
berjalan; delta dibaca berkelompok. Worker membuka koneksi SQLite sendiri.
Menutup jendela saat sibuk membatalkan worker dahulu. UI beroperasi pada sesi
terakhir dan memulihkan jurnal interrupted tanpa menjalankan ulang tindakan.

Context full_access mengarahkan alat berkas/terminal/Git ke akun host tanpa
Bubblewrap. AccessMode terpisah mengatur eksekusi: Full langsung, Ask menunggu
oneshot Allow Once/Deny dari GUI, ReadOnly menolak alat di luar daftar pembacaan
sebelum eksekusi. Pilihan tersimpan dan tidak dapat diubah selama run berjalan. Ukuran I/O,
batas langkah/token/waktu tetap menjaga pekerjaan terkendali. Biaya bukan
pengaturan v1; ledger lokal tetap menghitung token tanpa meminta tarif cloud.
Full Access tidak menambahkan hak administrator. browser CDP tetap memakai profil
sementara dengan sandbox bawaan browser; ini bukan sandbox akses agent.

Modul automation/MCP/LSP/checkpoint versi sebelumnya tetap untuk Phase 2 dan
kompatibilitas runner headless lama. Jalur itu tetap tersandbox secara eksplisit;
tidak ada pilihan mode sandbox di UI v1. Penyimpanan tetap skema 3.

Profil provider tersimpan sebagai native:profiles (JSON tanpa kunci) dengan ID
stabil, jenis, endpoint, model dan daftar model. Native:profile menyimpan ID aktif.
Migrasi mengimpor konfigurasi per jenis lama satu kali. Edit mempertahankan ID;
Add Provider membuat ID baru. Model popup membawa ID profil agar endpoint dengan
jenis/model sama tetap dapat dipilih secara terpisah. Secret Service tetap scoped
per endpoint; profil dengan endpoint sama berbagi credential.

Panel kanan hanya tiga peluncur: Review (Git diff), Terminal (shell command runner
asinkron, timeout 30 detik, output 64 KiB), dan Open File (dialog native, UTF-8
maksimum 256 KiB). Dialog menahan klik agar tidak menembus ke kontrol chat.
