# Spec Backend & AI: Rekam Langsung di Browser

Untuk: Audi (backend dan AI eng). Pasangannya: `rekam-langsung-spec-frontend.md` (Helena). Kontrak API di bawah adalah satu-satunya hal yang dibagi kedua sisi.

## Problem Statement

Untuk menghasilkan notulen, organizer harus merekam rapat dengan aplikasi lain, lalu mengunggah file hasilnya. Itu langkah tambahan yang mudah terlupa, file dari HP bisa besar, dan upload satu file besar yang gagal di koneksi buruk berarti seluruh rekaman harus diulang dari awal.

## Solution

Di halaman detail meeting, organizer menekan **Rekam**. Browser merekam dan mengirim potongan audio kecil secara berkala. Saat organizer menekan **Selesai**, server menggabung potongan, mengubahnya ke format yang diizinkan, dan menyerahkannya ke pipeline yang sama dengan upload manual. Kalau rekaman terputus di tengah (tab tertutup, baterai habis), bagian yang sudah terkirim tetap diproses menjadi notulen.

## User Stories

1. Sebagai organizer, saya ingin merekam rapat langsung dari halaman meeting, agar tidak perlu aplikasi perekam dan upload manual.
2. Sebagai organizer, saya ingin rekaman rapat tatap muka diambil dari mikrofon perangkat, agar cukup menaruh HP atau laptop di meja.
3. Sebagai organizer rapat online, saya ingin suara peserta lain dan suara saya sendiri terekam dalam satu rekaman, agar notulen memuat semua pembicara.
4. Sebagai organizer, saya ingin audio terkirim sedikit demi sedikit selama merekam, agar koneksi yang sempat putus tidak menghilangkan seluruh rekaman.
5. Sebagai organizer, saya ingin rekaman yang terputus (tab tertutup, baterai habis) tetap diproses dari bagian yang sudah terkirim, agar usaha rapat tidak sia-sia.
6. Sebagai organizer, saya ingin menekan Selesai dan melihat status pemrosesan yang sama seperti setelah upload, agar tampilannya konsisten.
7. Sebagai organizer, saya ingin dua tab atau perangkat tidak bisa merekam meeting yang sama bersamaan, agar rekaman tidak bercampur.
8. Sebagai organizer yang tab-nya baru crash, saya ingin bisa memproses rekaman sebelumnya yang masih menggantung, agar tidak harus menunggu batas waktu.
9. Sebagai organizer, saya ingin ditolak dengan pesan jelas kalau rekaman sebelumnya masih diproses AI, sama seperti upload.
10. Sebagai peserta (bukan organizer), saya tidak boleh bisa memulai atau mengirim rekaman, agar hanya organizer yang menentukan rekaman rapat.
11. Sebagai organizer, saya ingin batas durasi dan ukuran yang sama dengan upload manual berlaku untuk rekam langsung, agar aturannya tidak membingungkan.
12. Sebagai organizer, saya ingin rekaman yang melewati batas dihentikan dengan pesan jelas dan bagian sebelumnya tetap diproses, agar tidak kehilangan apa pun.
13. Sebagai organizer, saya ingin rekaman hasil rekam langsung mengunci absensi seperti upload, agar rapat dianggap selesai dengan cara yang sama.
14. Sebagai organizer, saya ingin merekam ulang menggantikan hasil proses lama sama seperti upload pengganti, agar tidak ada dua perilaku berbeda.
15. Sebagai organizer, saya ingin kegagalan penggabungan atau konversi dilaporkan dengan pesan jelas dan bisa dicoba ulang, agar rekaman yang sudah terkirim tidak hilang.
16. Sebagai operator, saya ingin panjang potongan, batas ukuran potongan, batas waktu sesi terlantar, dan kualitas audio hasil diatur lewat `.env`, agar bisa disesuaikan tanpa mengubah kode.
17. Sebagai operator, saya ingin potongan sementara dibersihkan otomatis, agar penyimpanan tidak penuh sisa sesi yang gagal.
18. Sebagai operator, saya ingin penggabungan dan konversi berjalan di worker Celery yang sudah ada, agar tidak butuh container baru.
19. Sebagai developer, saya ingin rekam langsung dan upload manual memakai satu jalur penyimpanan hasil, agar validasi, penggantian, dan penguncian absensi tidak terduplikasi.
20. Sebagai developer, saya ingin konversi audio berada di balik satu batas yang bisa diganti di tes, agar tes backend tidak butuh ffmpeg.
21. Sebagai developer, saya ingin frontend mengambil panjang potongan dan batas durasi dari `GET /api/v1/config`, agar nilainya tidak diduplikasi.

## Implementation Decisions

