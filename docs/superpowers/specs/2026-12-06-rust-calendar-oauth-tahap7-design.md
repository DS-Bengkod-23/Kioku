# Rust rewrite Tahap 7 — Google Calendar OAuth (desain)

Tanggal: 2026-12-06. Ditulis tanpa sesi tanya-jawab (user mendelegasikan semua keputusan malam itu;
setiap keputusan dicatat sebagai *Ruling* di bawah dan di laporan pagi).

## Tujuan

Empat endpoint terakhir yang masih hanya ada di FastAPI pindah ke Rust di balik kelompok saklar baru
`calendar` di `GATEWAY_RUST_ROUTES`:

| Endpoint | Auth | Python |
|---|---|---|
| `GET /api/v1/auth/google/calendar/connect` | cookie `access_token` | `routers/calendar.py::connect_calendar` |
| `GET /api/v1/auth/google/calendar/callback` | state JWT (+ cookie, lihat Ruling 2) | `calendar_callback` |
| `GET /api/v1/me/calendar-status` | Bearer | `calendar_status` |
| `DELETE /api/v1/auth/google/calendar` | Bearer | `disconnect_calendar` |

Setelah tahap ini **setiap** endpoint FastAPI punya padanan Rust. Kode/layanan Python **tidak dihapus**
(instruksi user): saklar tetap jadi jalan pulang.

## Bukan tujuan

- Menghapus Celery, Redis, beat, FastAPI, `ml/`, atau Alembic (keputusan user nanti).
- Fallback 404/405/307, `/docs`, `/openapi.json`, `HEAD`, `/meetings` tanpa slash: tetap dijawab FastAPI
  lewat proxy. Dicatat sebagai sisa untuk tahap penghapusan Python.
- Sync event Calendar (sudah pindah bersama kelompok `meetings` di Tahap 4).

## Kontrak (FastAPI = acuan, byte-identik)

- **connect:** `GOOGLE_CALENDAR_SYNC_ENABLED=false` → 404 `{"detail":"Not Found"}` (sebelum cek cookie).
  Cookie `access_token` tidak ada/kosong → 401 `{"detail":"Belum login"}` (tanpa `WWW-Authenticate`).
  Token cookie diperiksa seperti `_decode_user_token` (401 `Token tidak valid atau sudah expired` +
  `WWW-Authenticate: Bearer`; suspend → 401 `Akun ini disuspend`). Sukses → `RedirectResponse`: 307,
  `location` = `https://accounts.google.com/o/oauth2/v2/auth?` + `urlencode(params)` (urutan
  `client_id, redirect_uri, response_type, scope, access_type, prompt, state`; `quote_plus`), lalu
  di-`quote` Starlette (`safe=":/%#?=@[]!$&'()*+,;"`), `content-length: 0`, tanpa `content-type`.
  State = JWT jose `{"sub", "purpose": "calendar_connect", "exp": now+600}`.
- **callback:** query `code`, `state`, `error` (opsional, nilai terakhir menang). `error` truthy atau
  `code`/`state` kosong → 307 ke `{APP_BASE_URL}/profile?calendar=error`. Semua kegagalan berikutnya
  (state rusak/expired/purpose salah, tukar kode gagal/HTTP ≥ 400/JSON rusak/tanpa `access_token`,
  DB, kunci Fernet salah) → log + 307 `?calendar=error`. Sukses → 307 `?calendar=connected`.
  Tukar kode: `POST GOOGLE_OAUTH_TOKEN_URL` form `code, client_id, client_secret, redirect_uri,
  grant_type=authorization_code`, timeout `CALENDAR_API_TIMEOUT_SECONDS`. Simpan: upsert per user;
  `access_token` dienkripsi Fernet; `refresh_token` hanya ditimpa kalau ada; `token_expiry = now +
  expires_in` (default 3600); `connected = true`; `updated_at` ikut berubah (onupdate Python).
- **status:** Bearer; `{"connected":false,"connected_at":null}` bila tidak ada kredensial atau
  `connected=false`, selain itu `{"connected":true,"connected_at":<created_at, gaya Pydantic>}`.
- **disconnect:** Bearer; hapus baris kredensial (event Google dibiarkan); `{"connected":false,"connected_at":null}`.
- Query/route tidak cocok persis (HEAD, slash di akhir) tetap diteruskan ke FastAPI.

