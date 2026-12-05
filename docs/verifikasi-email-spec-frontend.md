# Spec Frontend: Verifikasi Email

Untuk: Helena (frontend). Backend (Python dan Rust) sudah selesai di branch `feature/backend-rust-pipeline`. Kontrak API di bawah persis seperti yang dijawab server; kalau ada yang tidak cocok, kabari Audi.

## Problem Statement

Sampai sekarang, register dan ganti email di profil tidak pernah memeriksa bahwa alamat itu benar milik penggunanya. Akibatnya, siapa pun bisa mendaftar dengan email orang lain lalu:

- menerima undangan rapat yang ditujukan ke orang itu, termasuk notulen dan transkripnya;
- mengambil alih login Google orang itu, karena login Google menautkan otomatis ke akun dengan email yang sama.

## Solution

Backend sekarang meminta bukti kepemilikan email lewat tautan yang dikirim ke alamat itu:

- **Register**: akun dibuat, tetapi **belum bisa login** sampai tautan di email diklik.
- **Ganti email di profil**: email lama tetap berlaku. Email baru disimpan sebagai "menunggu konfirmasi" dan baru berlaku setelah tautan yang dikirim ke alamat baru diklik.
- **Login Google**: tidak berubah bagi pengguna. Google sudah membuktikan email, jadi akun Google langsung terverifikasi.

Frontend perlu tiga hal: layar "Cek email Anda" sesudah register, penanganan 403 di login, halaman publik baru `/verify-email/[token]`, dan tampilan "menunggu konfirmasi" di profil.

## Kontrak API

Base URL tetap `/api/v1`. Semua error tetap `{"detail": "..."}`, jadi `extractApiError()` bisa dipakai apa adanya.

### Endpoint baru (publik, tanpa login)

| Endpoint | Body | Jawaban |
|---|---|---|
| `POST /auth/verify-email/confirm` | `{"token": "<dari URL>", "password": "<password akun>"}` | **200** `{"detail": "Email berhasil diverifikasi"}` |
| | | **400** `{"detail": "Tautan verifikasi tidak valid atau sudah kedaluwarsa"}` |
| | | **400** `{"detail": "Password salah"}` (tautannya sah, password-nya bukan password akun ini) |
| | | **422** kalau `password` tidak dikirim |
| | | **429** `{"error": "..."}` kalau terlalu sering (batas per menit per IP, sama seperti login) |
| | | **400** `{"detail": "Email sudah terdaftar"}` (khusus ganti email: alamat tujuan keburu dipakai akun lain) |
| `POST /auth/verify-email/resend` | `{"email": "..."}` | **202** `{"detail": "Kalau email terdaftar dan belum diverifikasi, tautan verifikasi baru sudah dikirim"}` (selalu, apa pun emailnya) |
| | | **429** `{"error": "..."}` kalau terlalu sering (batas per menit per IP, sama seperti login) |

Catatan:

- **Kenapa butuh password:** tanpa itu, orang lain bisa mendaftar memakai email kita dengan password miliknya, lalu menunggu kita mengklik tautan di inbox kita sendiri. Akun jadi aktif dengan password dia, dan dia bisa login sebagai kita. Dengan password, mengklik tautan saja tidak cukup; yang mengonfirmasi harus juga yang membuat akunnya. Bonus: pemindai tautan di email kantor tidak bisa lagi mengaktifkan akun secara otomatis.
- Pemeriksaan tautan didahulukan: tautan yang sudah basi/tidak valid selalu menjawab "Tautan verifikasi tidak valid…", apa pun password yang diketik.
- `confirm` aman dikirim dua kali. Tautan yang sudah dipakai tetap **200** dengan pesan yang sama (password tidak dicek lagi, karena tidak ada yang berubah). Jangan tampilkan error untuk kasus ini.
- `resend` sengaja tidak memberi tahu apakah email terdaftar. Tampilkan pesan `detail` apa adanya.
- `resend` hanya untuk akun yang belum terverifikasi (alur register). Untuk mengirim ulang tautan **ganti email**, pakai `PATCH /auth/me` lagi dengan email yang sama (lihat bagian Profil).