**Kontrak API** (semua memakai autentikasi Bearer, hanya organizer meeting itu):
- **Mulai sesi:** `POST /api/v1/meetings/{meeting_id}/recording/sessions`. Request: `mime_type` yang dipilih browser. Respons 201: `session_id` dan `status`. Ditolak: 403 bukan organizer, 404 meeting tidak ada atau di-soft-delete, 400 tipe audio di luar daftar yang didukung (WebM, Ogg, MP4), 409 kalau rekaman sebelumnya masih diproses AI (pesan yang sama dengan upload), dan 409 kalau sudah ada sesi aktif untuk meeting itu. Respons 409 sesi aktif memuat `session_id` dan jumlah potongan yang sudah diterima supaya frontend bisa menawarkan memprosesnya.
- **Kirim potongan:** `PUT /api/v1/meetings/{meeting_id}/recording/sessions/{session_id}/chunks/{index}` dengan badan berupa byte audio mentah. Idempoten: mengirim ulang indeks yang sama menimpa. Respons memuat jumlah potongan yang tersimpan. Ditolak: 409 sesi tidak lagi `recording`, 413 potongan melewati batas ukuran atau total melewati batas upload, dan 400 potongan kosong atau indeks di luar rentang yang masuk akal untuk batas durasi.
- **Selesai:** `POST /api/v1/meetings/{meeting_id}/recording/sessions/{session_id}/finish` dengan `total_chunks`. Backend memeriksa indeks 0 sampai total-1 semuanya ada. Kalau ada yang hilang: 409 dengan daftar indeks yang hilang supaya frontend mengirim ulang. Kalau lengkap: 202, status `finalizing`, dan task finalize diantrekan. Memanggilnya lagi pada sesi yang sudah `finalizing` atau `finalized` tidak membuat pekerjaan ganda, dan pada sesi `failed` memicu percobaan ulang.
- **Status sesi:** `GET .../sessions/{session_id}` mengembalikan `status` (`recording`, `finalizing`, `finalized`, `failed`, `abandoned`), jumlah potongan, dan `error_message`. Setelah `finalized`, endpoint status rekaman yang sudah ada mengambil alih tanpa perubahan.
- Format error tetap `{"detail": "..."}` berbahasa Indonesia.

**Penyimpanan status sesi**
- Satu tabel baru untuk sesi rekaman: meeting, user, tipe audio, status, jumlah potongan, waktu terakhir ada aktivitas, pesan error, dan waktu dibuat dan selesai. Kolom status dibuat sebagai teks biasa agar tidak memicu masalah tipe enum PostgreSQL di migrasi. Kalau tetap memakai enum, ikuti pola `ENUM(create_type=False)` yang sudah didokumentasikan.
- Aturan "satu sesi aktif per meeting" ditegakkan database (batasan unik pada sesi yang berstatus `recording` atau `finalizing`), bukan hanya pemeriksaan di kode, karena dua tab bisa memulai bersamaan.
- Potongan disimpan sementara di storage (MinIO) dengan awalan khusus per sesi, lewat layanan storage yang sudah ada. Satu potongan kecil, jadi aman dibaca utuh ke memori.

**Finalize (task Celery)**
- Mengambil potongan secara berurutan, menggabungkannya **byte demi byte** ke satu berkas sementara, lalu mengonversi sekali ke m4a (AAC). Potongan berasal dari satu aliran MediaRecorder dan hanya potongan pertama yang berisi header, jadi tiap potongan tidak boleh dikonversi sendiri-sendiri.
- Parameter hasil (mono, laju sampel, bitrate) dipilih untuk ucapan, bukan musik, supaya file kecil, dan nilainya diatur di `.env`.
- Hasil konversi diserahkan ke **satu jalur penyimpanan hasil yang dipakai bersama dengan upload manual**: validasi durasi dan ukuran, batas ukuran provider OpenAI, penggantian hasil proses lama, penguncian absensi, pembuatan baris rekaman berstatus `queued`, penanganan dua permintaan serentak, dan pengantrean `process_recording`. Upload manual yang sekarang dipindah ke jalur bersama itu tanpa mengubah perilakunya, dan tes yang ada harus tetap hijau.
- Kalau gagal (misalnya rekaman lama ternyata sedang diproses atau konversi gagal), sesi menjadi `failed` dengan pesan jelas dan potongan dipertahankan untuk percobaan ulang selama masa simpan yang diatur di `.env`.
- Berkas sementara selalu dihapus, dan potongan dihapus setelah sukses.

