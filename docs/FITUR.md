# Qyroq Desktop — fungsi, batas, dan prioritas

Acuan kode [02abfc3](https://github.com/gunrflxtion/Qyroq-desktop-v3/commit/02abfc3) pada cabang `feat/desktop-autonomy`. Sasaran build saat ini Linux amd64. Inventaris ini membedakan fitur yang tersedia di kode, hasil uji lokal, dan pekerjaan yang masih diusulkan.

Qyroq menggabungkan percakapan, alat kerja lokal, kontrol aplikasi, dan eksekusi perintah jarak jauh. Pengguna memilih agen, workspace, model, dan izin. Untuk tugas yang memerlukan alat, agen menjalankan langkah sesuai anggaran, mencatat hasil, lalu menyusun jawaban. Pengguna dapat menghentikan tugas dan meninjau jurnal.

## Fitur yang tersedia

### Antarmuka dan agen

| Fitur | Fungsi | Batas atau hal yang perlu diperhatikan |
|---|---|---|
| New Agent dan Agents | Membuat, mengganti nama, memilih dan menghapus agen. Mengembalikan sesi terakhir dan memisahkan riwayat percakapan. | Maksimal tiga chat aktif. Gunakan workspace berbeda untuk perubahan paralel. |
| Chat dan perintah | Menjawab percakapan biasa tanpa alat, mengenali beberapa perintah langsung, menampilkan progres dan jawaban bertahap. | Klasifikasi memakai aturan. Jawaban pendek yang merujuk tugas lama perlu pengujian tambahan. |
| Editor dan hasil | Menyeleksi serta menyalin teks, menampilkan Markdown, kode, pratinjau dan bagian penalaran jika dikirim provider. | Informasi dari model tetap perlu diperiksa terhadap hasil alat. |
| Tab kerja | Chat, Browser, Terminal, Review, Open File dan Agent Setting berbagi panel tengah. Kolom chat tetap tersedia. | Riwayat tab berlaku pada agen dan workspace aktif. Membuka file lain mengganti tab file. |
| General dan Appearance | Bahasa antarmuka Inggris, tema sistem, terang, gelap, transparansi, panel samping yang dapat disembunyikan. | Transparansi bergantung pada compositor desktop. |
| Agent Setting | Mengatur Skills, Memory, Soul, Identity, User dan Agents per agen. | Teks yang dimasukkan ke konteks model dibatasi. Periksa isi skill sebelum menyimpan. |
| Provider dan model | Profil OpenAI, Anthropic, Gemini, endpoint kompatibel OpenAI, SubQ dan Ollama. Pilih model, endpoint, tingkat penalaran dan uji koneksi. | Daftar model yang berhasil dimuat belum membuktikan dukungan gambar, pemanggilan alat atau streaming. |
| Tim dan perencanaan | `/team` menggunakan Planner dan Reviewer. Agen utama mengelola alat, persetujuan dan hasil. Pekerja dapat memeriksa file secara terbatas. | Setiap putaran memakai permintaan model tambahan. Mode tertentu memakai agen tunggal. |
| Anggaran dan pemulihan | Stop membatalkan tugas. Resume task memakai tujuan, workspace dan jurnal tersimpan. | Hasil langkah yang tidak pasti perlu diperiksa sebelum pengulangan. Tidak semua efek eksternal dapat dibatalkan. |

### Alat lokal dan data

| Fitur | Fungsi | Batas atau hal yang perlu diperhatikan |
|---|---|---|
| Workspace dan Open File | Memilih proyek, melihat file teks, mencari isi, membaca beberapa file, menulis dan menerapkan perubahan terarah. | Open File dan alat file biasa memiliki batas 256 KiB. Jalur lampiran besar terpisah. |
| Lampiran dan ZIP | Membaca dokumen hingga 512 MiB per file melalui `attachment.read`, mencari teks, melihat daftar entri ZIP dan membaca entri terpilih. | Halaman 4 KiB. Arsip terenkripsi, jalur tidak aman dan struktur tertentu ditolak. Isi 512 MiB tidak sekaligus dikirim ke model. |
| Gambar | Mengirim PNG, JPEG dan WebP ke model visual. | Hingga empat gambar dengan total 4 MiB per pesan. Teks langsung dan penanda lampiran berbagi batas prompt 32 KiB. |
| Skill | Memuat Markdown, skill dari GitHub, dan paket ZIP. Agen dapat mengusulkan penyimpanan prosedur. | Penyimpanan oleh agen memerlukan persetujuan. Repo publik belum tentu memuat SKILL.md yang valid. |
| Laporan PDF | Membuat file PDF dari teks dan memeriksa hasil penulisan. | Akurasi isi dan sumber perlu diperiksa terpisah. |
| Terminal | Shell Linux interaktif dengan riwayat layar, seleksi, salin dan tempel. Agen juga memiliki alat perintah terkelola. | Menutup tab menyembunyikan shell. Gunakan `exit` untuk mengakhirinya. Shell pengguna dan perintah agen memiliki jalur izin berbeda. |
| Review dan Git | Menampilkan status, perubahan staged dan unstaged serta riwayat commit. | Review berada di panel kerja. Perintah Git menggunakan workspace lokal. |
| Checkpoints & Recovery | Menyimpan isi sebelum perubahan melalui alat file dan memeriksa konflik saat pemulihan. | Perubahan shell, aplikasi dan layanan eksternal tidak tercakup. |
| MCP dan Plugins | Mendaftarkan server stdio lokal, melihat alat dan memanggil plugin aktif. | Server memerlukan executable dan konfigurasi yang sesuai. Periksa asal plugin dan izin sandbox. |
| LSP | Meminta simbol, definisi, hover, pelengkapan dan diagnostik. | Bergantung pada server bahasa yang terpasang. |

### Browser, desktop dan komunikasi

| Fitur | Fungsi | Batas atau hal yang perlu diperhatikan |
|---|---|---|
| Browser internal | Ketik `buka browser` atau pilih Browser. Chromium headless menampilkan halaman di panel tengah tanpa membuka jendela browser terpisah. | Tampilan berupa cuplikan. Gunakan ikon globe untuk teks, tautan dan bookmark. Klik langsung pada gambar, pengetikan dan login interaktif di dalam panel belum tersedia. |
| Navigasi | Bilah URL, mundur, maju, muat ulang dan bookmark. | Riwayat manual maksimal 64 alamat dan 32 bookmark di memori. Cuplikan agen terpisah dari sesi manual. |
| Import Browser | Menghubungkan Chrome yang berjalan melalui CDP atau Firefox melalui BiDi. Koneksi lokal diperiksa sebelum pilihan disimpan. | Debugging lokal harus diaktifkan pengguna. Login dan MFA dilakukan sendiri. Pilihan sesi tidak berubah hanya karena nama browser disebut dalam chat. |
| Impor cookie | Jalur impor manual Firefox terpisah dari Import Browser dan memerlukan tinjauan sensitif. | Berisiko membawa sesi pribadi. Prioritaskan koneksi langsung dan batasi cakupan domain sebelum rilis publik. |
| Alat web agen | Navigasi, baca teks, identifikasi kolom, pengisian, klik, tunggu elemen, tangkapan layar dan pencarian X. | Kegagalan HTTP tertentu dikembalikan kepada perencana supaya sumber lain dapat dipertimbangkan. Relevansi hasil pencarian belum terjamin. |
| Desktop Linux | Mencari aplikasi, membuka jendela, membaca dan mengaktifkan kontrol melalui AT-SPI. Dukungan tambahan X11 mencakup OCR, klik dan input keyboard. | Aksesibilitas aplikasi menentukan hasil. Jalur X11 tidak setara dengan Wayland. Teks layar dapat dikirim ke provider. |
| Kalkulator dan pesan | Rutinitas kalkulator, pencarian Telegram, Saved Messages dan kontrol aplikasi seperti Discord melalui antarmuka desktop. | Pengiriman perlu verifikasi tujuan dan isi. Belum ada bukti dukungan penuh untuk semua layanan pesan maupun balasan otomatis lintas akun. |

### Otomasi, cloud dan izin

| Fitur | Fungsi | Batas atau hal yang perlu diperhatikan |
|---|---|---|
| Automation | Menyimpan alur kerja file dan Git, menjalankan manual, menjadwalkan lewat systemd pengguna, atau memantau perubahan file melalui `--watch-workflow`. | Pemantau berjalan sebagai proses terpisah. Izin alur terjadwal terpisah dari chat. |
| Hybrid | Sakelar memilih eksekusi lokal atau perutean perintah terminal berdasarkan kata kunci, panjang prompt dan lampiran. | Saat mati, alat komputasi tetap lokal. Provider model jarak jauh masih dapat menerima prompt. |
| Google Cloud Shell | OAuth desktop, Cloud Shell API dan SSH untuk pekerjaan menengah di jalur Google. | Layanan interaktif dengan kuota. Bukan pekerja permanen. |
| Cloud Run Jobs | Menjalankan perintah berat pada job Google yang sudah dikonfigurasi. | Perlu image, proyek dan izin yang sesuai. Batas permintaan 120 detik. Tanpa job, perintah berat pendek dapat memakai Cloud Shell. |
| GitHub Codespaces | Menjalankan perintah menengah dan berat pada checkout repo melalui GitHub CLI dan SSH. | Qyroq meminta penghentian lingkungan yang dibuat atau dilanjutkannya. Periksa status setelah crash. Kuota gratis bergantung pada akun. |
| Cloud Sync | Menyinkronkan preferensi, chat dan metadata profil lewat repo GitHub privat. Mendukung penggabungan serta deteksi konflik. | Snapshot dibatasi 750 KiB. Tinjau isi chat sebelum sinkronisasi. Sinkronisasi dan komputasi cloud adalah fitur terpisah. |
| Akses dan persetujuan | Read Only, Ask Before Edit, Full Access, Allow, Deny dan Always Allow This Action mengendalikan penggunaan alat. | Always Allow berlaku selama tugas aktif. Tindakan sensitif seperti publikasi, penyimpanan skill dan impor cookie tetap ditinjau. Mode Finalist terpisah belum terverifikasi. |
| Keamanan dan audit | Secret Service untuk kredensial yang didukung, kunci SSH khusus, pembatasan alat, jurnal tindakan, serta mode evaluasi Red Team berbatas waktu di Advanced. | Cakupan sandbox berbeda per alat. Mode evaluasi tidak membuktikan keamanan produksi. |

**Batas penting Hybrid.** File dan Git tetap lokal. Perubahan yang belum di-push tidak otomatis tersedia pada checkout cloud. Hasil tes remote hanya mewakili revisi yang diuji di sana.

## Roadmap terbaru

[Browser Import — profil Chromium persisten](ROADMAP.md#browser-import--profil-chromium-persisten) direncanakan untuk migrasi sesi yang didukung, riwayat dan ekstensi, serta pengujian endpoint terautentikasi dan inspeksi jaringan. Pada pembaruan setelah build acuan, profil persisten per agen dan login manual sudah tersedia. Impor JSON hanya mencatat asal situs dan ID ekstensi. Diagnostik localhost menampilkan status dan durasi. Lihat [panduan](../README.md#persistent-sign-in-on-linux).

## Prioritas peningkatan

Urutan berikut merupakan rekomendasi pengembangan. Kriteria pada kolom terakhir adalah target pengujian berikutnya.

| Urutan | Pekerjaan | Bukti yang dibutuhkan |
|---|---|---|
| P0 | Pisahkan chat, perintah dan kelanjutan tugas. Hentikan tindakan setelah hasil terverifikasi. | Uji “iya saya udah tau” tanpa alat, kalkulator 1+1 berakhir setelah hasil 2, dan AutoKey tidak menulis ulang skrip setelah berhasil. |
| P0 | Perjelas cakupan persetujuan dan lindungi sesi pribadi. | Uji persetujuan rutin tanpa dialog berulang, penolakan sebelum efek, pergantian akun, kedaluwarsa izin dan ketiadaan rahasia pada log. |
| P0 | Cegah salah kirim atau pesan ganda. | Uji Telegram dengan akun khusus. Perubahan penerima membatalkan pengiriman. Setelah timeout, cek status sebelum mengirim kembali. |
| P0 | Perkuat pemulihan dan batas keamanan sebelum distribusi publik. | Simulasikan proses mati saat menulis atau mengirim. Uji pemulihan jurnal, isolasi agen, input berbahaya, pemeriksaan dependensi dan pemindaian rahasia. |
| P1 | Jadikan panel Browser interaktif dan pertahankan kontrol pengguna. | Uji klik, scroll, input, perubahan ukuran dan fokus. Login manual tetap privat. Uji Chrome dan Firefox asli serta pengalihan ke pengguna saat MFA. |
| P1 | Tingkatkan kualitas pencarian dan laporan. | Uji EVAA dengan hasil tidak relevan dan kegagalan HTTP. Jawaban menyertakan sumber yang sesuai beserta waktu pemeriksaan atau menyatakan belum terverifikasi. |
| P1 | Verifikasi Hybrid dari awal hingga selesai. | Catat tujuan eksekusi, revisi, exit code dan status penghentian. Uji SSH ditolak, kuota habis, pembatalan, restart, serta perubahan lokal yang belum di-push. |
| P1 | Ukur kapasitas lampiran dan keandalan impor skill. | Uji batas 512 MiB dan satu byte di atasnya, ZIP rusak, repo publik multi-skill dan duplikasi. Ukur RAM puncak serta waktu pencarian. |
| P2 | Perluas kompatibilitas dan observabilitas. | Bandingkan X11 dan Wayland, ukur latensi P95/P99, CPU, RAM dan token. Validasi Windows dan macOS sebelum menyatakan dukungan. |

## Bukti dan penelusuran kode

Pada build lokal acuan, 133 tes lulus, 3 dilewati dan 0 gagal. Format, Clippy dan build Linux lulus. Uji UI memakai Chromium dengan halaman lokal. Belum ada bukti lengkap untuk akun pribadi, layanan cloud nyata, atau performa berkas maksimum. `cargo audit` dan `cargo deny check` belum berjalan karena alat tidak tersedia. Status ini belum cukup untuk menyatakan siap produksi.

- [Antarmuka](../crates/qyroq-desktop/src/ui/) dan [pengendali tindakan](../crates/qyroq-desktop/src/ui/update.rs)
- [Agen dan izin](../crates/qyroq-core/src/agent.rs), [alat](../crates/qyroq-core/src/tools.rs), [lampiran](../crates/qyroq-core/src/attachments.rs)
- [Browser](../crates/qyroq-core/src/integrations.rs), [desktop](../crates/qyroq-core/src/desktop.rs), [Hybrid](../crates/qyroq-core/src/hybrid.rs), [sinkronisasi](../crates/qyroq-core/src/cloud_sync.rs)
- [Cara menjalankan](../README.md), [roadmap](ROADMAP.md), [keamanan](SECURITY.md), [validasi](VALIDATION.md)

## Berbagi tab Chromium

[Qyroq Tab](../browser-extension/README.md) membaca teks tab aktif dan metrik localhost melalui native messaging. Uji UI dan host memakai simulasi API browser. Uji Chromium langsung tertahan kebijakan administrator.

## Seleksi situs

Settings → Browser → Saved sites → Import menerima riwayat JSON hingga 8 MiB. Cari situs dan pilih alamat yang akan disimpan. Pilihan massal hanya berlaku pada hasil pencarian. Import selected mengganti daftar lama dengan origin terpilih dan seluruh ID ekstensi dari file. Ekstensi tetap nonaktif. Login tidak ikut dipindahkan. Koneksi browser eksternal dan Verify tab tersedia di Advanced.
