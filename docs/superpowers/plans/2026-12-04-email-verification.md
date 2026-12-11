# Verifikasi Email — Rencana Implementasi

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** register dan ganti email wajib dikonfirmasi lewat tautan di email. Akun yang belum terverifikasi tidak bisa login, dan sebuah email baru dipakai untuk menautkan apa pun (undangan, login Google, dashboard) setelah terbukti miliknya. Berlaku identik di Python dan Rust.

**Architecture:**
- Dua kolom baru di `users`: `email_verified_at` dan `pending_email`.
- Token JWT `purpose=email_verify` dengan sidik jari, tanpa tabel, mengikuti pola token reset Tahap 3.
- Fungsi "tautkan peserta tanpa pemilik" dipanggil di setiap titik verifikasi.
- Rust mengikuti Python persis. Paritas (FastAPI vs gateway native) menjadi kontraknya.

**Tech Stack:** FastAPI + SQLAlchemy + Alembic (Python), axum + sqlx (`backend-rs/kioku-api`), pytest paritas (Mailhog, Postgres `meetmate_parity`).

**Spec:** `docs/superpowers/specs/2026-12-04-email-verification-design.md`, sudah disetujui user 2026-12-04. Baca bersama rencana ini.

## Context

Hasil review Tahap 4: register dan `PATCH /auth/me` tidak memverifikasi email. Akibatnya:
- Penyerobot bisa memegang email orang lain.
- Penyerobot tertaut ke undangan rapat orang itu, sehingga bisa melihat dashboard, notulen, dan transkripnya.
- Login Google orang itu tertaut otomatis ke akun penyerobot.

Tugas ini dikerjakan sebelum Tahap 5, di branch `feature/backend-rust-pipeline` (PR di akhir semua tahap). Kelompok `auth`, `profile`, dan `meetings` sudah aktif di Rust, jadi perubahan ada di kedua engine, ditambah migrasi dan dokumen handoff untuk Helena.

## Global Constraints

- **Setting baru:** `EMAIL_VERIFICATION_TOKEN_EXPIRE_MINUTES`, default `1440`.
  - Default hanya di `backend/app/config.py`.
  - Didokumentasikan di `.env.example`.
  - Masuk `RUST_SETTINGS` di `parity/oracle/gen_oracle.py`, lalu oracle diregenerasi.
  - Default sama di `kioku-api/src/config.rs::DEFAULTS`.
- **Pesan dan kode HTTP** (persis, di kedua engine):
  - Login, password benar tapi belum terverifikasi: **403** `{"detail":"Email belum diverifikasi"}`.
  - Konfirmasi gagal: **400** `{"detail":"Tautan verifikasi tidak valid atau sudah kedaluwarsa"}`.
  - Konfirmasi sukses: **200** `{"detail":"Email berhasil diverifikasi"}`.
  - Email sudah dipakai: **400** `{"detail":"Email sudah terdaftar"}`.
  - Kirim ulang: selalu **202** `{"detail":"Kalau email terdaftar dan belum diverifikasi, tautan verifikasi baru sudah dikirim"}`.
- **Klaim token, urutannya tetap:** `sub`, `purpose="email_verify"`, `email`, `pwd`, `exp`. Nilai `pwd` = `password_fingerprint(password_hash)`, atau `""` kalau hash NULL.
- **Tautan:** `{APP_BASE_URL}/verify-email/{token}`. Subjek: `Verifikasi Email Akun Kioku Anda`.
- **`UserProfileResponse`:** urutan kunci `id, name, email, pending_email, role, job_title, department, bio, avatar_url, created_at`.
- **Gagal kirim email verifikasi** tidak menggagalkan request. Python mencatat dengan `logger.exception`, Rust dengan `tracing::error!`. Email selalu dikirim **setelah** commit.
- **Alembic tetap pemilik skema.** Enum tidak disentuh.
- **Test hemat:** subset saat iterasi (`PARITY_K`), `make parity` penuh sekali di akhir. Jalankan `make` dari Git Bash dengan `MSYS_NO_PATHCONV=1`.
- **Rebuild gateway eksplisit:** `docker compose build gateway` sebelum `up` (pelajaran Tahap 4).