**Sesi terlantar**
- Satu task berkala (interval dari `.env`) lewat Celery beat menandai sesi `recording` yang tidak menerima potongan baru selama batas waktu sebagai `abandoned`. Kalau punya setidaknya satu potongan, ia difinalisasi dari **potongan berurutan yang tidak bolong** dari indeks 0. Potongan setelah celah dibuang karena menggabungkan potongan yang bolong bisa merusak berkas. Kalau tidak punya potongan, sesinya dibuang.
- Task yang sama membersihkan potongan sesi `failed` yang melewati masa simpan.

**Batas**
- Total byte yang diterima per sesi dibatasi oleh `MAX_UPLOAD_SIZE_MB`, ukuran satu potongan oleh setelan baru, dan jumlah potongan oleh `MAX_AUDIO_DURATION_HOURS` dengan sedikit toleransi. Hasil konversi tetap melewati validasi durasi dan ukuran yang sama dengan upload.

**Konfigurasi**
- Setelan baru, masing-masing dengan default di `config.py` dan didokumentasikan di `.env.example`: panjang potongan (detik), batas ukuran potongan, batas waktu sesi terlantar (menit), masa simpan sesi gagal (jam), interval pembersihan, serta laju sampel dan bitrate hasil.
- Frontend membutuhkan **panjang potongan** dan **batas durasi rekaman**. Keduanya ditambahkan ke `PublicConfigResponse`, router config, dan tes yang mengunci daftar field-nya. Batas durasi belum ada di config publik, jadi perlu ditambahkan.

**Yang tidak disentuh:** fungsi ML (signature dibekukan), enum `ProcessingStatus`, dan pipeline `process_recording`. Konversi berjalan di backend (worker), bukan di `ml/`.

## Testing Decisions

- Tes yang baik hanya memeriksa perilaku yang terlihat dari luar: status HTTP, isi respons, baris yang terbentuk, dan task yang diantrekan. Tes tidak memeriksa nama fungsi internal.
- **Seam utama (sudah ada):** alur HTTP lewat fixture `client`, `make_user`, `make_meeting`, dan `auth_headers`. Storage diganti dengan fungsi palsu lewat `monkeypatch`, seperti tes rekaman yang ada, dan `.delay` Celery ditangkap.
- **Seam baru (satu-satunya):** batas konversi audio, diganti objek palsu di tes. Alasannya, tes berjalan di container `backend-api` yang tidak punya ffmpeg (ffmpeg hanya ada di image worker).
- Task finalize dan task sesi terlantar dipanggil langsung di tes, tanpa menunggu worker sungguhan.
- Kasus yang diuji: alur lengkap mulai, kirim, selesai, dan finalize sampai baris rekaman `queued` dan `process_recording` diantrekan, serta absensi terkunci. Lalu pengiriman ulang potongan yang sama, potongan hilang menghasilkan 409 dengan daftar indeks, bukan organizer 403, rekaman sebelumnya sedang diproses 409, sesi aktif kedua 409 dengan info sesi, batas ukuran dan jumlah potongan 413, penggantian rekaman lama membersihkan hasil lama (sama dengan upload pengganti), sesi terlantar difinalisasi dari potongan berurutan, sesi terlantar tanpa potongan dibuang, potongan setelah celah tidak ikut, dan pembersihan sesi gagal.
- Tes regresi: seluruh tes upload dan rekaman yang ada tetap lulus setelah jalur penyimpanan hasil dipindah ke jalur bersama.
- Tes konfigurasi: `test_env_example` dan tes config publik diperbarui.
- Konversi ffmpeg yang sebenarnya diverifikasi sekali secara manual di container worker dengan rekaman WebM, MP4, dan Ogg asli, karena tes otomatis memakai konverter palsu.
- Prior art: tes rekaman dan notulen (penggantian dan penghapusan), tes visibilitas notulen (pola `client`), tes config publik, dan tes `.env.example`.

## Out of Scope

- Transkrip live saat rapat berjalan.
- Melanjutkan sesi yang sama setelah crash. Rekaman baru berarti sesi baru.
- Pause dan resume.
- Bot yang join rapat online (ditunda).
- Perekaman oleh peserta selain organizer.
- Rekaman saat layar HP mati (batas platform web).
- BYOK, Cartesia, dan chatbot (spec terpisah).

## Further Notes

- Rekaman Chrome dan Edge berformat WebM, Safari MP4, dan Firefox Ogg. Backend tidak boleh mengasumsikan satu format.
- Urutan kerja yang disarankan: tes dan endpoint dengan konverter palsu lebih dulu, lalu pemindahan upload manual ke jalur bersama (dengan tes regresi), lalu task finalize dan sesi terlantar, lalu verifikasi ffmpeg manual.
- Frontend tidak bisa mulai tanpa kontrak di atas. Kontrak ini bisa dikunci lebih dulu lewat tes endpoint.
