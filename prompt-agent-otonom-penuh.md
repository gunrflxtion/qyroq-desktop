# Prompt untuk Codex — Qyroq: Agent Sepenuhnya Otonom

Buat agent Qyroq sepenuhnya otonom. Agent harus bisa mengerjakan tugas di semua aplikasi yang dipakai user, bukan hanya di dalam Qyroq dan bukan hanya di browser.

## Cakupan otonomi penuh

1. **Browser.** Agent bisa mengontrol browser user yang sedang berjalan (Firefox atau Google Chrome, mana yang sudah terpasang di PC), memakai sesi login user yang sudah ada. Caranya via remote debugging (CDP) atau attach ke browser yang sedang berjalan. Mode profil temp (Chrome profil sementara tanpa sesi) tetap dipertahankan sebagai fallback. Jangan simpan password atau token, jangan auto-login.

2. **Aplikasi desktop.** Agent bisa membuka dan mengontrol aplikasi desktop lain, termasuk Telegram dan Discord, untuk mengerjakan tugas di sana (membaca, mengirim pesan, dan sebagainya).

3. **Persetujuan.** Otonomi penuh TIDAK berarti tanpa persetujuan. Agent tetap harus minta persetujuan user per aksi penting, sesuai prinsip Qyroq: satu tugas satu persetujuan. Jangan kirim pesan, jangan posting, jangan ubah apa pun tanpa persetujuan eksplisit user untuk aksi itu. **Persetujuan harus tampil inline di kolom chat agent (sebagai kartu/pesan di dalam alur chat), BUKAN sebagai dialog modal "Allow this action?" yang memblokir seluruh layar.** Modal dengan tombol Deny/Allow Once itu tidak efisien; user menyetujui atau menolak langsung dari kolom chat tanpa pop-up yang menghalangi.

## Batasan

- Jangan rusak fitur yang sudah ada di 0.3.17: Git, Cloud Sync, Plugins.
- Target RAM maks 200 MB saat kerja berat.
- Rust.
- Build dan test sampai lolos.

## Kriteria penerimaan (hasil yang diharapkan)

- Agent bisa membuka Firefox user, pergi ke x.com, dan berinteraksi dengan akun X yang sudah login (dengan persetujuan user).
- Agent bisa membuka Telegram dan Discord dan mengerjakan tugas di sana (dengan persetujuan user).
- Mode profil temp tetap berfungsi sebagai fallback kalau browser user tidak sedang berjalan.
- **Tes ujung ke ujung yang harus lolos:** user berkata "buka firefox masuk ke x lalu cari airdrop terbaru", agent membuka Firefox, masuk ke X dengan sesi login user, dan mencari airdrop terbaru, lalu menampilkan hasilnya. Tes ini harus berhasil tanpa error "no uniquely identifiable accessible window" dan tanpa agent kebingungan soal state (misalnya menawarkan membuka Firefox padahal sudah terbuka).