## Review Focus

1. **Organizer mengganti email ke alamat yang juga diundang sebagai peserta di rapatnya sendiri.** Penautan tidak boleh membuat baris kedua untuk user yang sama (`NOT EXISTS`). Diuji di Task 4, kasus `verify_link_skips_meeting_already_joined`.
2. **Tautan register lama diklik setelah register ulang** dengan password lain. Hasilnya harus 400, dan akun tetap belum terverifikasi. Diuji di Task 2 dan Task 4.
3. **Tautan diklik dua kali** (pemindai email, klik ganda). Klik kedua tetap 200 dan tidak ada perubahan. Diuji di Task 2 dan Task 4.
4. **Tautan ganti email diklik setelah alamat tujuan diambil akun lain** (orang lain register alamat itu dan memverifikasinya). Hasilnya 400 "Email sudah terdaftar" dan email lama tetap. Diuji di Task 2.
5. **Token verifikasi dipakai sebagai Bearer.** Hasilnya 401. Diuji di Task 2 (`test_token_purpose.py`) dan Task 4.

---

## Peta file

| File | Peran |
|---|---|
| `backend/alembic/versions/f8a9b0c1d2e3_add_email_verification_to_users.py` (baru) | Kolom, backfill, penautan awal |
| `backend/app/models/user.py`, `config.py`, `.env.example` | Kolom model, setting |
| `backend/app/services/auth.py` | Token, penautan, register/login/google/profil |
| `backend/app/services/email.py` | `send_email_verification_email` |
| `backend/app/routers/auth.py`, `schemas/auth.py` | Endpoint baru, `pending_email` |
| `backend/app/services/meeting.py` | Undangan hanya menautkan akun terverifikasi |
| `backend/app/services/seed.py`, `backend/scripts/seed_admin.py`, `backend/tests/conftest.py` | Akun seed/test terverifikasi |
| `backend/tests/test_email_verification.py` (baru), `test_token_purpose.py` | Test Python |
| `backend-rs/kioku-api/src/security/jwt.rs` | Token `email_verify` |
| `backend-rs/kioku-api/src/handlers/verify.rs` (baru) | `link_participants`, `confirm`, `resend`, `send_verification` |
| `backend-rs/kioku-api/src/handlers/{auth,profile,meetings,mod}.rs`, `routes.rs`, `fastapi/auth.rs`, `config.rs`, `state.rs`, `infra/mail.rs` | Perubahan Rust |
| `parity/auth/helpers.py`, `parity/meetings/mhelpers.py`, `parity/meetings/test_verify_email.py` (baru), `parity/oracle/gen_oracle.py`, `oracle.json` | Paritas |
| `docs/verifikasi-email-spec-frontend.md` (baru), `CLAUDE.md` | Dokumen |

---

### Task 1: Skema, setting, dan akun seed

**Files:**
- Create: `backend/alembic/versions/f8a9b0c1d2e3_add_email_verification_to_users.py`
- Modify: `backend/app/models/user.py`, `backend/app/config.py`, `.env.example`, `backend/app/services/seed.py`, `backend/scripts/seed_admin.py`, `backend/tests/conftest.py` (`make_user`), `parity/oracle/gen_oracle.py`, `parity/oracle/oracle.json`

**Interfaces:**
- Produces:
  - Kolom `users.email_verified_at` (timestamptz NULL) dan `users.pending_email` (varchar 255 NULL).
  - `User.email_verified_at: Mapped[datetime | None]` dan `User.pending_email: Mapped[str | None]`.
  - `settings.EMAIL_VERIFICATION_TOKEN_EXPIRE_MINUTES: int = 1440`.
  - `make_user(..., verified: bool = True)`.

