# Roadmap Qyroq Desktop

## Browser Import — profil Chromium persisten

**Status — sebagian terintegrasi.** Profil Chromium persisten per agen, login manual, pemilihan koneksi browser eksternal, impor JSON terbatas, penghapusan profil dan diagnostik waktu respons localhost sudah tersedia. Profil sementara tetap bawaan. Lihat [petunjuk penggunaan](../README.md#persistent-sign-in-on-linux).

Uji Chromium lokal membuktikan sesi uji tetap aktif setelah proses dimulai ulang dan profil berbeda tetap anonim. Pengujian UI Linux memverifikasi pemilihan profil setelah restart Qyroq. Akun nyata, ekstensi aktif, pemindahan sesi antarprofil, riwayat lengkap, metode HTTP dan verifikasi identitas akun otomatis belum terverifikasi atau belum diterapkan. Tabel berikut tetap menjadi target akhir.

**Tujuan pengguna.** Setelah pengguna memilih profil Chromium eksternal dan menyetujui cakupan impor, coding agent dapat menguji aplikasi lokal dan endpoint terautentikasi yang diizinkan tanpa menyiapkan ulang sesi pada setiap tugas. Qyroq menyediakan profil persisten di dalam aplikasi untuk digunakan lagi setelah restart.

| Cakupan target | Perilaku yang diharapkan |
|---|---|
| Sesi autentikasi dan cookie | Pertahankan akses masuk melalui mekanisme resmi yang diizinkan browser. Agen tidak menerima nilai cookie, token, atau kata sandi. Jika sesi tidak dapat dipindahkan, tawarkan koneksi ke browser asal atau login manual. |
| Riwayat penjelajahan | Pengguna dapat memilih riwayat yang dimigrasikan, meninjau hasil, dan menghapusnya dari profil Qyroq. Impor ulang tidak menggandakan entri. |
| Ekstensi | Tampilkan kompatibilitas dan izin sebelum pengguna mengaktifkan ekstensi yang didukung. Laporkan ekstensi yang dilewati. |
| Pengujian dan inspeksi jaringan | Batasi pengamatan ke target pengujian yang dipilih, termasuk localhost. Tampilkan metode, status HTTP, durasi dan kegagalan permintaan. Hilangkan rahasia dari laporan, jurnal dan konteks model. |

### Kriteria penerimaan

- Impor menampilkan profil sumber, tujuan, kategori data dan ringkasan hasil per kategori. Pembatalan atau kegagalan tidak mengubah profil asal.
- Setelah restart, pengujian pada localhost yang memerlukan autentikasi dapat berjalan kembali selama sesi masih sah. Verifikasi identitas akun sebelum tindakan yang mengubah data.
- Uji sesi kedaluwarsa, MFA, izin dicabut, pergantian profil dan domain di luar cakupan. Serahkan autentikasi kepada pengguna bila diperlukan.
- Uji isolasi antarprofil dan pemisahan dari Cloud Sync. Menghapus profil lokal tidak menghapus profil sumber.
- Verifikasi dengan akun uji dan peramban Chromium nyata sebelum menandai fitur selesai. Catat versi browser dan kategori migrasi yang berhasil, gagal atau tidak didukung.

**Keputusan yang masih terbuka.** Tentukan dukungan migrasi sesi per browser dan sistem operasi, serta kompatibilitas ekstensi. Jangan menjanjikan bahwa setiap sesi dapat dipindahkan.

## Desktop v1 scope

[Inventaris fitur dan prioritas peningkatan P0–P2](FITUR.md#prioritas-peningkatan)

- Native Rust interface using Iced, wgpu, Taffy, cosmic-text, and SVG icons.
- Independently collapsible side panels. The composer keeps attachments, access,
  project, model, and Send on one row.
- English settings for appearance, provider profiles, MCP, LSP, automation,
  plugins, and Cloud Sync.
- Streaming chat, automatic session restore, and journaled agent tools.
- Separate provider profiles and Low, High, or Max reasoning effort in the
  model picker.
- Git status, staged and unstaged diffs, commit history, and per-file checkpoint
  recovery.
- User systemd timers and a journal for file and Git workflows.
- Interactive PTY with scrollback, alternate screen, and a persistent shell.
- Private GitHub repository sync, local MCP plugins, and headless Chromium
  with in-chat previews for isolated browsing.

Linux amd64 is the validated target. Cross-platform rendering hooks and live
cloud provider accounts require separate validation. The native renderer's
performance is measured separately from older GTK releases.

## Desktop autonomy · v3

- Implemented locally on Linux. Direct Indonesian and English search requests
  use the existing permission cards, desktop lease, journal and tool deadlines.
  Telegram uses AT-SPI. X uses the requested browser, verifies the origin,
  search term and Live filter, and returns up to five distinct visible posts.
  Page text is untrusted. The direct path does not send results to a model.
- Always Allow This Action covers the current task. Existing separate reviews
  for publication, screen input and skill saving still apply. The grant expires
  with the run. Browser session import remains a separate feature. Import connects to an existing
  local debugging session after a successful probe.
- Acceptance commands: "buka firefox masuk ke x lalu cari airdrop terbaru",
  "buka Telegram lalu cari Rina". Deny must stop before any navigation or input.
  Verify with a test account before release. Login and MFA remain manual.
- Pending: live Firefox/X, Telegram and Discord checks, memory measurements
  against the 200 MB target, and release security gates. Run
  `node scripts/test-x-search.mjs` for offline DOM fixtures. Roll back the
  feature branch to eb0a389 before deployment if regressions occur.

## Perbaikan alur desktop Linux

- Balasan selesai memakai editor baca-saja. Pilih sebagian teks dan gunakan
  Ctrl+C atau ikon salin. Preview menampilkan Markdown. Review Git tetap
  tersedia di panel samping. Dua pintasan di bawah balasan dihapus.
- Batas ringan, sedang, berat masing-masing 3, 32, 48 langkah. Setelah
  tindakan terakhir, satu respons ringkasan tanpa alat diizinkan selama
  tidak ada verifikasi tertunda. Batas waktu dan token tetap berlaku.
  Always Allow mencakup input X11 rutin selama tugas aktif. Periksa
  jendela dan tujuan sebelum memberikan izin. Pengiriman Saved Messages,
  impor skill dan pengiriman gambar ke penyedia tetap perlu persetujuan.
- Penjumlahan dua bilangan bulat melalui perintah “buka aplikasi kalkulator
  dan ketik 1+1” menggunakan X11, gio, xdotool, ImageMagick dan Tesseract.
  Hasil hanya dilaporkan bila persamaan terbaca. Dukungan terbatas pada
  judul Calculator/Kalkulator dan aplikasi yang dikenali di /usr/bin.
- Telegram Desktop perlu mengekspos Saved Messages lewat AT-SPI.
  Buka percakapan sendiri dengan kolom kosong. Perintah “kirimkan chat ke
  telegram ke saved messages dengan Hallo” menampilkan tujuan dan draf
  untuk ditinjau. Jika kolom kosong setelah Enter, cek status di Telegram.
  Jangan ulangi pengiriman yang belum pasti.
- Dokumen teks UTF-8 dan ZIP biasa hingga 512 MiB per file, hingga 10.000
  entri dan direktori ZIP hingga 8 MiB. Tidak ada ekstraksi ke disk.
  attachment.read menggunakan id milik tugas, entry, offset byte dan query
  literal opsional. Batas 4 KiB per halaman dan 64 lokasi per pencarian.
  Halaman dapat dikirim ke penyedia model. File tidak disimpan untuk Resume.
  Gambar tetap dibatasi 4 MiB per pesan. Jangan lampirkan rahasia.
- Lampirkan ZIP dan tulis “add skill”, atau gunakan Agent Setting → Skills.
  Untuk GitHub, tulis “add skill https://github.com/addyosmani/agent-skills”.
  Batas unduhan repo 24 MiB. Hanya SKILL.md yang diimpor, maksimum 128
  skill, 128 KiB per skill dan 4 MiB total. Tidak menjalankan skrip dari ZIP.
  Periksa sumber terlebih dahulu. Nama yang sudah ada dilewati. Hapus skill
  dari pengaturan agen bila tidak lagi diperlukan.
- Pengujian desktop nyata dan verifikasi batas RAM masih diperlukan sebelum
  rilis. Build pengembangan ini tidak melakukan migrasi skema basis data.


## Browser verification remaining

- Check import on a real Chrome desktop and Firefox BiDi, including rejection
  of the browser permission prompt and reconnection after restart.
- Verify panel rendering on Linux X11 and Wayland. The preview is a snapshot.
  Direct pointer and keyboard control in the preview remain future work.

## Browser tab update

Implemented sidebar entry, tab switching, URL navigation, bounded in-memory
history and bookmarks, and link selection. HTTP response failures during
navigation now return a failed tool observation so the planner can consider
another source within its existing budget. Ambiguous failures still stop.
Pending verification includes live search relevance for EVAA and personal
browser sign-in. Inline interactive form controls remain future work.
