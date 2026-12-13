# Validasi native v0.3.3

Tanggal: 13 Desember 2026. Linux Mint 22.3 amd64, NVIDIA GTX 750 Ti,
driver NVIDIA 580.196.07, backend wgpu Vulkan. Source GTK/Libadwaita dan CSS
UI telah dihapus. Cargo.lock tidak memuat gtk4/libadwaita/Tauri/Wry.

## Core dan GUI

PASS: `cargo check --locked --workspace`.
PASS: `cargo clippy --locked --workspace --all-targets -- -D warnings`.
PASS: `cargo test --locked --workspace` — 33 tes; satu tes systemd legacy diabaikan.
Tambahan tes memverifikasi parameter reasoning tiap provider dan penghilangan
parameter tersebut untuk model yang diketahui tidak mendukungnya. Tes tambahan
memastikan Ask menunggu persetujuan dan Read Only menolak file.write/terminal.run,
serta dua profil berjenis sama tetap terpisah setelah Edit dan restart.

PASS: `python3 scripts/smoke-gui.py` — Settings/model discovery/save, tema,
popup model + Reasoning Effort Max, parameter reasoning_effort pada HTTP nyata
ke server uji, pindah provider dari popup, agent Full Access, empat keadaan panel,
restore profil/sesi, dan cancellation. Kunci tidak masuk SQLite. Pengujian browser,
Git, MCP/LSP legacy dan isolasi jalur legacy tetap tercakup oleh suite core.

PASS: `python3 scripts/smoke-controls.py` — pilihan akses tersimpan; Read Only
memblokir penulisan tanpa dialog; Ask menunggu Allow Once atau Deny dan mengikuti
keputusan tersebut. Review membuka diff, Terminal menulis/membaca berkas melalui
shell host, Open File memanggil protokol FileChooser portal native dan merender
isi berkas. API key diukur selebar Provider. Add/Edit menyimpan tiga profil,
termasuk dua endpoint dengan jenis yang sama; popup model memilih endpoint yang
sesuai pada HTTP nyata ke server lokal dan pilihan dipulihkan setelah restart.

Akun/model cloud nyata tidak dipanggil selama pengujian revisi ini. API diperiksa
melalui server lokal; Secret Service keyring nyata dan lintas platform belum diuji.

## Ukuran toolbar ringkas

PASS: pengukuran bitmap hasil render pada jendela 1280x840: Full Access 90x24 px,
project dan model 110x24 px. Ruang kosong tetap ada antara project dan model.
Pemeriksaan scripts/composer_geometry.py juga memeriksa mode fokus.
Ini menggantikan penafsiran sebelumnya bahwa ketiganya harus sama lebar.

## Referensi visual

Tujuh layar: output/native-state-1.png sampai native-state-4.png,
output/native-general.png, output/native-appearance.png,
output/native-providers.png. Tambahan: native-chat.png, native-agent.png dan
native-light.png. Tidak ada percakapan, reasoning atau pending approval palsu
yang dimasukkan sebagai konten produk.

Xvfb tidak mempunyai kompositor. Blur native diminta melalui winit dan atom KDE
pada X11; adanya efek blur bergantung dukungan kompositor. Cinnamon tidak
menjamin protokol blur tersebut. Efek yang tidak tersedia tidak diganti dengan
gradien statis. Hook native macOS/Windows belum tervalidasi lintas target.

## Performa

Angka berikut berasal dari build v0.3.0, sebelum koreksi layout v0.3.2.
Benchmark resource belum diulang pada revisi tata letak ini.

`python3 scripts/benchmark.py --runs 10 --idle-seconds 60`, warm cache,
1280x900 Xvfb, jendela 1280x840, tanpa model/tool aktif. Mesin juga menjalankan
aplikasi desktop lain. MB adalah 1.000.000 byte. Marker startup adalah event
frame pertama; latensi kesiapan input dan cold cache belum diuji.

| Metrik | Hasil | Target | Status |
| --- | --- | --- | --- |
| Installer | Sekitar 5,6 MB | <=15 MB | PASS |
| Startup median | 203,097 ms | <500 ms | PASS |
| Startup maksimum, 10 sampel | 221,194 ms | <500 ms | PASS |
| Launch sampai marker diamati, maksimum | 249,411 ms | <500 ms | PASS |
| CPU idle satu inti, 60 detik | 0,1333% | <0,5% | PASS |
| RAM idle PSS | 176,081 MB | <=50 MB | FAIL |
| RAM idle RSS | 205,406 MB | <=50 MB | FAIL |

PSS membagi halaman bersama; RSS menghitung seluruh resident pages. Alokasi
renderer/driver GPU termasuk memori proses, VRAM belum diukur tersendiri.
Pengukuran GTK lama disimpan di output/benchmark-gtk-v0.2.json dan tidak berlaku
untuk build native. Target RAM produk belum terpenuhi; tidak ada klaim bahwa
migrasi GPU mempertahankan batas 50 MB. Ukuran dan SHA-256 paket final ada di dist.
