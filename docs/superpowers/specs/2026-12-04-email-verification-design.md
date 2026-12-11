# Desain: Verifikasi Email (register & ganti email)

Tanggal: 2026-12-04 · Branch: `feature/backend-rust-pipeline` · Dikerjakan setelah review Tahap 4, sebelum Tahap 5.

## Masalah & tujuan

Register langsung menghasilkan akun yang bisa login, dan `PATCH /auth/me` langsung mengganti email (hanya dicek tidak ganda). Akibatnya orang bisa memakai email milik orang lain:

- **Akses rapat dicuri.** Saat organizer mengundang email X, baris `meeting_participants` ditautkan ke akun yang *saat itu* memegang email X (`services/meeting.py`, `handlers/meetings.rs`). Penyerobot jadi melihat rapat itu di dashboard: detail, notulen, transkrip, action item. Email undangan/notulen sendiri tetap terkirim ke alamat asli.
- **Login Google tertaut ke akun penyerobot.** `authenticate_google` menautkan `google_sub` ke akun password dengan email sama. Korban masuk lewat Google ke akun yang password-nya dipegang penyerobot (*pre-account hijacking*).

**Tujuan:** sebuah email baru dipakai untuk menautkan apa pun (undangan, login Google, dashboard) setelah pemiliknya membuktikan kepemilikan lewat tautan di email. Berlaku identik di Python dan Rust.

**Bukan tujuan:**
- Lupa password mandiri. Reset tetap hanya dipicu superadmin.
- Notifikasi ke alamat lama saat email diganti.
- Push Calendar untuk rapat yang baru tertaut saat verifikasi.
- Pembersihan otomatis akun yang tidak pernah diverifikasi. Akun seperti itu tidak berbahaya: tidak bisa login, tidak tertaut apa pun, dan bisa ditimpa oleh register ulang.
- Menampilkan status verifikasi di halaman admin.

**Anti-tujuan:** akun yang belum terverifikasi mendapat token login, atau tertaut ke rapat/Google dengan cara apa pun.

## Keputusan user (2026-12-04)

1. **Akun belum terverifikasi tidak bisa login sama sekali.** Login dengan password benar dijawab 403.
2. **Penautan saat verifikasi.** Begitu email terverifikasi (register atau ganti email), baris peserta tanpa pemilik dengan email itu ditautkan ke akunnya. Migrasi melakukan hal yang sama sekali untuk akun lama.
3. **Token JWT tanpa tabel** (pola token reset Tahap 3), bukan tabel `email_verification_tokens`.

## Pendekatan yang dipertimbangkan

| | Token JWT `purpose=email_verify` + sidik jari | Tabel token |
|---|---|---|
| Sekali pakai | Sidik jari keadaan akun berubah, sehingga token gugur | Kolom `used_at` |
| Kode di 2 engine | JWT dan sidik jari sudah ada (`jwt.rs`, python-jose) | Model, migrasi, dan pembersihan baru, ditulis dua kali |
| Kekurangan | Tidak bisa mencabut satu token tertentu | Lebih banyak kode, pola asing di proyek |

**Dipilih JWT.** Kemampuan mencabut per token tidak dibutuhkan.

## Desain

### Skema (migrasi Alembic baru, `down_revision = e7f8a9b0c1d2`)

- `users.email_verified_at TIMESTAMPTZ NULL`. NULL berarti belum terverifikasi.
- `users.pending_email VARCHAR(255) NULL`: email baru yang menunggu konfirmasi. Tidak unik.
- **Isi data lama:**
  - `email_verified_at = COALESCE(created_at, now())` untuk semua user yang sudah ada. Akun lama dianggap terverifikasi.
  - Lalu tautkan peserta tanpa pemilik ke akun dengan email yang sama, dengan aturan penautan di bawah.
- Downgrade: hapus kedua kolom. Penautan yang sudah terjadi tidak dibatalkan.

Model `User` (Python) dan `USER_COLUMNS`/`CurrentUser` (Rust) ikut menambah dua kolom ini.

### Aturan penautan peserta (satu fungsi per engine)

```sql
UPDATE meeting_participants mp SET user_id = :uid
WHERE mp.user_id IS NULL AND mp.email = :email
  AND NOT EXISTS (SELECT 1 FROM meeting_participants x
                  WHERE x.meeting_id = mp.meeting_id AND x.user_id = :uid)
```

`NOT EXISTS` mencegah satu user punya dua baris di rapat yang sama. Contohnya organizer yang mengganti emailnya ke alamat yang kebetulan juga diundang sebagai peserta. Fungsi ini dipanggil di setiap titik verifikasi: konfirmasi tautan, login Google yang mengambil alih akun, konfirmasi reset password, dan migrasi.