### Perubahan pada endpoint lama

| Endpoint | Perubahan |
|---|---|
| `POST /auth/register` | Tetap **201** `{id, name, email}`, tetapi **tidak** berarti bisa login. Email verifikasi otomatis terkirim. Mendaftar ulang dengan email yang belum diverifikasi diperbolehkan (menimpa nama dan password, tautan lama jadi tidak berlaku). Email yang sudah terverifikasi tetap **400** `"Email sudah terdaftar"`. |
| `POST /auth/login` | Baru: **403** `{"detail": "Email belum diverifikasi"}` kalau password benar tetapi email belum diverifikasi. Password salah tetap 401 seperti biasa. |
| `GET /auth/me`, `PATCH /auth/me` | Ada field baru `pending_email: string \| null`, tepat setelah `email`. |
| `PATCH /auth/me` dengan `email` | `email` di jawaban **tetap email lama**. Email baru muncul di `pending_email`, dan tautan dikirim ke alamat baru. Email yang dipakai akun lain: **400** `"Email sudah terdaftar"`. Mengirim `email` sama dengan email sekarang membatalkan permintaan (`pending_email` jadi `null`). Akun yang belum punya password (hanya masuk lewat Google): **400** `"Akun ini belum punya password, padahal ganti email harus dikonfirmasi dengan password. Buat password dulu lewat Lupa password, lalu ganti email lagi."` |
| `POST /auth/google` | Tidak berubah. |
| `POST /auth/reset-password/confirm` | Tidak berubah. Sebagai efek samping, menyetel password lewat tautan reset juga menandai email terverifikasi (tautan itu juga dikirim ke email tersebut). |

### Tautan di email

`{APP_BASE_URL}/verify-email/{token}`, misalnya `http://localhost:3000/verify-email/eyJhbGciOi...`. Token berlaku 24 jam (setting server `EMAIL_VERIFICATION_TOKEN_EXPIRE_MINUTES`; tidak perlu ditampilkan atau di-hardcode).

## User Stories

1. Sebagai pendaftar baru, setelah menekan Daftar saya ingin melihat layar "Cek email Anda" yang menyebut alamat email saya, agar tahu langkah berikutnya.
2. Sebagai pendaftar yang belum menerima email, saya ingin tombol "Kirim ulang tautan" di layar itu, agar tidak perlu mendaftar ulang.
3. Sebagai pendaftar yang salah ketik email, saya ingin bisa kembali ke form register, agar bisa mendaftar dengan alamat yang benar.
4. Sebagai pengguna yang mencoba login sebelum verifikasi, saya ingin pesan "Email Anda belum diverifikasi" beserta tombol kirim ulang, bukan pesan "password salah".
5. Sebagai pengguna yang mengklik tautan di email, saya ingin cukup memasukkan password akun saya untuk menyelesaikan verifikasi, tanpa harus login.
6. Sebagai pengguna yang tautannya kedaluwarsa, saya ingin form kirim ulang di halaman yang sama.
7. Sebagai pengguna yang mengganti email di profil, saya ingin tahu bahwa email baru belum berlaku sampai saya mengklik tautan, agar tidak bingung kenapa email lama masih tampil.
8. Sebagai pengguna dengan email baru yang menunggu konfirmasi, saya ingin bisa mengirim ulang tautan atau membatalkan perubahan.
9. Sebagai pengguna yang sudah login dan mengklik tautan ganti email, saya ingin profil dan header langsung menampilkan email baru.

## Implementation Decisions

### 1. Register (`app/(auth)/register/page.tsx`)

Saat ini, setelah 201: toast "Pendaftaran berhasil! Silakan login." lalu animasi dan `router.push("/login")`. Ganti dengan:

