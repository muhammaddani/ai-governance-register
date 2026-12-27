# AI Governance Register

Sistem informasi untuk tim operasi, risiko, dan audit yang perlu mendata penggunaan AI, memeriksa kontrol, dan mendokumentasikan keputusan sebelum penggunaan disetujui. Setiap pengajuan menyimpan tujuan, unit pemilik, klasifikasi data, tingkat otomatisasi, dampak pada orang, dan tanggal peninjauan kembali.

[Coba demo publik](https://muhammaddani.github.io/ai-governance-register/) · [Studi kasus dengan screenshot dan arsitektur](docs/case-study/) · [Pemeriksaan dan deployment](https://github.com/muhammaddani/ai-governance-register/actions)

Panduan [deployment backend v1](deploy/) mencakup HTTPS, pengelolaan akun terpisah, penyimpanan persisten, dan pengujian setelah restart.

Demo menyediakan tiga tombol peran dan empat pengajuan fiktif. Gunakan **Ganti peran** untuk meneruskan pengajuan yang sama saat berpindah antara Pengaju, Peninjau, dan Auditor. Aturan risiko dan persetujuan berjalan dari modul Rust yang dikompilasi ke WebAssembly. Data demo disimpan untuk tab itu melalui `sessionStorage` dan akan kembali ke kasus awal ketika tab ditutup atau data demo diatur ulang. Gunakan mode `serve` untuk mode organisasi dengan akun terpisah dan database persisten.

**English overview.** An AI governance register for risk, operations, and audit teams. Try a cross-role approval workflow, withdraw outdated evidence with a recorded reason, and replay exported audit cases to check their consistency. The browser demo and the Axum server share the same Rust rules. The interface is in Indonesian.

## Mengapa proyek ini

OECD memperkirakan sekitar 20% perusahaan dengan minimal 10 pekerja dan 52% perusahaan besar telah menggunakan AI pada 2025. Di Indonesia, Komdigi sedang menyiapkan rancangan Perpres Peta Jalan AI dan Etika AI, dengan perhatian pada perlindungan data, transparansi, dan pengawasan manusia. Register ini mendemokan satu proses kerja yang mendukung kebutuhan tersebut. [OECD Digital Economy and Society Outlook 2026](https://www.oecd.org/en/publications/oecd-digital-economy-and-society-outlook-2026_022ed474-en/full-report/digital-technology-diffusion-and-the-economy_b355e780.html) · [Komdigi](https://www.komdigi.go.id/berita/siaran-pers/detail/meutya-hafid-dan-josephine-teo-sepakat-kepercayaan-digital-jadi-fondasi-inovasi-dan-pertumbuhan-ekonomi)

## Menjalankan demo lokal dengan server Rust

```sh
cargo run --locked -- demo
```

Buka [http://127.0.0.1:3085](http://127.0.0.1:3085). Halaman masuk menyediakan tombol akun demo untuk setiap peran. Mode demo mengisi empat pengajuan fiktif pada database baru di `data/demo.redb`.

| Peran | Yang bisa dilakukan |
| --- | --- |
| Pengaju | Membuat pengajuan, mengubah draf sendiri, menambahkan atau menarik referensi bukti dengan alasan, dan mengirim pengajuan untuk ditinjau. |
| Peninjau | Meninjau pengajuan, meminta revisi, menyetujui atau menolak dengan alasan, serta membuka peninjauan ulang atau mengakhiri penggunaan yang telah disetujui. |
| Auditor | Membaca register, memeriksa riwayat langsung dari kasus, serta mengunduh atau memverifikasi paket audit JSON. |

### Contoh peninjauan

1. Sebagai pengaju, buat kasus asisten AI yang merangkum dokumen pelanggan. Pilih data terbatas, isi tujuan penggunaan, lalu ajukan.
2. Sebagai peninjau, buka kasus dan lihat kontrol yang wajib dipenuhi. Kembalikan pengajuan disertai catatan revisi.
3. Sebagai pengaju, masukkan referensi untuk perlindungan data, pengawasan manusia, dan evaluasi. Jika referensi salah, pilih **Tarik bukti** dan isi alasannya. Tambahkan rujukan yang benar, lalu ajukan ulang.
4. Sebagai peninjau, catat alasan persetujuan dan tanggal tinjau ulang. Sebagai auditor, buka kasus yang sama dan pilih **Periksa riwayat** untuk verifikasi langsung, atau **Unduh jejak audit** untuk menyimpan paketnya.
5. Di dashboard auditor, buka **Verifikasi audit** dan pilih berkas yang baru diunduh. Hasilnya menunjukkan nomor pengajuan, jumlah revisi yang diperiksa, status akhir, dan risiko. Untuk uji negatif dengan data demo, ubah status akhir pada salinan berkas. Pemeriksaan akan menemukan perbedaan.

### Aturan risiko

Risiko dihitung dengan aturan yang bisa ditelusuri. Risiko akhir adalah yang tertinggi dari dua bagian ini.

| Data dan otonomi | Risiko |
| --- | --- |
| Data terbatas, atau tindakan otomatis ke sistem luar | Tinggi |
| Data internal tanpa tindakan eksternal | Sedang |
| Data publik tanpa tindakan eksternal | Rendah |

| Dampak pada orang | Risiko |
| --- | --- |
| Infrastruktur penting | Tinggi |
| AI memengaruhi atau menentukan keputusan tentang seseorang, di bidang sensitif atau dengan kelompok rentan | Tinggi |
| Hanya salah satu: AI memengaruhi atau menentukan keputusan tentang seseorang, bidang sensitif, atau kelompok rentan | Sedang |
| Bidang sensitif dan kelompok rentan, tetapi hanya tugas persiapan | Sedang |
| Tidak satu pun | Rendah |

Bidang sensitif mengikuti [Annex III EU AI Act](https://ai-act-service-desk.ec.europa.eu/en/ai-act/annex-3): ketenagakerjaan, pendidikan, kredit dan asuransi, kesehatan dan layanan publik, biometrik, infrastruktur penting, serta penegakan hukum dan peradilan. Bidang kesehatan dibuat lebih luas daripada Annex III, sedangkan aturan kelompok rentan dan risiko sedang adalah pilihan proyek ini. Hasilnya membantu penyaringan awal dan bukan penilaian hukum.

Pengajuan yang dibuat sebelum pertanyaan dampak tersedia tetap memakai risiko lamanya dan ditandai "Belum dinilai dengan aturan baru". Pertanyaan itu harus dijawab sebelum pengajuan diubah atau diajukan. Paket audit lama tetap bisa diverifikasi, dan hasilnya menyebutkan bahwa aturan lama yang dipakai.

Risiko sedang memerlukan bukti perlindungan data. Risiko tinggi juga memerlukan bukti pengawasan manusia dan evaluasi. Peninjau menentukan keputusan akhir.

## Cara kerja

```mermaid
flowchart LR
    UI[Antarmuka web] --> A[API Axum]
    UI --> W[Demo WebAssembly]
    A --> R[Aturan domain dan verifikasi audit di Rust]
    W --> R
    A --> D[(Kasus dan riwayat audit di redb)]
    W --> S[(Penyimpanan per tab)]
```

Server menyimpan perubahan kasus dan riwayat dalam satu transaksi. Nomor revisi mencegah tindakan dari halaman lama menimpa perubahan yang lebih baru. Kata sandi di-hash dengan Argon2 dan sesi kedaluwarsa setelah delapan jam. Database tetap ada saat server dimulai ulang, sementara sesi disimpan di memori server.

Setelah lima percobaan masuk yang gagal dalam 15 menit, akun itu tidak bisa dipakai untuk masuk sampai 15 menit sejak kegagalan pertama, meskipun kata sandinya benar. Sesi yang sudah terbuka tetap berjalan. Hitungannya disimpan di memori dan hilang saat server dimulai ulang. Nama yang tidak terdaftar mendapat jawaban yang sama, dalam waktu yang setara, supaya tidak ketahuan akun mana yang ada.

Mode `serve` menjalankan register lokal dengan database `data/register.redb`. Gunakan `AI_REGISTER_PASSWORD` untuk memasok kata sandi ke proses `add-user`, lalu hapus variabel itu setelah akun dibuat.

```sh
cargo run --locked -- add-user admin-risiko reviewer "Tim Risiko"
cargo run --locked -- serve
```

`AI_REGISTER_DB` dan `AI_REGISTER_PORT` dapat mengubah lokasi database dan port. Versi ini dirancang untuk satu organisasi di lingkungan lokal. Bukti disimpan sebagai referensi dokumen. Riwayat audit dilindungi oleh aturan aplikasi, dengan asumsi operator mesin tepercaya.

### Memeriksa paket audit secara mandiri

```sh
cargo run --locked -- verify-audit ai-register-5.json
```

Pemeriksa menjalankan ulang tindakan dari revisi pertama, menerapkan aturan peran dan kontrol, memastikan waktunya berurutan dan pengaju tidak memutuskan pengajuannya sendiri, lalu membandingkan setiap peristiwa, kasus akhir, dan risiko dengan isi paket. Pada demo publik, pemeriksaan file sepenuhnya berjalan di browser. Pada mode organisasi, auditor dapat memeriksanya melalui server lokal atau perintah di atas. Hasil membuktikan konsistensi internal paket. Pembuktian asal dan keaslian berkas memerlukan tanda tangan atau sumber tepercaya tersendiri.

## Verifikasi

Jalankan dari direktori proyek dengan Python 3.9 atau lebih baru. Pada Windows, gunakan akhiran `.exe` pada path biner.

```sh
cargo test --locked
cargo build --locked
python scripts/verify_workflow.py target/debug/ai-governance-register
```

`cargo test` menguji aturan risiko, izin tiap peran, syarat persetujuan, pemeriksaan paket audit, penyimpanan riwayat, dan batas percobaan masuk. Skrip Python menguji alur lengkap lewat HTTP.

Skenario HTTP mencakup hak akses ketiga peran, bukti wajib, revisi kedaluwarsa, persetujuan, ekspor audit, batas percobaan masuk, dan peninjauan ulang setelah server dimulai ulang. Pengujian WebAssembly memeriksa perpindahan peran, pemulihan data di tab yang sama, dan isolasi antara dua sesi demo.

```sh
rustup target add wasm32-unknown-unknown
cargo rustc --locked --release --lib --target wasm32-unknown-unknown --crate-type cdylib
python scripts/build_demo.py
node scripts/verify_sandbox.mjs
```

### Membuka biner demo dari workspace Windows ini

Biner Linux hasil build lokal bisa dijalankan melalui WSL di komputer pengembangan ini. Jalankan perintah berikut di PowerShell, lalu buka alamat demo yang tercetak.

```powershell
wsl.exe --distribution docker-desktop --exec /bin/sh -c 'cd /mnt/host/e/github/ai-governance-register && exec ./target/x86_64-unknown-linux-musl/release/ai-governance-register demo'
```

## Lisensi

[MIT](LICENSE) © [Muhammad Dani Noar](https://github.com/muhammaddani)
