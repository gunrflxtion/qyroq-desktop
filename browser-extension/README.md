# Qyroq Tab untuk Linux

Gunakan halaman yang sudah terbuka di profil Chromium Anda. Browser tetap mengelola login. Qyroq tidak menyalin cookie, token, atau penyimpanan profil. Akses hanya untuk membaca. Sesi kedaluwarsa tetap memerlukan login di browser asal.

1. Ekstrak paket Linux ke lokasi tetap. Dari folder berisi executable, jalankan `python3 browser-extension/install.py chromium ./qyroq` sebagai pengguna desktop. Untuk Chrome atau Edge ganti `chromium` dengan `google-chrome` atau `microsoft-edge`. Simpan lokasi manifest yang dicetak. Ulangi jika executable dipindahkan.
2. Jika kebijakan browser mengizinkan, buka pengelola ekstensi, aktifkan Developer mode, pilih Load unpacked dan pilih folder browser-extension. ID yang diharapkan adalah `fbeidmbnnfknjoaancdhcghnnkmolakl`. Jika diblokir, hubungi administrator.
3. Jalankan `./qyroq`. Pilih Settings → Browser → Current tab → Connect. Dalam 60 detik, klik ikon Qyroq Tab pada halaman HTTP(S) yang diinginkan atau tekan Alt+Shift+Y. Tunggu indikator ON. Biarkan halaman terlihat di samping Qyroq. Periksa asal situs saat diminta memberikan izin. Verifikasi tambahan tersedia di Advanced → Verify tab.
4. Pilih teks yang aman dibagikan. Dalam chat ketik tepat `baca tab aktif`, tinjau asal situs dan klik Allow. Tanpa seleksi, teks halaman ikut terbaca hingga 8192 unit UTF-16. Hindari halaman berisi rahasia. Hasil dapat tersimpan di riwayat, tersinkronisasi atau masuk konteks model pada giliran berikutnya.
5. Tekan Disconnect atau klik ikon ekstensi lagi. Beralih tab atau navigasi mengakhiri akses. Untuk menghapus integrasi, hapus ekstensi dan file io.qyroq.tab.json di lokasi yang dicetak saat instalasi.

Alat browser.network hanya melaporkan status dan durasi maksimal 64 entri dari origin yang sama pada localhost, 127.0.0.1 atau [::1]. Status 0 berarti tidak tersedia. Tidak ada header atau isi permintaan. Halaman dengan kolom password atau OTP ditolak. Mode ini tidak menjalankan klik, pengisian formulir, atau navigasi agen.

Uji simulasi dari repositori dengan `node scripts/test-tab-extension.mjs`. Untuk validasi langsung, pilih teks unik pada halaman uji yang sudah login, periksa hasil persis di chat, lalu cabut akses dan pastikan halaman tidak bisa dibaca kembali melalui sambungan lama.