- Setelah 201, tampilkan layar/kartu **"Cek email Anda"** di halaman yang sama (cukup state lokal, tidak perlu rute baru). Isinya:
  - Teks: "Kami mengirim tautan verifikasi ke **{email}**. Klik tautan itu untuk mengaktifkan akun, lalu login."
  - Tombol **Kirim ulang tautan**: `POST /auth/verify-email/resend` `{email}`. Tampilkan `detail` jawaban 202 sebagai toast. Nonaktifkan tombol sekitar 30–60 detik setelah ditekan supaya tidak kena 429.
  - Tautan **Ganti email**: kembali ke form (email yang salah ketik cukup didaftarkan ulang dengan alamat yang benar).
  - Tautan **Ke halaman login**.
- Daftar dengan Google tidak berubah: tetap langsung masuk.

### 2. Login (`app/(auth)/login/page.tsx`)

Di `catch` login password, cek `err.response?.status === 403`:

- Tampilkan pesan "Email Anda belum diverifikasi. Cek kotak masuk (dan folder spam)."
- Di bawahnya, tombol **Kirim ulang tautan verifikasi**: `resend` dengan email yang sedang diisi di form.
- Status lain tetap ditangani seperti sekarang lewat `extractApiError()`.

### 3. Halaman baru `/verify-email/[token]`

Buat `app/verify-email/[token]/page.tsx`, polanya mirip `app/reset-password/[token]/page.tsx`:

- **Jangan** memanggil `confirm` otomatis saat halaman dibuka. Tampilkan form:
  - Judul "Verifikasi email", teks "Masukkan password akun Kioku Anda untuk menyelesaikan verifikasi."
  - Input password (dengan tombol tampil/sembunyi seperti di login) dan tombol **Verifikasi** yang memanggil `POST /auth/verify-email/confirm` `{token, password}`.
  - Untuk konfirmasi ganti email, password yang dimaksud adalah password akun yang sedang mengganti email.
- Tampilan sesudah tombol ditekan:
  - **Memproses**: tombol nonaktif + spinner.
  - **200 sukses**: "Email berhasil diverifikasi."
    - Kalau **tidak login** (tidak ada `access_token`): tombol **Login sekarang** ke `/login`.
    - Kalau **sudah login** (kasus ganti email): panggil ulang profil (`invalidateQueries(["profile"])`) dan perbarui `localStorage.user_profile` supaya header menampilkan email baru, lalu tombol **Kembali ke profil**.
  - **400 "Password salah"**: tetap di form, tampilkan pesan di bawah input password, kosongkan input. Beri tautan kecil **Lupa password?** ke halaman lupa password (reset password juga menandai email terverifikasi).
  - **429**: "Terlalu banyak percobaan. Tunggu sebentar lalu coba lagi."
  - **400 lainnya**: tampilkan `detail` dari server (form password disembunyikan). Di bawahnya form kecil berisi input email dan tombol **Kirim tautan baru** (`resend`). Kalau `detail` adalah "Email sudah terdaftar", jangan tampilkan form resend; tampilkan saran memilih email lain di profil.
- Tambah helper di `lib/api.ts`, di dekat `confirmResetPassword`:
  ```ts
  // Publik, tanpa auth — dipanggil dari halaman /verify-email/[token].
  export const confirmEmailVerification = async (token: string, password: string) =>
    (await api.post("/auth/verify-email/confirm", { token, password })).data;

  // Publik. Selalu 202 apa pun emailnya (server sengaja tidak membocorkan email terdaftar).
  export const resendEmailVerification = async (email: string) =>
    (await api.post("/auth/verify-email/resend", { email })).data;
  ```

**Middleware** (`frontend/middleware.ts`): tambahkan `/verify-email` sebagai rute publik dengan `startsWith`, sama seperti blok `/reset-password`. **Jangan** masukkan ke `AUTH_ONLY_PATHS`: pengguna yang sedang login juga membuka halaman ini (konfirmasi ganti email).

**Interceptor 401** (`lib/api.ts`): tidak perlu diubah. Kedua endpoint ini tidak pernah menjawab 401.

### 4. Profil (`app/(main)/profile/page.tsx`)

