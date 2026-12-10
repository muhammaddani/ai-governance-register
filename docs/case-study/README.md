# Ringkasan tiket pelanggan dari pengajuan sampai audit

[Coba Register AI](https://muhammaddani.github.io/ai-governance-register/) · [Ringkasan studi kasus di portofolio](https://muhammaddani.github.io/register-ai-case-study.html)

Tim layanan pelanggan fiktif ingin merangkum tiket agar petugas lebih cepat memahami keluhan. Asisten membaca tiket dan mengusulkan ringkasan. Petugas membandingkan hasilnya dengan tiket sumber sebelum digunakan, dan pengiriman balasan tetap dilakukan oleh petugas. Karena tiket bisa berisi identitas pelanggan, pengaju memilih **data terbatas**. Aturan register menetapkan risiko tinggi, dengan tiga kontrol wajib.

Studi ini dijalankan melalui build browser Register AI 0.4.0. Nama, kasus, dan referensi bukti adalah data simulasi. Screenshot berasal dari sesi browser yang sama dan memperlihatkan perubahan aktual pada `AI-0005`.

## 1. Pengajuan masuk antrean

Pengaju mencatat tujuan penggunaan, unit, alat AI, kelas data, dan otonomi. Setelah draf dikirim, kasus berada pada revisi 2 dengan status **Ditinjau**. Data terbatas memicu risiko tinggi meski alat hanya memberi saran.

![Pengajuan AI-0005 pada revisi 2, berisiko tinggi, dan masuk peninjauan](screenshots/01-pengajuan.jpg)

## 2. Peninjau meminta revisi

Tombol **Setujui** terkunci karena ketiga kontrol belum memiliki bukti. Peninjau meminta aturan penyamaran data, langkah pemeriksaan oleh petugas, dan hasil evaluasi tiket fiktif. Permintaan beserta alasannya tercatat di revisi 3. Uji HTTP juga memastikan server menolak keputusan yang diajukan saat bukti wajib belum lengkap.

![Antarmuka peninjau dengan persetujuan terkunci dan tiga celah bukti](screenshots/02-peninjauan.jpg)

## 3. Pengaju memperbaiki bukti

Pengaju menarik `SIM-DATA-01` karena versi itu belum mencatat penyamaran alamat surel. Riwayat mempertahankan referensi asli dan alasan penarikan. Pengaju kemudian memasukkan `SIM-DATA-02` untuk penyamaran identitas, `SIM-HUMAN-01` untuk pemeriksaan oleh petugas, dan `SIM-EVAL-01` untuk evaluasi. Ketiga kontrol memiliki bukti pada revisi 8. Pengaju mengirimnya kembali pada revisi 9.

![Ketiga bukti tercatat, dengan catatan penarikan bukti lama dalam riwayat](screenshots/03-bukti.jpg)

## 4. Persetujuan dan verifikasi auditor

Peninjau menyetujui uji terbatas, mencatat syarat pemeriksaan oleh petugas, dan menjadwalkan tinjau ulang pada 10 Maret 2027. Sebagai auditor, tombol **Periksa riwayat** memutar ulang 10 revisi. Hasilnya cocok dengan status **Disetujui**, risiko tinggi, serta rincian akhir kasus. Auditor juga dapat mengunduh JSON untuk diperiksa kembali melalui dialog verifikasi atau CLI.

![Auditor melihat persetujuan, tanggal tinjau ulang, dan hasil verifikasi 10 revisi](screenshots/04-audit.jpg)

## Arsitektur dan keputusan desain

```mermaid
flowchart LR
    U[Antarmuka browser]
    A[Server Axum] --> R[Aturan domain dan replay audit di Rust]
    W[Demo WebAssembly] --> R
    U -->|HTTP JSON dan sesi| A
    U -->|Panggilan di dalam tab| W
    A -->|Kasus dan peristiwa dalam transaksi yang sama| D[(redb)]
    W -->|Snapshot per tab| S[sessionStorage]
    C[CLI verify-audit] --> R
```

| Bagian | Keputusan |
| --- | --- |
| [Model Rust](../../src/model.rs) | Model menentukan risiko, bukti wajib, hak peran, dan transisi. Antarmuka membaca daftar kontrol yang sama dengan yang diperiksa pada persetujuan. |
| [Axum](../../src/web.rs) dan [redb](../../src/store.rs) | API memeriksa sesi dan peran. Operasi database sinkron berjalan di pool blocking; verifikasi kata sandi dibatasi empat pekerjaan bersamaan. Perubahan kasus dan revisi audit ditulis dalam transaksi yang sama. Nomor revisi mencegah dua keputusan dari versi yang sama diterapkan sekaligus. |
| [Demo WebAssembly](../../src/sandbox.rs) | Demo menjalankan model Rust yang sama. Pergantian peran dan perubahan data tersimpan di tab pengunjung, tanpa database bersama. |
| [Pemeriksa audit](../../src/audit.rs) | Membuat ulang draf dan menjalankan kembali tiap tindakan. Pemeriksa membandingkan setiap peristiwa dan hasil akhir. Verifikasi bersifat baca saja dan menguji konsistensi internal. Keaslian paket memerlukan sumber tepercaya atau tanda tangan tersendiri. |

## Pemeriksaan yang bisa diulang

- [Uji HTTP](../../scripts/verify_workflow.py) mencakup hak peran, penolakan saat bukti kurang, dua persetujuan bersamaan yang menghasilkan satu sukses dan satu konflik, serta riwayat yang tetap sama setelah server dimulai ulang.
- [Uji WebAssembly](../../scripts/verify_sandbox.mjs) membandingkan hasil audit tersimpan dengan hasil paket JSON, menguji revisi yang dihapus dan risiko yang diubah, serta memeriksa isolasi antartab.
- Pemeriksaan browser menunjukkan alur tiga peran dan daftar pengajuan pada lebar tampilan sempit tanpa gulir horizontal. Dialog detail dapat ditutup dengan Escape.

Referensi bukti adalah teks, sehingga peninjau tetap bertanggung jawab memeriksa isi dokumen. Studi kasus ini memakai satu organisasi simulasi dan tidak mengukur hasil evaluasi model atau kinerja tim layanan pelanggan.
