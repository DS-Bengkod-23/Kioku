# Spec Frontend: Rekam Langsung di Browser

Untuk: Helena (frontend). Pasangannya: `rekam-langsung-spec-backend.md` (Audi). Kontrak API di bawah mengikuti spec backend; kalau berbeda, spec backend yang benar.

## Problem Statement

Untuk menghasilkan notulen, organizer harus merekam dengan aplikasi lain lalu mengunggah file. Langkahnya banyak, file dari HP bisa besar, dan upload satu file besar yang gagal berarti mengulang dari awal.

## Solution

Di bagian "Upload Rekaman" pada halaman detail meeting (hanya untuk organizer), ditambahkan pilihan **Rekam di sini** di samping unggah file. Organizer memilih jenis rapat, menekan Rekam, dan halaman merekam serta mengirim potongan audio kecil secara berkala. Setelah Selesai, tampilan beralih ke status pemrosesan yang sudah ada.

## User Stories

1. Sebagai organizer, saya ingin tombol Rekam di samping unggah file, agar bisa memilih cara yang cocok.
2. Sebagai organizer rapat tatap muka, saya ingin memilih "Rapat tatap muka" dan merekam lewat mikrofon, agar cukup menaruh perangkat di meja.
3. Sebagai organizer rapat online, saya ingin memilih "Rapat online" lalu membagikan tab rapat beserta audionya, agar suara peserta lain ikut terekam bersama suara saya.
4. Sebagai organizer, saya ingin petunjuk singkat sebelum membagikan tab ("Pilih tab rapat dan centang Bagikan audio tab"), agar tidak salah pilih.
5. Sebagai organizer, saya ingin pesan jelas kalau audio tab tidak ikut dibagikan, dengan pilihan mencoba lagi atau lanjut hanya dengan mikrofon, agar tidak merekam hening tanpa sadar.
6. Sebagai organizer, saya ingin pilihan "Rapat online" disembunyikan di browser yang tidak mendukung audio tab, dengan penjelasan, agar tidak menemui tombol yang tidak berfungsi.
7. Sebagai organizer, saya ingin seluruh fitur rekam disembunyikan di browser yang tidak bisa merekam, dengan tetap tersedianya unggah file, agar tidak ada jalan buntu.
8. Sebagai organizer, saya ingin petunjuk jelas kalau izin mikrofon ditolak, agar tahu cara mengaktifkannya.
9. Sebagai organizer, saya ingin penghitung waktu dan indikator merekam yang jelas, agar tahu rekaman sedang berjalan.
10. Sebagai organizer, saya ingin batas durasi terlihat dan rekaman berhenti otomatis di batasnya (dari konfigurasi server), agar tidak terkejut.
11. Sebagai organizer, saya ingin tombol Selesai dengan konfirmasi, agar tidak mengakhiri rapat karena salah ketuk.
12. Sebagai organizer, saya ingin audio terkirim otomatis selama merekam, tanpa menunggu di akhir.
13. Sebagai organizer, saya ingin rekaman tetap berjalan dan terkirim ulang otomatis saat koneksi sempat putus, dengan keterangan "mengirim ulang", agar tidak kehilangan bagian rapat.
14. Sebagai organizer, saya ingin peringatan sebelum menutup atau memuat ulang tab selama merekam atau saat masih ada potongan belum terkirim, agar tidak tidak sengaja mengakhiri rekaman.
15. Sebagai organizer di HP, saya ingin layar tetap menyala selama merekam dan peringatan "jangan kunci layar dan colokkan charger", agar rekaman tidak berhenti.
16. Sebagai organizer di HP, saya ingin mode layar gelap dengan penghitung waktu besar, agar hemat baterai tanpa mengunci layar.
17. Sebagai organizer, saya ingin diberi tahu kalau berbagi tab dihentikan di tengah rekaman, dengan rekaman mikrofon tetap berjalan, agar tahu suara peserta lain tidak lagi terekam.
18. Sebagai organizer, saya ingin pesan jelas kalau sudah ada rekaman sebelumnya yang menggantung, dengan tombol "Proses rekaman sebelumnya", agar bisa pulih setelah tab crash.
19. Sebagai organizer, saya ingin setelah Selesai melihat "Menggabungkan rekaman" lalu tampilan status pemrosesan yang sama seperti setelah upload, agar alurnya konsisten.
20. Sebagai organizer, saya ingin pesan error yang jelas dan tombol coba lagi kalau penggabungan gagal, agar tidak bingung.
21. Sebagai peserta, saya tidak melihat fitur rekam sama sekali, agar tidak ada tombol yang tidak boleh saya pakai.
22. Sebagai pengguna pembaca layar, saya ingin status rekaman diumumkan dan kontrol punya label, agar fitur ini bisa dipakai tanpa melihat layar.
23. Sebagai developer, saya ingin panjang potongan dan batas durasi diambil dari `useAppConfig()`, agar tidak ditulis sebagai konstanta.

## Implementation Decisions