- [ ] **Step 1: tulis migrasi** (`revision="f8a9b0c1d2e3"`, `down_revision="e7f8a9b0c1d2"`).
  - `upgrade`: `add_column` untuk kedua kolom, lalu `UPDATE users SET email_verified_at = COALESCE(created_at, now())`.
  - Lalu penautan awal:
    ```sql
    UPDATE meeting_participants mp SET user_id = u.id FROM users u
    WHERE mp.user_id IS NULL AND mp.email = u.email
      AND NOT EXISTS (SELECT 1 FROM meeting_participants x WHERE x.meeting_id = mp.meeting_id AND x.user_id = u.id)
    ```
  - `downgrade`: drop kedua kolom.
- [ ] **Step 2: model, setting, `.env.example`.**
  - Tambah field model dan setting.
  - Dokumentasikan setting di `.env.example`, di dekat `PASSWORD_RESET_TOKEN_EXPIRE_MINUTES`.
  - Tambah nama setting ke `RUST_SETTINGS`, lalu regenerasi oracle: `MSYS_NO_PATHCONV=1 docker compose run --rm --no-deps -v ./parity:/app/parity celery-worker python /app/parity/oracle/gen_oracle.py`.
- [ ] **Step 3: akun seed dan test terverifikasi.**
  - `seed.py` dan `seed_admin.py`: akun baru diberi `email_verified_at=datetime.now(timezone.utc)`.
  - `make_user` mendapat parameter `verified=True`. Kalau `True`, isi `email_verified_at`.
- [ ] **Step 4: jalankan.**
  - `docker compose up -d backend-api` (migrasi jalan saat start).
  - `make test`. Diharapkan semua hijau, termasuk `test_env_example.py`.
  - `docker compose exec db psql -U <user> -d <db> -c "\d users"` menampilkan kedua kolom.
- [ ] **Step 5: commit** `feat(auth): email_verified_at + pending_email columns, verification token setting`

---

### Task 2: Verifikasi email di Python

**Files:**
- Modify: `backend/app/services/auth.py`, `backend/app/services/email.py`, `backend/app/routers/auth.py`, `backend/app/schemas/auth.py`, `backend/app/services/meeting.py`, `backend/tests/test_token_purpose.py`
- Create: `backend/tests/test_email_verification.py`

**Interfaces** (dipakai Task 4 dan dicontoh Task 3):
- Consumes: Task 1.
- Produces, di `services/auth.py`:
  - `create_email_verification_token(user_id: UUID, email: str, password_hash: str | None) -> str`
  - `decode_email_verification_token(token: str) -> tuple[UUID, str, str]` (user_id, email, pwd). Token tidak sah memunculkan HTTPException 400 dengan pesan konfirmasi gagal.
  - `link_participants_by_email(db, user_id: UUID, email: str) -> None`. SQL-nya sama dengan migrasi, untuk satu user. Tidak commit.
  - `find_verified_user_by_email(db, email: str) -> User | None`
  - `send_verification(user: User, email: str, kind: Literal["register", "change"]) -> None`. Membuat token, mengirim email, dan menelan sekaligus mencatat error.
- Produces, di `services/email.py`: `send_email_verification_email(recipient_email: str, recipient_name: str, token: str, kind: str) -> None`. Error tidak ditelan di sini.
- Produces, di `schemas/auth.py`: `VerifyEmailConfirmRequest{token: str}`, `VerifyEmailResendRequest{email: str}`, dan `UserProfileResponse.pending_email: Optional[str] = None` tepat setelah `email`.