- Tipe: tambah `pending_email?: string | null;` ke `UserProfile` di `types/index.ts`.
- Setelah simpan dengan email berubah, jawaban `PATCH` sudah berisi `email` lama dan `pending_email` baru. `useUpdateProfile` menaruhnya ke cache `["profile"]`, jadi:
  - Isi ulang field email di form dari `profile.email` (email lama), **bukan** dari yang diketik. Kalau tidak, form terlihat seperti email sudah berganti.
  - Toast: "Tautan konfirmasi dikirim ke {pending_email}. Email baru berlaku setelah tautan diklik."
- Kalau `profile.pending_email` tidak null, tampilkan banner di dekat field email:
  - "Menunggu konfirmasi: **{pending_email}**. Cek kotak masuk alamat itu."
  - Tombol **Kirim ulang**: `updateProfile({ email: profile.pending_email })`. Server mengirim tautan baru ke alamat itu.
  - Tombol **Batalkan**: `updateProfile({ email: profile.email })`. `pending_email` jadi `null`, dan tidak ada email terkirim.
- Kalau akun belum punya password (masuk lewat Google), `PATCH` dengan email baru menjawab 400 dengan pesan yang menyarankan membuat password lewat Lupa password. Tampilkan `detail` apa adanya.
- Error 400 "Email sudah terdaftar" ditampilkan lewat `extractApiError()` seperti biasa. Sekarang toast generik "Gagal menyimpan profil" menyembunyikan pesan itu, jadi sebaiknya diganti dengan `extractApiError(err, "Gagal menyimpan profil. Coba lagi.")`.

### 5. Yang tidak perlu diubah

- Login dan daftar dengan Google.
- Halaman check-in, undangan, dan semua halaman rapat. Peserta yang diundang ke email yang belum diverifikasi akan otomatis tertaut ke akunnya begitu email itu diverifikasi.
- Akun yang sudah ada sebelum fitur ini sudah dianggap terverifikasi, jadi tidak ada pengguna lama yang tiba-tiba tidak bisa login.

## Testing Decisions

Uji manual dengan stack dev (`make up`; email terlihat di Mailhog `http://localhost:8025` kalau `.env` memakai Mailhog). **Jangan** mendaftarkan alamat sungguhan orang lain kalau SMTP dev mengarah ke Gmail asli.

- [ ] Register dengan email baru. Layar "Cek email Anda" tampil, dan email "Verifikasi Email Akun Kioku Anda" masuk.
- [ ] Login sebelum klik tautan: muncul pesan belum diverifikasi dan tombol kirim ulang. Kirim ulang menghasilkan email kedua.
- [ ] Klik tautan (tanpa login): form password tampil; isi password yang benar, halaman sukses, lalu login berhasil.
- [ ] Isi password salah di halaman verifikasi: pesan "Password salah" di bawah input, form tetap tampil.
- [ ] Kirim ulang form verifikasi yang sudah sukses: tetap sukses, tanpa error.
- [ ] Skenario penyerobot: register email X dengan password A, lalu buka tautannya dan isi password B: gagal ("Password salah"); login dengan A tetap 403.
- [ ] Ubah satu karakter token di URL: pesan tidak valid dan form kirim ulang tampil.
- [ ] Register dua kali dengan email sama yang belum diverifikasi: tautan dari email pertama gagal, tautan kedua berhasil, dan login memakai password kedua.
- [ ] Register dengan email akun yang sudah aktif: pesan "Email sudah terdaftar".
- [ ] Profil: ganti email. Field tetap email lama, banner "Menunggu konfirmasi" tampil, dan email masuk ke alamat baru.
- [ ] Banner: Kirim ulang menghasilkan email baru. Batalkan menghilangkan banner.
- [ ] Klik tautan ganti email sambil login: profil dan header menampilkan email baru tanpa reload manual.
- [ ] Ganti email ke alamat akun lain: pesan "Email sudah terdaftar".
- [ ] Login Google dengan akun baru: langsung masuk seperti sebelumnya.
- [ ] Tampilan di HP (layar "Cek email Anda", halaman verifikasi, banner profil).

## Out of Scope

- Memblokir fitur di dalam aplikasi untuk akun belum terverifikasi. Tidak diperlukan, karena akun seperti itu memang tidak bisa login.
- Halaman admin. Admin tidak mengubah status verifikasi pengguna.