## Keputusan (Ruling)

1. **Satu kelompok `calendar` untuk keempat endpoint** — satu jenis keluaran (kredensial Calendar)
   ditulis satu engine; status/disconnect tidak dipisah karena terlalu kecil untuk saklar sendiri.
   *Risiko kalau salah:* tidak bisa memindahkan status tanpa OAuth — tidak ada kebutuhan untuk itu.
2. **Callback diikat ke sesi browser (perbaikan keamanan, kedua engine).** Hari ini callback hanya
   percaya `state`: siapa pun yang memegang URL consent milik akun A (mis. dikirim penyerang ke korban)
   bisa membuat kalender Google *korban* tersambung ke akun Kioku *penyerang* (OAuth login-CSRF) —
   penyerang lalu bisa menaruh event di kalender korban lewat rapat buatannya. Perbaikan: callback juga
   membaca cookie `access_token`; kalau cookie tidak ada, tidak valid, atau user-nya bukan `sub` state →
   `?calendar=error`, tidak ada yang disimpan. Pengguna normal tidak merasakan beda (connect sendiri
   sudah wajib cookie yang sama, dan cookie tanpa `SameSite` = `Lax` ikut terkirim pada navigasi GET
   dari Google). *Risiko:* pengguna yang logout/ganti akun di antara connect dan callback mendapat
   `?calendar=error` dan harus mengulang.
3. **Setting `CALENDAR_SYNC_MAX_RETRIES` / `…_RETRY_BACKOFF_*` tetap tidak dipakai** (rencana induk:
   "putuskan di Tahap 7"). Mengulang insert event setelah timeout bisa menggandakan event di kalender
   peserta; sync gagal sekarang sudah tercatat di log dan terulang pada edit rapat berikutnya. Setting
   dibiarkan (menghapus setting = menghapus kode Python, ditunda) dan didokumentasikan sebagai mati.
   *Risiko:* event yang gagal karena gangguan sesaat tetap tidak muncul sampai rapat diedit lagi.
4. **Tanpa migrasi, tanpa setting baru.** Kelompok butuh DB + JWT + setting Google
   (`GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET`, `GOOGLE_CALENDAR_REDIRECT_URI`,
   `GOOGLE_TOKEN_ENCRYPTION_KEY`, `GOOGLE_OAUTH_TOKEN_URL`, `CALENDAR_API_TIMEOUT_SECONDS`,
   `GOOGLE_CALENDAR_SYNC_ENABLED`). Gateway **tidak** menolak start bila kunci Fernet kosong/salah
   (sama dengan Python: callback gagal → `?calendar=error`, tercatat di log) — konsisten dengan sync
   Tahap 4. *Risiko:* salah konfigurasi baru ketahuan saat connect.
5. **Parser cookie meniru Starlette `cookie_parser`** (pisah `;`, tanpa `=` → nama kosong, strip,
   `http.cookies._unquote`); cookie dengan nama sama: yang terakhir menang (dict Python).
6. **Paritas memakai server Google tiruan yang sudah ada** (`parity/mock_gemini`, endpoint token
   tiruan Tahap 4) dan membandingkan: status, header (Location dinormalisasi: state JWT diganti
   penanda, tapi klaimnya di-decode dan dibandingkan), baris `google_calendar_credentials` (token
   didekripsi), request yang diterima server tiruan.

## Pengujian (hemat)

Paritas `make parity-calendar` ±12 kasus: connect (sukses, sync mati 404, tanpa cookie 401, cookie
rusak 401), callback (sukses baru, sukses update tanpa refresh_token, error param, state rusak,
state purpose salah, Google 400, cookie beda user → error), status (belum/sudah), disconnect.
Python: pytest untuk Ruling 2. Rust: unit parser cookie + `quote` Starlette.

## Yang tersisa untuk tahap "hapus Python" (tidak dikerjakan sekarang)

Migrasi + seed (`alembic upgrade head`, `app.services.seed`) di start backend-api; jawaban fallback
FastAPI (404/405/307, `/docs`, `/openapi.json`, HEAD); harness paritas & `ml/evaluation` di Python;
Celery (`process_recording` saat `PIPELINE_ENGINE=python`, pengingat saat `REMINDER_ENGINE=python`,
sync/notulen/sweep saat kelompoknya di Python).