- [ ] **Step 1: tulis test yang gagal** di `test_email_verification.py`. Memakai `client` dan `make_user`; email dicegat dengan monkeypatch `app.services.email.send_email_verification_email` yang menyimpan `(to, token, kind)`.
  - `test_register_then_login_403_then_confirm_then_login_200`. Register memberi 201 dengan 1 email `kind="register"`. Login memberi 403 dengan detail "Email belum diverifikasi". Confirm memberi 200 "Email berhasil diverifikasi". Login memberi 200.
  - `test_reregister_unverified_overwrites_and_old_link_dies`. Register dua kali dengan password berbeda: keduanya 201 dengan `id` sama. Confirm token pertama memberi 400. Confirm token kedua memberi 200. Login dengan password kedua memberi 200.
  - `test_register_on_verified_email_400`.
  - `test_confirm_twice_is_200`.
  - `test_change_email_pending_then_confirm`.
    - PATCH `{"email": "baru@x.com"}` memberi 200 dengan `email` lama dan `pending_email == "baru@x.com"`; email terkirim ke `baru@x.com` dengan `kind="change"`.
    - Confirm memberi 200, lalu `GET /auth/me` menunjukkan `email == "baru@x.com"` dan `pending_email is None`.
  - `test_change_email_back_to_current_cancels_pending`.
  - `test_change_confirm_after_target_taken_400`. Setelah PATCH, `make_user(email="baru@x.com")`. Confirm memberi 400 "Email sudah terdaftar", dan email lama tetap.
  - `test_invite_skips_unverified_then_verify_links`.
    - `make_user(verified=False, email="u@x.com")`, lalu organizer membuat rapat dengan `participant_emails=["u@x.com"]`. Baris peserta harus `user_id is None`.
    - Setelah confirm dengan token dari `create_email_verification_token(u.id, u.email, u.password_hash)`, `user_id == u.id`.
  - `test_google_takes_over_unverified_account`. Monkeypatch `google_id_token.verify_token` agar mengembalikan payload terverifikasi untuk email user belum terverifikasi. Hasilnya 200, lalu user punya `password_hash is None`, `email_verified_at` terisi, dan `google_sub` terisi.
  - `test_resend_always_202`. Akun belum terverifikasi menghasilkan 1 email. Email tidak dikenal menghasilkan 0 email.
  - Di `test_token_purpose.py`: token `create_email_verification_token(...)` sebagai Bearer di `GET /auth/me` memberi 401.
- [ ] **Step 2: jalankan.** `make test` (atau `docker compose exec backend-api pytest tests/test_email_verification.py tests/test_token_purpose.py`). Diharapkan GAGAL (import/atribut belum ada).
- [ ] **Step 3: token, penautan, dan email.**
  - Token mengikuti pola `create_password_reset_token`/`decode_password_reset_token`.
  - Template email (salin persis, karena Rust harus identik):
    ```
    <html><body>
    <p>Yth. {name},</p>
    <p>{intro} Klik tautan berikut untuk memverifikasi alamat email ini — tautan berlaku {durasi}:</p>
    <p><a href="{url}" style="font-size:16px;font-weight:bold;">Verifikasi Email Saya &rarr;</a></p>
    <p>Kalau Anda tidak merasa melakukan ini, abaikan email ini.</p>
    <p>Terima kasih.</p>
    </body></html>
    ```
  - Nilai `intro`:
    - `register`: "Terima kasih telah mendaftar di Kioku."
    - `change`: "Ada permintaan mengganti email akun Kioku Anda ke alamat ini."
  - Nilai `durasi`: `f"{m // 60} jam"` kalau `m % 60 == 0`, selain itu `f"{m} menit"`.
  - Bentuk MIME sama dengan `send_password_reset_email`.
- [ ] **Step 4: endpoint di `routers/auth.py` dan `services/auth.py`.**
  - **register**:
    - Ada akun dengan `email_verified_at` terisi: 400.
    - Ada akun belum terverifikasi: timpa `name` dan `password_hash`.
    - Tidak ada akun: buat baru dengan `email_verified_at=None`.
    - Lalu commit, `send_verification(user, user.email, "register")`, dan kembalikan `UserResponse`.
  - **login**: setelah `verify_password` lolos, kalau `email_verified_at is None` jawab 403.
  - **`POST /verify-email/confirm`**: implementasikan langkah 1–5 di spec. Kunci baris dengan `with_for_update()`, lalu panggil `link_participants_by_email` di setiap cabang yang memverifikasi.
  - **`POST /verify-email/resend`**:
    - Pasang `@limiter.limit(f"{settings.AUTH_RATE_LIMIT_PER_MINUTE}/minute")` dan `status_code=202`.
    - Kirim hanya kalau akun ada, belum terverifikasi, dan `password_hash` ada.
  - **`authenticate_google`**:
    - Ketemu lewat email dan belum terverifikasi: set `email_verified_at`, `password_hash=None`, dan `google_sub`, lalu tautkan.
    - Akun baru: `email_verified_at=now`, lalu tautkan.
  - **`confirm_password_reset`**: kalau belum terverifikasi, set `email_verified_at` dan tautkan.
  - **`update_profile`**: keluarkan `email` dari `update_data` lalu tangani sendiri:
    - Sama dengan email sekarang: `pending_email=None`.
    - Dipakai `users.email` lain: 400.
    - Selain itu: `pending_email=email`, lalu kirim email setelah commit dengan `kind="change"`.
    - `email: null` tetap diteruskan ke `setattr` seperti sebelumnya.
  - **`build_profile_response`**: tambahkan `pending_email`.