**Kontrak yang dipakai** (rincian di spec backend)
- Mulai sesi: `POST /api/v1/meetings/{id}/recording/sessions` dengan `mime_type`. Kirim potongan: `PUT .../sessions/{session_id}/chunks/{index}` dengan byte audio. Selesai: `POST .../sessions/{session_id}/finish` dengan `total_chunks`. Status: `GET .../sessions/{session_id}` (status `recording`, `finalizing`, `finalized`, `failed`, `abandoned`).
- Konfigurasi baru di `GET /api/v1/config`: panjang potongan (detik) dan batas durasi rekaman (jam). Tipe `AppConfig` dan tipe permintaan/respons ditambahkan di berkas tipe bersama. Interval polling memakai `recording_poll_interval_seconds` yang sudah ada.
- Pemetaan error: 400 tipe audio ditolak, 403 bukan organizer, 409 (rekaman sebelumnya masih diproses AI, sesi aktif sudah ada, atau potongan hilang), 413 melewati batas. Pesan memakai `extractApiError()`. Untuk 409 sesi aktif, respons memuat `session_id` sehingga tombol "Proses rekaman sebelumnya" memanggil Selesai untuk sesi itu.

**Perilaku**
- Pilihan Rekam hidup di bagian Upload Rekaman yang sudah ada, dengan syarat tampil yang sama dengan area upload (organizer, belum ada proses berjalan). Setelah Selesai, tampilan beralih ke komponen status pemrosesan yang sudah ada.
- Sumber audio: mikrofon (tatap muka) atau mikrofon digabung audio tab (rapat online). Penggabungan dilakukan di browser sehingga server menerima satu aliran. Pilih tipe rekaman pertama yang didukung browser dari daftar (WebM, MP4, Ogg) dan kirim ke backend saat memulai sesi.
- Rekaman dipotong tiap `recording_chunk_seconds`. Potongan dikirim berurutan satu per satu dengan nomor indeks. Potongan yang gagal dikirim tetap di antrean di memori dan dicoba ulang dengan jeda bertambah. Selesai hanya dikirim setelah semua potongan terkonfirmasi, dengan `total_chunks` yang benar. Kalau backend menjawab 409 dengan indeks yang hilang, kirim ulang indeks itu.
- Layar dijaga tetap menyala dengan Wake Lock selama merekam. Mode layar gelap hanyalah lapisan hitam dengan penghitung waktu di atas halaman, bukan penguncian layar.
- Berhenti otomatis di batas durasi. Kalau backend menolak potongan dengan 413, hentikan rekaman, selesaikan sesi dengan potongan yang sudah ada, dan beri tahu user.
- Setelah Selesai, polling status sesi (interval dari konfigurasi) sampai `finalized`, lalu invalidasi `["meeting", id]` dan `["recording-status", id]` supaya alur status rekaman yang sudah ada mengambil alih. Kalau `failed`, tampilkan pesan dan tombol coba lagi (memanggil Selesai lagi).
- Dukungan browser: audio tab hanya ada di Chrome dan Edge desktop. Di HP dan browser lain, tawarkan hanya mode tatap muka. Kalau browser sama sekali tidak mendukung perekaman, sembunyikan fitur ini dan biarkan unggah file.
- Semua teks antarmuka berbahasa Indonesia.

## Testing Decisions

- Frontend belum punya test runner (hanya skrip `lint`), jadi spec ini tidak mewajibkan menambahkannya. Tes yang baik di sini adalah verifikasi perilaku terlihat, bukan struktur komponen.
- Syarat selesai: `next lint` dan build tanpa error, tipe baru konsisten dengan kontrak, dan daftar periksa manual lulus.
- Daftar periksa manual (backend asli): rekam mikrofon di Chrome desktop, rekam rapat online dengan audio tab di Chrome dan Edge, Firefox dan Safari menampilkan hanya mode tatap muka, izin mikrofon ditolak, berbagi tab tanpa audio, berbagi tab dihentikan di tengah, jaringan dimatikan lalu dinyalakan lagi lewat DevTools (potongan terkirim ulang dan rekaman lengkap), tab ditutup di tengah (peringatan muncul, dan setelah batas waktu sesi rekaman tetap diproses), sesi menggantung ditawarkan untuk diproses, batas durasi tercapai, HP Android dengan layar menyala dan mode layar gelap, dan iPhone (hanya mikrofon, layar harus menyala).
- Prior art: `useRecordingStatus` (pola polling dengan konfigurasi dan invalidasi), `useUploadRecording`, dan `UploadZone` (pola validasi dengan konfigurasi dan toast).

## Out of Scope

- Pause dan resume.
- Merekam saat layar HP mati (batas platform web).
- Melanjutkan sesi yang sama setelah crash. Hanya bisa memproses yang sudah terkirim.
- Transkrip live saat merekam.
- Bot yang join rapat online.
- Penyimpanan audio di perangkat sebagai cadangan lokal.
- Merekam oleh peserta selain organizer.

## Further Notes

- Bangun dengan data tiruan lebih dulu: urutan permintaan di atas cukup untuk membangun seluruh alur sebelum backend siap.
- Audio dari Zoom atau Teams desktop tidak bisa ditangkap lewat browser di semua sistem operasi. Di Mac tidak bisa. Petunjuk di layar sebaiknya menyarankan membuka rapat di tab browser.
