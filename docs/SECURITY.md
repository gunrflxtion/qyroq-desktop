# Model eksekusi v1

Agent desktop v1 mempunyai Full Access sesuai desain produk. Perintah memakai
akun pengguna, workspace sebagai current directory, filesystem dan jaringan host.
Berkas boleh memakai path absolut atau relatif di luar workspace. Tidak ada
Bubblewrap, permission prompt atau grant per tindakan pada jalur UI ini.
Full Access bukan root; hak administrator tidak ditambahkan aplikasi.

Alat mempunyai batas ukuran/timeout, jurnal SQLite dan pembatalan proses.
Pembatalan tidak membatalkan efek yang sudah terjadi pada disk/jaringan.
Perubahan file v1 tidak menjanjikan checkpoint/undo. Data alat dan lampiran adalah
data tidak tepercaya; model tetap harus mengikuti tugas pengguna.

API key disimpan di Secret Service per endpoint, bukan SQLite. Env
QYROQ_API_KEY adalah override eksplisit. HTTP hanya untuk loopback; HTTPS wajib
untuk endpoint lain. Redirect API dibatasi sesuai transport. Log UI tidak
menampilkan key. Database dan folder data tetap 0600/0700; belum dienkripsi.

Browser memakai profil sementara dan mekanisme sandbox internal browser sendiri.
Akses agent ke host tetap penuh. Tidak ada pengambilalihan profil browser pribadi.

Eksperimen Phase 2/runner workflow lama masih memakai grant dan sandbox lama.
Jangan menyamakan jaminan jalur itu dengan Full Access di desktop v1. MCP/LSP,
scheduler, checkpoint dan memory tidak menjadi kontrol Settings v1.