- [ ] **Step 5: undangan** (`meeting.py`, kedua tempat di create dan update). Ganti `db.query(User).filter(User.email == email).first()` dengan `find_verified_user_by_email(db, email)`.
- [ ] **Step 6: jalankan.** `make test`. Diharapkan semua hijau.
- [ ] **Step 7: commit** `feat(auth): email verification for register and email change (Python)`

---

### Task 3: Verifikasi email di Rust (`kioku-api`)

**Files:**
- Create: `backend-rs/kioku-api/src/handlers/verify.rs`
- Modify:
  - `security/jwt.rs`, `config.rs`, `state.rs`, `infra/mail.rs`, `routes.rs`
  - `handlers/mod.rs`, `handlers/auth.rs`, `handlers/profile.rs`, `handlers/meetings.rs` (`add_guest`)
  - `fastapi/auth.rs` (`USER_COLUMNS`, `CurrentUser`)
  - `backend-rs/kioku-api/src/...` lain yang membaca `CurrentUser` (biarkan kompiler menunjukkannya)

**Interfaces:**
- Consumes: kontrak Task 2 (pesan, urutan klaim, template, aturan cabang).
- Produces:
  - Di `jwt.rs`:
    - `email_verify_token(sub: Uuid, email: &str, password_hash: Option<&str>, secret: &str, expire_minutes: i64, now: i64) -> String`
    - `verify_subject(claims: &Claims) -> Option<(Uuid, String, String)>`
  - Di `verify.rs`:
    - `link_participants(tx: &mut Transaction<'_, Postgres>, user_id: Uuid, email: &str) -> Result<(), ApiError>`
    - `send_verification(st, user_id, name, email, kind: VerifyKind)`, dengan `VerifyKind::{Register, Change}`.
    - Handler `confirm(st, req)` dan `resend(st, req, ip)`.
  - Di `mail.rs`:
    - `verification_email_html(name, url, intro, durasi) -> String`
    - `Mailer::send_email_verification(...)`
  - Di `routes.rs`: `ApiRoute::VerifyConfirm` (`POST /api/v1/auth/verify-email/confirm`) dan `ApiRoute::VerifyResend` (`POST /api/v1/auth/verify-email/resend`), keduanya `Group::Auth`. `TABLE.len()` menjadi 37.
  - Di `config.rs`:
    - `ApiConfig.email_verification_expire_minutes: i64`.
    - `smtp` sekarang juga wajib untuk `Group::Auth` dan `Group::Profile`.
    - `Mailer::new` menerima menit verifikasi. Pesan errornya menyebut kelompok auth/profile.
  - `CurrentUser` mendapat `email_verified_at: Option<DateTime<Utc>>` dan `pending_email: Option<String>`.

- [ ] **Step 1: unit test yang gagal.**
  - `jwt.rs::email_verify_token_roundtrip`: `verify_subject` dari token mengembalikan `(id, "a@x.com", password_fingerprint("$2b$h"))`. `access_subject` dan `reset_subject` mengembalikan `None`. Tanpa hash, `pwd == ""`.
  - `mail.rs::verification_html_matches_python_template`: string literal dari template Task 2 dengan `durasi="24 jam"`.
  - `config.rs`: test `smtp_and_s3_only_required_by_their_groups` diperbarui. Sekarang `[Auth]` tanpa `SMTP_HOST` harus error, sedangkan `[Checkin, ActionItems]` tetap tidak butuh SMTP.
  - `routes.rs`: hitungan menjadi 37, dan kedua rute baru cocok.
  - Jalankan: `make rs-test`. Diharapkan GAGAL kompilasi.
