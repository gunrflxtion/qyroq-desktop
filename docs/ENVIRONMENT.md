# Pemeriksaan lingkungan lokal

Tanggal: 12 Desember 2026. Lokasi kerja: direktori proyek `Qyroq desktop` pada
komputer pengguna, bukan container pengembangan atau proyek website.

| Komponen | Hasil pemeriksaan |
| --- | --- |
| Sistem | Linux Mint 22.3 Zena, basis Ubuntu Noble, x86_64 |
| Rust | rustc 1.99.1, cargo 1.99.1 |
| Compiler native | cc, ar, make tersedia |
| Runtime | GTK4, Libadwaita, SQLite tersedia sebagai pustaka sistem |
| Header awal | gtk4.pc, libadwaita-1.pc, sqlite3.pc belum tersedia |
| SDK lokal | GTK 4.14.5, Libadwaita 1.5.0, SQLite 3.45.1 dari repositori apt terkonfigurasi |
| Desktop | X11, DISPLAY=:0.0 |
| Packaging | dpkg-deb, desktop-file-validate tersedia |
| Pengujian | Xvfb dan xdotool diekstrak ke SDK lokal; Python/Pillow tersedia |
| Clean install | Docker tersedia; Ubuntu 24.04 dipakai sebagai target validasi paket |
| Hak akses | Proses memiliki no-new-privileges; sudo tidak bisa menaikkan hak akses |

SDK berada di `.cache/sdk`, arsip di `.cache/debs`, dan alias path untuk pkg-config
di `~/.cache/qyroq-sdk/`. Penyiapan SDK tidak mengubah paket host. Aplikasi v0.1
kemudian dipasang lewat PackageKit; paket v0.2 disiapkan sebagai upgrade.
Kata sandi tidak disimpan dalam kode, skrip, dokumentasi, atau paket.

Pengujian otomatis memakai X server dan D-Bus terpisah, tanpa aktivasi layanan
desktop host. Bus biasa pada lingkungan uji semula mengaktifkan portal yang
menunggu respons, sehingga waktu startup tidak mewakili aplikasi. Pengujian final
menggunakan bus minimal; hasil desktop nyata dicatat terpisah.

## Migrasi native 13 Desember 2026

UI v0.3 memakai Iced/wgpu, Taffy dan cosmic-text. GTK/Libadwaita tidak menjadi
runtime UI lagi. SDK lokal tetap menyediakan SQLite development link untuk build.
GPU aktual: NVIDIA GTX 750 Ti, driver 580.196.07, Vulkan. Runtime driver tidak
termasuk dalam ukuran .deb. Arsip apt untuk clean install diunduh ke cache lokal;
perintah download tidak memasang atau mengubah paket host. Instalasi host memakai
PackageKit. Data/riwayat tetap dipertahankan di lokasi sebelumnya.
