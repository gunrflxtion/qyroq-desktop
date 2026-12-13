# Phase 2 / runner legacy

Dokumen ini menjelaskan modul eksperimen versi sebelumnya. Menu workflow tidak
ditampilkan dalam UI native v1.

# Workflow, alat dan izin

Simpan dari panel Automation. Ganti path/model sesuai komputer Anda, tinjau seluruh
langkah serta grant, lalu centang persetujuan. ID hasil simpan dipakai untuk Run dan
jadwal. Mengedit JSON lalu menyimpan membuat workflow baru, tanpa diam-diam mengubah
workflow yang sudah dijadwalkan.

## Verifikasi deterministik

```json
{
  "name": "Periksa proyek Rust",
  "workspace": "/path/proyek",
  "steps": [
    {"id":"status","tool":{"name":"git.status","arguments":{}}},
    {"id":"test","after":["status"],"tool":{"name":"terminal.run","arguments":{"argv":["cargo","test","--offline"]}}}
  ]
}
```

Dependensi harus ada, ID unik, tidak bersiklus, maksimum 32 langkah. Kegagalan exit
code atau alat menghentikan langkah berikutnya. Workflow yang sama tidak berjalan
bersamaan. Tinjau jurnal uncertain dan gunakan Konfirmasi tinjauan sebelum mencoba
lagi; tombol itu tidak memulihkan berkas atau memastikan efek eksternal dibatalkan.

## Agen dalam workflow

```json
{
  "name": "Perbaiki fungsi terbatas",
  "workspace": "/path/proyek",
  "steps": [{
    "id":"agent",
    "tool":{
      "name":"agent.run",
      "arguments":{
        "goal":"Jalankan tes. Jika perlu perbaiki src/lib.rs, lalu uji kembali. Jangan mengubah berkas lain.",
        "provider":{"provider":"ollama","endpoint":"http://127.0.0.1:11434","model":"MODEL_ANDA","output_limit":1024},
        "options":{
          "max_steps":8,
          "max_tokens":32768,
          "timeout_secs":180,
          "allow_reads":true,
          "grants":{"write_paths":["src/lib.rs"],"commands":[["cargo","test","--offline"]]}
        }
      }
    }
  }]
}
```

Grant path berlaku untuk file.write/file.patch pada path itu saja. Grant command
mencocokkan argv lengkap; tambahan argumen tidak ikut diizinkan. network:false
secara default. Backend memaksa workspace agen mengikuti workflow; opsi model tidak
bisa mengalihkannya. Aksi tidak cocok ditolak, bukan disetujui oleh model. Review
hasil dan jurnal; status sukses agen adalah penilaian model atas hasil alat.

Untuk cloud, ganti provider/endpoint/model, simpan kunci di Secret Service, serta isi
budget_microusd, input_price_per_million, output_price_per_million memakai tarif
terkonfirmasi. Timer tidak menyimpan kunci dalam unit. Keyring harus tersedia pada
sesi pengguna. Anggaran per langkah agent.run; beberapa langkah mempunyai anggaran
masing-masing yang perlu Anda tinjau sebagai total workflow.

## Protokol dan alat

- file.read: path relatif, start_line 0-based opsional, max_lines 1–200. file.search
  mencari substring dan melaporkan nomor baris. file.patch mengganti tepat satu old
  dengan new; gunakan untuk perubahan terbatas. Maksimum berkas teks 256 KiB.
- run.journal: ringkasan ID/nama/status tindakan run saat ini; detail lengkap di GUI.
- checkpoint.restore: action_id backup; scope workspace dan hash harus cocok.
- terminal.run: argv array; network opsional. Toolchain stable tersedia, cache/secret
  Cargo host tidak. Gunakan vendor dalam workspace atau jaringan yang disetujui.
- mcp.list / mcp.call: konfigurasi options.mcp berisi program dan argumen, misalnya
  server native/Python yang tersedia di sistem atau workspace. Tidak ada jaringan
  atau env secret host. mcp.call memakai tool dan arguments.
- lsp.symbols: query opsional. lsp.hover: path, line, character (0-based, UTF-16).
  options.lsp default ["rust-analyzer"]. Server diinisialisasi dan dimatikan per operasi.
- browser.navigate: url HTTP(S); browser.type: selector/text; browser.click: selector;
  browser.text: teks halaman; browser.screenshot: path PNG baru dalam workspace.
  Pakai beberapa langkah dalam workflow yang sama agar sesi browser tetap hidup.
- memory.search/save/delete memakai scope workspace. Catatan maksimal 8192 byte,
  1000 catatan per scope, hasil pencarian maksimal 10.

Pilih OnCalendar seperti *-*-* 08:00:00 lalu Aktifkan jadwal. Timer memakai nama
bernamespace hash database, menjalankan executable desktop melalui entrypoint
internal, dan tidak memerlukan jendela terbuka. Nonaktifkan jadwal dari panel yang
sama. Tidak ada tugas otomatis yang dibuat tanpa persetujuan workflow/jadwal Anda.