**Undangan baru** (create meeting dan `PATCH /meetings/{id}` `participant_emails`, di kedua engine) hanya menautkan akun yang sudah terverifikasi: `... WHERE email = $1 AND email_verified_at IS NOT NULL`. Nama penerima di email undangan ikut aturan ini. Akun belum terverifikasi diperlakukan seperti tidak ada, sehingga dipakai alamat emailnya.

### Token verifikasi

Klaim JWT HS256, dengan secret yang sama seperti access token:

```
{"sub": "<user id>", "purpose": "email_verify", "email": "<email tujuan>",
 "pwd": "<password_fingerprint(password_hash) atau "" kalau tanpa password>", "exp": now + EMAIL_VERIFICATION_TOKEN_EXPIRE_MINUTES}
```

- Ada `purpose`, sehingga ditolak sebagai access token oleh kedua engine tanpa perubahan.
- Setting baru `EMAIL_VERIFICATION_TOKEN_EXPIRE_MINUTES`, default `1440` (24 jam). Masuk ke `config.py`, `.env.example`, `config.rs`, dan oracle default.
- Tautan di email: `{APP_BASE_URL}/verify-email/{token}`, pola yang sama dengan `/reset-password/{token}`.

### Endpoint

**`POST /auth/register`** (kelompok `auth`). Bentuk request dan respons tidak berubah: 201 `{id, name, email}`.
- Email **belum dipakai**: buat akun dengan `email_verified_at = NULL`, commit, lalu kirim email verifikasi.
- Email dipakai akun yang **belum terverifikasi**: timpa `name` dan `password_hash` akun itu (id tetap), commit, lalu kirim tautan baru. Tautan lama gugur karena `pwd` berubah. Dengan begitu penyerobot tidak bisa mengunci email orang lain.
- Email dipakai akun **terverifikasi**: 400 "Email sudah terdaftar", sama seperti sekarang.
- Gagal kirim email tidak menggagalkan request. Kegagalan dicatat di log, dan user bisa memakai kirim ulang.

**`POST /auth/login`**: kalau password benar tetapi `email_verified_at IS NULL`, jawab **403** `{"detail": "Email belum diverifikasi"}`. Password salah tetap 401 seperti sekarang, jadi tidak membocorkan informasi baru.

**`POST /auth/verify-email/confirm`** (baru, kelompok `auth`). Body `{token}`, tanpa auth.
1. Decode token. Gagal, kedaluwarsa, `purpose` salah, atau klaim tidak lengkap: 400 "Tautan verifikasi tidak valid atau sudah kedaluwarsa".
2. Kunci baris user dengan `FOR UPDATE`. User tidak ditemukan: 400 dengan pesan yang sama.
3. Kalau `pending_email == klaim email` (ganti email): email itu dipakai user lain → 400 "Email sudah terdaftar". Kalau tidak, set `email = pending_email` dan `pending_email = NULL`, tautkan peserta, lalu jawab 200.
4. Kalau `email == klaim email`:
   - Sudah terverifikasi: 200. Idempoten, aman untuk klik ganda atau pemindai tautan.
   - Sidik jari `password_hash` sama dengan `pwd`: set `email_verified_at = now()`, tautkan peserta, lalu jawab 200.
   - Selain itu: 400.
5. Selain kedua kasus di atas: 400.

Respons sukses: 200 `{"detail": "Email berhasil diverifikasi"}`. Tidak ada login otomatis: user login sendiri, atau sudah login kalau ini kasus ganti email.

**`POST /auth/verify-email/resend`** (baru, kelompok `auth`). Body `{email}`, tanpa auth, dibatasi `AUTH_RATE_LIMIT_PER_MINUTE` seperti register/login.
- Kalau ada akun dengan email itu, belum terverifikasi, dan punya password: kirim tautan baru.
- Apa pun hasilnya, jawab **202** `{"detail": "Kalau email terdaftar dan belum diverifikasi, tautan verifikasi baru sudah dikirim"}`.

**`PATCH /auth/me`** (kelompok `profile`), field `email`:
- Sama dengan email sekarang: `pending_email = NULL`. Ini cara membatalkan permintaan ganti email.
- Dipakai akun lain (`users.email`): 400 "Email sudah terdaftar", sama seperti sekarang.
- Selain itu: **`email` tidak diubah**. Set `pending_email`, commit, lalu kirim tautan ke alamat baru. Mengirim email yang sama lagi berarti kirim ulang.
- Field lain tetap diterapkan seperti biasa.

**`UserProfileResponse`** (`GET/PATCH /auth/me` dan endpoint avatar): tambah `pending_email: str | null` tepat setelah `email`, di kedua engine.

**`POST /auth/google`:**
- Ketemu lewat `google_sub`: login seperti sekarang.
- Ketemu lewat email, akun **belum terverifikasi**: Google membuktikan kepemilikan email, jadi akun diambil alih. Set `email_verified_at = now()`, `password_hash = NULL` (password penyerobot dibuang), set `google_sub`, lalu tautkan peserta.
- Ketemu lewat email, akun terverifikasi: tautkan seperti sekarang.
- Akun baru: `email_verified_at = now()`.

