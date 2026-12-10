# AI Governance Register

Sistem informasi untuk tim operasi, risiko, dan audit yang perlu mendata penggunaan AI, memeriksa kontrol, dan mendokumentasikan keputusan sebelum penggunaan disetujui. Setiap pengajuan menyimpan tujuan, unit pemilik, klasifikasi data, tingkat otomatisasi, dan tanggal peninjauan kembali.

[Coba demo publik](https://muhammaddani.github.io/ai-governance-register/) · [Pemeriksaan dan deployment](https://github.com/muhammaddani/ai-governance-register/actions)

Demo menyediakan tiga tombol peran dan empat pengajuan fiktif. Gunakan **Ganti peran** untuk meneruskan pengajuan yang sama saat berpindah antara Pengaju, Peninjau, dan Auditor. Aturan risiko dan persetujuan berjalan dari modul Rust yang dikompilasi ke WebAssembly. Data demo disimpan untuk tab itu melalui `sessionStorage` dan akan kembali ke kasus awal ketika tab ditutup atau data demo diatur ulang. Gunakan mode `serve` untuk mode organisasi dengan akun terpisah dan database persisten.

## Mengapa proyek ini

OECD memperkirakan sekitar 20% perusahaan dengan minimal 10 pekerja dan 52% perusahaan besar telah menggunakan AI pada 2025. Di Indonesia, Komdigi sedang menyiapkan rancangan Perpres Peta Jalan AI dan Etika AI, dengan perhatian pada perlindungan data, transparansi, dan pengawasan manusia. Register ini mendemokan satu proses kerja yang mendukung kebutuhan tersebut. [OECD Digital Economy and Society Outlook 2026](https://www.oecd.org/en/publications/oecd-digital-economy-and-society-outlook-2026_022ed474-en/full-report/digital-technology-diffusion-and-the-economy_b355e780.html) · [Komdigi](https://www.komdigi.go.id/berita/siaran-pers/detail/meutya-hafid-dan-josephine-teo-sepakat-kepercayaan-digital-jadi-fondasi-inovasi-dan-pertumbuhan-ekonomi)

## Menjalankan demo lokal dengan server Rust

```sh
cargo run --locked -- demo
```

Buka [http://127.0.0.1:3085](http://127.0.0.1:3085). Halaman masuk menyediakan tombol akun demo untuk setiap peran. Mode demo mengisi empat pengajuan fiktif pada database baru di `data/demo.redb`.

| Peran | Yang bisa dilakukan |
| --- | --- |
| Pengaju | Membuat pengajuan, mengubah draf sendiri, menambahkan referensi bukti, dan mengirimnya untuk ditinjau. |
| Peninjau | Meninjau pengajuan, meminta revisi, menyetujui atau menolak dengan alasan, serta membuka peninjauan ulang atau mengakhiri penggunaan yang telah disetujui. |
| Auditor | Membaca register, melihat riwayat perubahan, dan mengunduh berkas audit JSON. |

### Contoh peninjauan

1. Sebagai pengaju, buat kasus asisten AI yang merangkum dokumen pelanggan. Pilih data terbatas, isi tujuan penggunaan, lalu ajukan.
2. Sebagai peninjau, buka kasus dan lihat kontrol yang wajib dipenuhi. Kembalikan pengajuan disertai catatan revisi.
3. Sebagai pengaju, masukkan referensi untuk perlindungan data, pengawasan manusia, dan evaluasi. Ajukan ulang.
4. Sebagai peninjau, catat alasan persetujuan dan tanggal tinjau ulang. Sebagai auditor, unduh riwayat tindakan dan periksa pelaku, waktu, serta revisinya.

Risiko dihitung dengan aturan yang bisa ditelusuri. Data terbatas atau tindakan otomatis ke sistem luar memicu risiko tinggi. Penggunaan data internal tanpa tindakan eksternal memicu risiko sedang. Penggunaan data publik tanpa tindakan eksternal dikelompokkan sebagai risiko rendah. Risiko sedang memerlukan bukti perlindungan data. Risiko tinggi juga memerlukan bukti pengawasan manusia dan evaluasi. Peninjau menentukan keputusan akhir.

## Cara kerja

```mermaid
flowchart LR
    A[Antarmuka web] --> B[API Axum]
    B --> C[Peran dan aturan peninjauan]
    C --> D[(Kasus dan riwayat audit di redb)]
    B --> E[Ekspor audit JSON]
```

Server menyimpan perubahan kasus dan riwayat dalam satu transaksi. Nomor revisi mencegah tindakan dari halaman lama menimpa perubahan yang lebih baru. Kata sandi di-hash dengan Argon2 dan sesi kedaluwarsa setelah delapan jam. Database tetap ada saat server dimulai ulang, sementara sesi disimpan di memori server.

Mode `serve` menjalankan register lokal dengan database `data/register.redb`. Gunakan `AI_REGISTER_PASSWORD` untuk memasok kata sandi ke proses `add-user`, lalu hapus variabel itu setelah akun dibuat.

```sh
cargo run --locked -- add-user admin-risiko reviewer "Tim Risiko"
cargo run --locked -- serve
```

`AI_REGISTER_DB` dan `AI_REGISTER_PORT` dapat mengubah lokasi database dan port. Versi ini dirancang untuk satu organisasi di lingkungan lokal. Bukti disimpan sebagai referensi dokumen. Riwayat audit dilindungi oleh aturan aplikasi, dengan asumsi operator mesin tepercaya.

## Verifikasi

Jalankan dari direktori proyek dengan Python 3.9 atau lebih baru. Pada Windows, gunakan akhiran `.exe` pada path biner.

```sh
cargo build --locked
python scripts/verify_workflow.py target/debug/ai-governance-register
```

Skenario HTTP mencakup hak akses ketiga peran, bukti wajib, revisi kedaluwarsa, persetujuan, ekspor audit, dan peninjauan ulang setelah server dimulai ulang. Pengujian WebAssembly memeriksa perpindahan peran, pemulihan data di tab yang sama, dan isolasi antara dua sesi demo.

```sh
rustup target add wasm32-unknown-unknown
cargo build --locked --release --lib --target wasm32-unknown-unknown
python scripts/build_demo.py
node scripts/verify_sandbox.mjs
```

### Membuka biner demo dari workspace Windows ini

Biner Linux hasil build lokal bisa dijalankan melalui WSL di komputer pengembangan ini. Jalankan perintah berikut di PowerShell, lalu buka alamat demo yang tercetak.

```powershell
wsl.exe --distribution docker-desktop --exec /bin/sh -c 'cd /mnt/host/e/github/ai-governance-register && exec ./target/x86_64-unknown-linux-musl/release/ai-governance-register demo'
```