- [ ] **Step 2: token, config, mail, dan rute.** Implementasikan sampai `make rs-test` hijau.
- [ ] **Step 3: handler.**
  - **register**: kunci baris email dengan `SELECT ... FOR UPDATE` di dalam transaksi, lalu jalankan tiga cabang Python. Commit, lalu `send_verification`.
  - **login**: cek verifikasi setelah `verify_password`, jawab 403.
  - **google**:
    - Ketemu lewat email dan belum terverifikasi: dalam satu transaksi set `google_sub`, `email_verified_at=now()`, `password_hash=NULL`, lalu `link_participants`.
    - Akun baru: `email_verified_at` di INSERT, lalu tautkan.
  - **`reset_confirm`**: kalau belum terverifikasi, set dan tautkan di transaksi yang sama.
  - **`me_patch`**: cabang email seperti Python. Field lain lewat UPDATE yang ada. Kirim email setelah UPDATE.
  - **`profile_json`**: tambah `pending_email` setelah `email`.
  - **`add_guest`**: `WHERE email = $1 AND email_verified_at IS NOT NULL`.
  - Urutan validasi dan rate limit di `resend` sama dengan `register`: body dulu, lalu `rate_limit(st, "verify_resend", ip)`.
- [ ] **Step 4: jalankan.**
  - `make rs-test`.
  - `docker compose build gateway && docker compose up -d gateway`.
  - Smoke test: `curl -s -XPOST localhost:8000/api/v1/auth/verify-email/confirm -H 'content-type: application/json' -d '{"token":"x"}'` harus memberi 400 dengan pesan konfirmasi gagal.
- [ ] **Step 5: commit** `feat(api): email verification in kioku-api (auth/profile/meetings groups)`

---

### Task 4: Paritas dan lintas engine

**Files:**
- Modify: `parity/auth/helpers.py`, `parity/meetings/mhelpers.py`, `parity/meetings/test_cross_engine.py`
- Create: `parity/meetings/test_verify_email.py`

**Interfaces:**
- Consumes: Task 2 dan Task 3.
- Produces:
  - `U.verified: bool = True` dan `U.pending_email: str | None = None` (diisi di `seed`).
  - Di `mhelpers.run_on`, sebuah `Req` boleh berupa callable tanpa argumen yang dipanggil saat gilirannya. Ini dipakai untuk mengambil token dari email.
  - `verify_token_from_mail(address: str) -> str`: email terbaru ke `address` di Mailhog, regex `/verify-email/([A-Za-z0-9_\-.]+)`.

- [ ] **Step 1: helper.**
  - `helpers.seed` mengisi `email_verified_at` (`SEED_TIME` kalau `verified`) dan `pending_email`.
  - `helpers.db_snapshot` (auth) menambah `_ts(email_verified_at)` dan `pending_email` ke baris users.
  - `mhelpers.db_snapshot` menambah tabel `"users": "SELECT email, name, pending_email, email_verified_at, password_hash IS NOT NULL AS has_pw, google_sub FROM users ORDER BY email"`.
  - `mhelpers.Norm.value` mengganti `/verify-email/<apa pun>` menjadi `/verify-email/<jwt>`, karena `exp` berbeda antar-run.
- [ ] **Step 2: kasus di `test_verify_email.py`** (pola `check(http, db, users, reqs, setup=...)`).
  - `verify_register_flow`: register, login (403), lalu callable confirm (token dari Mailhog), lalu login (200).
  - `verify_reregister_old_link_dies`: dua register dan dua confirm (tautan lama, lalu baru).
  - `verify_register_on_verified_400`
  - `verify_confirm_twice`
  - `verify_bad_tokens`: sampah, token reset, dan token kedaluwarsa (dibuat lewat `create_email_verification_token` dengan `exp` lampau; boleh memakai monkeypatch setting di sisi test).
  - `verify_resend_known_and_unknown`
  - `verify_change_email_flow`: PATCH, lalu confirm, lalu GET me. Ditambah rapat dengan peserta tanpa pemilik ke email baru, yang harus tertaut.
  - `verify_change_cancel`
  - `verify_google_takeover` (`google_token()` dari helpers auth)
  - `verify_invite_skips_unverified_then_links`
  - `verify_link_skips_meeting_already_joined`: organizer A dengan peserta tanpa pemilik `b@x.com` di rapatnya. A PATCH ke `b@x.com` lalu confirm. Baris peserta itu tetap `user_id NULL`.
  - `verify_token_as_bearer_401`