**`POST /auth/reset-password/confirm`**: tautan reset dikirim ke `users.email`, jadi mengkliknya juga membuktikan kepemilikan. Kalau `email_verified_at IS NULL`, set sekarang dan tautkan peserta. Ini jalan penyelamat lewat superadmin.

**Seeder** (`services/seed.py`, `scripts/seed_admin.py`): akun yang dibuat langsung terverifikasi.

### Isi email

Satu fungsi di setiap engine, dengan dua varian kalimat pembuka:
- Register: "Terima kasih telah mendaftar di Kioku."
- Ganti email: "Ada permintaan mengganti email akun Kioku Anda ke alamat ini."

Subjek "Verifikasi Email Akun Kioku Anda". Isinya tombol tautan, masa berlaku (jam), dan "abaikan kalau bukan Anda". Python di `services/email.py`, Rust di `infra/mail.rs`, dengan isi yang sama, seperti email reset di Tahap 3.

### Rust / gateway

- Dua endpoint baru masuk ke `kioku_api::routes` di kelompok `auth`. Perubahan register/login/google/reset ada di `handlers/auth.rs`, perubahan PATCH di `handlers/profile.rs`, dan undangan di `handlers/meetings.rs`.
- **Kelompok `auth` dan `profile` sekarang butuh SMTP.** Pemeriksaan saat start, "gateway menolak start kalau `SMTP_USER` bukan alamat email", diperluas ke kedua kelompok ini.
- Kombinasi engine apa pun aman, karena database menjadi sumber kebenaran dan token bisa dibaca kedua engine. Contohnya: register di Python lalu konfirmasi di Rust.

### Test (hemat, sesuai aturan Tahap 4)

- **Helper paritas:** `parity/auth/helpers.py::seed` menulis `email_verified_at` (field `U.verified`, default `True`) dan `pending_email`, sehingga kasus lama tidak berubah.
- **Kasus paritas baru** (±12, Python dan Rust):
  - register → email terkirim → login 403 → konfirmasi → login 200;
  - register ulang pada email belum terverifikasi → tautan lama 400, tautan baru 200;
  - register pada email terverifikasi → 400;
  - konfirmasi dua kali → 200;
  - token kedaluwarsa atau `purpose` salah → 400;
  - resend (ada akun / tidak ada) → 202 dan email hanya untuk yang ada;
  - PATCH email → `pending_email` dan email ke alamat baru → konfirmasi → email berganti dan peserta tertaut;
  - PATCH kembali ke email lama → batal;
  - Google mengambil alih akun belum terverifikasi → password hilang;
  - undangan ke akun belum terverifikasi tidak tertaut, lalu tertaut setelah verifikasi;
  - token verifikasi ditolak sebagai Bearer.
- **Lintas engine:** 1 kasus (register di satu engine, konfirmasi di engine lain).
- **Python:** test migrasi/penautan cukup lewat kasus paritas. `test_env_example.py` otomatis menangkap setting baru.
- **Rust:** unit test klaim `email_verify` (encode/decode, sidik jari) di `jwt.rs`.
- Iterasi memakai subset (`PARITY_K`). `make parity` penuh dijalankan sekali di akhir.

### Dokumen

- `docs/verifikasi-email-spec-frontend.md` untuk Helena. Isinya: endpoint baru, bentuk request/respons dan pesan error, halaman baru (`/verify-email/[token]`, "cek email" setelah register, kirim ulang di halaman login saat 403), perubahan di halaman profil (`pending_email`, batal), dan perubahan perilaku login Google. Pola dokumennya sama dengan `docs/rekam-langsung-spec-frontend.md`.
- `CLAUDE.md`: bagian "Auth Model" dan "Rust API" diperbarui. Memory `rust-rewrite-plan` juga diperbarui.

## Dibiarkan untuk pembangun

- Teks persis email dan nama fungsi.
- Letak fungsi penautan (mis. `services/auth.py::link_participants_by_email`, padanannya di Rust).
- Format log kegagalan kirim email.

## Keputusan yang saya ambil sendiri (silakan dikoreksi)

- **Ganti email ke alamat yang dipakai akun belum terverifikasi tetap ditolak** "Email sudah terdaftar". Kasusnya jarang, dan pemilik aslinya bisa register ulang di alamat itu.
- **Tidak ada saklar on/off untuk verifikasi.** Ini fitur keamanan, dan setiap cabang tambahan berarti dua kali kode.
- **Gagal kirim email tidak menggagalkan request.** Register dan PATCH tetap sukses, dan user memakai kirim ulang.
- **Masa berlaku tautan 24 jam.**
- **Reset password yang dikonfirmasi ikut menandai email terverifikasi.**