- [ ] **Step 3: lintas engine** (`test_cross_engine.py`). Register di FastAPI (`http["direct"]`), confirm di gateway native, login di FastAPI. Hasilnya 201/200/200. Lalu sebaliknya.
- [ ] **Step 4: jalankan.**
  - `MSYS_NO_PATHCONV=1 make parity-meetings PARITY_K=verify`, lalu `MSYS_NO_PATHCONV=1 make parity-auth`.
  - Diharapkan semua hijau. Kalau berbeda, FastAPI acuannya: perbaiki Rust.
- [ ] **Step 5: commit** `test(parity): email verification cases + cross-engine`

---

### Task 5: Dokumen handoff, CLAUDE.md, dan suite penuh

**Files:**
- Create: `docs/verifikasi-email-spec-frontend.md`
- Modify: `CLAUDE.md` (Auth Model, Rust API Tahap 3 "a group only needs its own settings", Google SSO "Account linking is automatic"), memory `rust-rewrite-plan.md`
- Salin rencana ini ke `docs/superpowers/plans/2026-12-04-email-verification.md` (tidak di-commit, seperti rencana lain).

- [ ] **Step 1: tulis spec frontend untuk Helena** dengan pola `docs/rekam-langsung-spec-frontend.md`: Problem, Solution, User Stories, Implementation Decisions, Testing Decisions. Isinya:
  - Kontrak endpoint dan pesan persis dari Global Constraints.
  - Register tidak lagi mengarahkan ke `/login`, tetapi ke layar "Cek email Anda" dengan tombol kirim ulang (`/auth/verify-email/resend`).
  - Login menangani 403 dengan menampilkan tombol kirim ulang.
  - Halaman publik baru `/verify-email/[token]`: POST confirm saat dibuka, lalu sukses atau gagal. Halaman ini ditambahkan ke rute publik di `frontend/middleware.ts` dan pengecualian redirect 401 di `lib/api.ts`, seperti `/reset-password/[token]`.
  - Halaman profil:
    - Mengubah email menampilkan "Menunggu konfirmasi ke X", dengan tombol kirim ulang (PATCH email sama) dan batalkan (PATCH email = email sekarang).
    - Tipe `UserProfile.pending_email`.
  - Login Google tidak berubah bagi pengguna.
  - Daftar periksa manual.
- [ ] **Step 2: perbarui `CLAUDE.md`**: aturan verifikasi, setting baru, kelompok `auth`/`profile` butuh SMTP. Perbarui juga memory.
- [ ] **Step 3: suite penuh sekali.**
  - `MSYS_NO_PATHCONV=1 make parity` (±30 menit), `make test`, `make rs-test`.
  - Diharapkan semua hijau. Catat jumlah kasus di memory.
- [ ] **Step 4: commit** `docs: email verification frontend handoff + CLAUDE.md`

## Verification (ujung ke ujung)

1. `make test`, `make rs-test`, `MSYS_NO_PATHCONV=1 make parity` hijau.
2. Manual di dev (gateway dengan `auth,profile,meetings` aktif):
   1. Register lewat curl ke `:8000`, lalu cek email di Mailhog `:8025`. Tautannya `http://localhost:3000/verify-email/<jwt>`.
   2. Login memberi 403.
   3. `POST /auth/verify-email/confirm` dengan token itu, lalu login memberi 200.
   4. Ulangi langkah 1–3 dengan kelompok dimatikan (`GATEWAY_RUST_ROUTES=health,config`, `docker compose up -d gateway`) untuk memastikan jalur Python.
3. `.env` user tidak diubah.
