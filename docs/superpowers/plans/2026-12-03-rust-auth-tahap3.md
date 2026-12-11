# Auth, Profil, Admin ke Rust (Rewrite Tahap 3) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

## Context

Tahap 1 (pipeline) dan Tahap 2 (gateway proxy) selesai di branch `feature/backend-rust-pipeline`. Tahap 3 memindahkan 18 endpoint
yang dipakai semua tahap berikutnya — login/register/Google SSO/reset password (8 di `/api/v1/auth`) dan admin/audit
(10 di `/api/v1/admin`) — dari FastAPI ke Rust, di belakang saklar `GATEWAY_RUST_ROUTES` per kelompok, sambil memperbaiki
bug token tanpa cek `purpose` (keputusan lama). Keputusan sesi ini (2026-12-03): **error 422 dibuat Rust sendiri, identik
dengan Pydantic** (opsi B), bukan diteruskan ke FastAPI — mesin validasi ini dipakai lagi di tahap 4–6. Akibatnya Tahap 3
kira-kira **3 hari**; tiap kelompok bisa dinyalakan sendiri, jadi yang belum selesai tetap di Python.

**Goal:** Gateway menjawab sendiri kelompok rute `auth`, `profile`, `admin` dengan respons byte-identik FastAPI (termasuk 4xx/422/429/500), token Rust↔Python saling diterima, dan bug `purpose` diperbaiki di kedua engine.

**Architecture:** Crate lib baru `kioku-api` berisi handler + "FastAPI mini" (urutan pemrosesan request, validasi gaya Pydantic, bentuk error) + keamanan (JWT gaya python-jose, bcrypt gaya passlib, rate limit gaya slowapi, verifikasi ID token Google) + infra (sqlx, S3, SMTP). `kioku-gateway` tetap router/proxy: `routes::decide` mencocokkan pola path milik `kioku-api` untuk kelompok yang aktif, sisanya (termasuk 405/307/404) tetap diteruskan ke FastAPI. Fungsi "meniru Python" diuji dengan oracle yang dibangkitkan Python; endpoint diuji paritas HTTP (Python langsung vs gateway native) dengan normalisasi id/waktu/hash.

**Tech Stack:** Rust 2021, axum 0.8, sqlx 0.8 (runtime queries, `connect_lazy`), aws-sdk-s3, lettre 0.11 (tokio + rustls), reqwest 0.12 (rustls), hmac + sha2 + base64, bcrypt, rsa + x509-cert, multer, tempfile, serde_json (`preserve_order`, `float_roundtrip`), uuid 1; paritas pytest + httpx + boto3.

**Spec:** `C:\Users\acer\.claude\plans\kenapa-worker-diganti-ke-tender-tiger-of-1af2153c-7716-4558-adc1-83a136d7b861.md` (Tahap 3 + Lampiran inventaris), CLAUDE.md "Rust Gateway" + "Auth Model", rencana Tahap 2 `docs/superpowers/plans/2026-12-03-rust-gateway-tahap2.md`.

## Global Constraints

- Branch tetap `feature/backend-rust-pipeline`; PR di akhir semua tahap. `git diff frontend/` kosong.
- Setting: field + default di `backend/app/config.py` (satu-satunya default), didokumentasikan di `.env.example`, default Rust sama dan dicek lewat `parity/oracle/oracle.json` (`RUST_SETTINGS` di `gen_oracle.py`).
- Saklar default tetap proxy murni (`GATEWAY_RUST_ROUTES=""`). Kelompok baru: `auth`, `profile`, `admin`; nama tak dikenal → gateway menolak start. `.env` user tidak diubah kecuali user memutuskan.
- Alembic tetap pemilik skema; tahap ini **tidak** menambah migrasi. Rust menulis semua kolom eksplisit (tabel `users`/`audit_logs` tidak punya server default untuk `id`, `created_at`, `role`, `auth_provider`).
- FastAPI adalah acuan: kalau test paritas berbeda, perbaiki Rust, bukan test-nya. Waktu, UUID acak, hash, token dinormalisasi di test, formatnya tetap dicek.
- Upload avatar tidak boleh dimuat utuh ke RAM (spool ke file sementara, seperti Starlette).
- Tidak ada Learn by Doing / `TODO(human)` — Claude menulis semua kode.

## Review Focus

1. **Token lintas engine** — login lewat Rust lalu buka meeting (masih Python), atau sebaliknya; kalau ditolak, user ter-logout paksa (interceptor 401 frontend). Test: Task 6 `test_tokens_cross_engine`.
2. **Hash password lintas engine** — akun lama (hash passlib) harus bisa login lewat Rust, akun yang dibuat/di-reset lewat Rust harus bisa login lewat Python saat saklar dikembalikan; termasuk password unicode, >72 byte, dan NUL. Test: Task 4 `bcrypt_matches_passlib_oracle`, Task 6 `test_register_native_login_direct` (+ arah sebaliknya).
3. **Rate limit login** — per IP klien asli, request ke-11 dalam jendela → 429 `{"error":"Rate limit exceeded: 10 per 1 minute"}`; request 422 tidak dihitung; register/login/google punya kantong terpisah. Test: Task 4 `fixed_window_*`, Task 6 `test_rate_limit_sequence_matches`.
4. **Akun disuspend & superadmin terakhir** — token user yang baru disuspend langsung ditolak di request berikutnya; superadmin terakhir tidak bisa disuspend/didemote; admin tidak bisa menyentuh admin lain. Test: Task 8 `test_admin_matrix`.
5. **Avatar besar/aneh** — file 200 MB, file GIF bernama `.png`, PNG terpotong: pesan 400 sama dengan Python dan RAM gateway datar. Test: Task 7 `test_avatar_corpus_matches`, `test_avatar_oversize`; RAM di Task 9.

---

## Perilaku yang wajib identik (ringkas; sumber `routers/auth.py`, `routers/admin.py`, `services/auth.py`, `services/admin.py`, `services/email.py:171-194`, `services/storage.py:99-137`)

- **Urutan pemrosesan FastAPI 0.115.12** (dipakai semua handler): (1) baca body; JSON rusak → 422 `json_invalid` *sebelum* auth; multipart rusak → 400 `"There was an error parsing the body"` sebelum auth. (2) dependency berurutan: HTTPBearer (tanpa header/scheme/kredensial → 403 `"Not authenticated"`; scheme ≠ bearer, case-insensitive → 403 `"Invalid authentication credentials"`; pemisahan `partition(" ")`) → decode token → user ada & tidak disuspend → role. (3) error path/query lalu body dikumpulkan → satu 422. (4) rate limit slowapi (hanya register/login/google). (5) logika.
- **Body JSON**: content-type kosong → parse JSON; maintype `application` dengan subtype `json`/`*+json` (aturan `email.message.Message`) → parse JSON; lainnya → body mentah (bytes) → 422 `model_attributes_type`; body kosong → 422 `missing` `loc ["body"]`. Decode mengikuti `json.loads(bytes)` Python: deteksi encoding (utf-8/utf-8-sig/16/32), NaN/Infinity diterima, key dobel = nilai terakhir di posisi pertama, pesan & posisi error (indeks karakter) sama, UTF-8 rusak / int > 4300 digit → 500.
- **Bentuk 422**: `{"detail":[{"type","loc","msg","input"[,"ctx"]}]}`, tanpa `url`; `input` di-echo dengan aturan `json.dumps` Python (float `repr`, NaN/inf/lone surrogate → 500).
- **Respons**: JSON ringkas `ensure_ascii=False`, urutan field = skema; datetime gaya Pydantic (`…T…[.ffffff]Z`); UUID huruf kecil; 204 tanpa body; 500 = `Internal Server Error` `text/plain; charset=utf-8` **tanpa header CORS**; `IntegrityError` (SQLSTATE kelas 23) → 409 pesan global; 429 body `{"error": ...}`.
- **Auth**: JWT HS256, header `{"alg":"HS256","typ":"JWT"}`, payload berurutan `sub`,`exp` (reset: `sub`,`purpose`,`exp`), validasi klaim gaya python-jose 3.5 (leeway 0; `exp`/`nbf`/`iat` dikonversi `int()`, `aud` ada → tolak, `sub`/`jti` harus str). **Perbaikan bug:** token yang punya klaim `purpose` → 401 `"Token tidak valid atau sudah expired"` (Python & Rust). Login/Google tidak mengecek suspend (dipertahankan).
- **bcrypt** gaya passlib 1.7.4 + bcrypt 4.0.1: `$2b$`, cost 12, potong 72 byte, NUL di password → 500, hash rusak (mis. `"x"`) → 500 saat verify.
- **Rate limit**: jendela tetap per (endpoint, IP) mulai dari hit pertama, 60 dtk, hitungan tetap naik saat sudah lewat batas; IP = `resolve_client` gateway.
- **Google**: sertifikat PEM X.509 dari `GOOGLE_ID_TOKEN_CERTS_URL`, RS256, `kid` dicari (tanpa `kid` → coba semua), wajib `iat` & `exp` (skew 0), `aud` hanya dicek kalau `GOOGLE_CLIENT_ID` tidak kosong, `iss` ∈ {`accounts.google.com`, `https://accounts.google.com`}, `email_verified` dengan truthiness Python; urutan linking: `google_sub` → email persis → buat akun `auth_provider=google`.
- **Avatar**: urutan cek ekstensi → ukuran → baca gambar → format cocok (pesan di `services/auth.py:217-247`); deteksi meniru `PIL.Image.open` + `verify()` (Pillow 11.0.0) termasuk batas decompression bomb; key `avatars/{user_id}/{uuid4}.{ext}`; policy public-read tiap upload; objek lama dihapus best-effort setelah commit.
- **Admin**: semua aturan di `services/admin.py` (urutan cek, no-op idempoten tanpa audit, teks `reason` role, scoping audit log, metadata meeting termasuk yang soft-deleted). Email reset dikirim sinkron sebelum audit di-commit; gagal SMTP → 500 tanpa audit.

## Perbedaan yang disengaja (dicatat, bukan kesalahan)

- Bug `purpose` diperbaiki di Python dan Rust (perubahan perilaku untuk keduanya).
- Sertifikat Google di-cache sesuai `Cache-Control: max-age` (Python mengambil ulang tiap login).
- Email reset dari Rust boleh membawa header `Date`/`Message-ID` tambahan; yang dibandingkan: Subject, From, To, struktur MIME, isi HTML.
- Klaim token yang hanya bisa dibuat pemegang `JWT_SECRET_KEY` (mis. `sub` berbentuk `urn:uuid:` yang di Python jadi 500) tidak ditiru; corpus oracle hanya berisi bentuk yang bisa dibuat kode Kioku + manipulasi tanpa secret.
- 405 (metode salah), 307 (slash di akhir), 404 di path kelompok ini tetap dijawab FastAPI lewat proxy sampai Tahap 7.
- Respons native tanpa header `server: uvicorn` (sama seperti Tahap 2).

## Di luar cakupan

Endpoint Calendar (`/auth/google/calendar/*`, `/me/calendar-status`) → Tahap 7; seed akun (tetap saat boot backend-api); rate limit check-in → Tahap 4. **Temuan, tidak diperbaiki tanpa keputusan user:** token reset bisa dipakai berkali-kali selama 30 menit padahal email bilang "cuma bisa dipakai sekali".

---

## Peta file

| File | Tanggung jawab |
|---|---|
| `backend/app/services/auth.py`, `routers/auth.py`, `services/email.py`, `config.py`, `.env.example` | Perbaikan `purpose`, setting baru dipakai Python |
| `backend/tests/test_token_purpose.py` (baru) | Test bug `purpose` di Python |
| `backend-rs/kioku-common/src/pyjson.rs` (baru) | `json.loads(bytes)`/`json.dumps` gaya Python, `float_repr` |
| `backend-rs/kioku-common/src/pycompat.rs` | + `py_isoformat_utc` |
| `backend-rs/kioku-common/src/s3.rs` (baru, feature `s3`) | Builder klien S3 dipindah dari `kioku-pipeline/src/storage.rs` |
| `backend-rs/kioku-api/` (baru, lib) | `config.rs`, `routes.rs` (pola path), `fastapi/{body,validate,error,auth}.rs`, `security/{jwt,password,ratelimit,google}.rs`, `infra/{db,storage,mail,image}.rs`, `handlers/{auth,profile,admin}.rs` |
| `backend-rs/kioku-gateway/src/{routes,proxy,config,main}.rs` | Kelompok baru, `Decision::Api`, `AppState.api` |
| `backend-rs/Dockerfile` | Target `gateway` + `ca-certificates` |
| `docker-compose.yml` | Env paritas (anchor) untuk DB/JWT/SMTP/MinIO/Google, `parity-gw-native` kelompok baru |
| `parity/mock_gemini/app.py` | + `/oauth2/v1/certs` (sertifikat uji) |
| `parity/oracle/gen_oracle.py`, `oracle.json` | Corpus baru: json, float, datetime, pydantic, jwt, bcrypt, image, content-type |
| `parity/auth/{conftest,helpers,test_auth,test_profile,test_admin,test_validation}.py` (baru) | Paritas HTTP berstatus (DB/MinIO/Mailhog) |
| `Makefile`, `CLAUDE.md` | `parity-auth` masuk `parity`; dokumentasi |

## Setting baru (semua di `config.py` + `.env.example`)

| Nama | Default | Dipakai | Arti |
|---|---|---|---|
| `AUTH_RATE_LIMIT_PER_MINUTE` | `10` | Python + Rust | Menggantikan literal `"10/minute"` di `routers/auth.py` |
| `PASSWORD_RESET_TOKEN_EXPIRE_MINUTES` | `30` | Python + Rust | Menggantikan literal 30 di token & teks email |
| `GOOGLE_ID_TOKEN_CERTS_URL` | `https://www.googleapis.com/oauth2/v1/certs` | Python + Rust | Supaya paritas bisa memakai sertifikat tiruan |
| `GATEWAY_DB_MAX_CONNECTIONS` | `5` | Rust | Ukuran pool Postgres gateway |

Setting lama yang kini dibaca gateway (default Rust = Python, masuk `RUST_SETTINGS`): `DATABASE_URL`, `JWT_SECRET_KEY`, `JWT_EXPIRE_MINUTES`, `GOOGLE_CLIENT_ID`, `GOOGLE_SSO_ENABLED`, `SMTP_HOST`, `SMTP_PORT`, `SMTP_USER`, `SMTP_PASSWORD`, `SMTP_USE_TLS`, `APP_BASE_URL`, `MINIO_ENDPOINT`, `MINIO_PUBLIC_ENDPOINT`, `MINIO_ACCESS_KEY`, `MINIO_SECRET_KEY`, `MINIO_BUCKET`. Setting wajib (tanpa default) hanya dituntut kalau kelompok yang memakainya aktif, jadi gateway proxy murni tetap jalan tanpa setting itu.

---

### Task 1: Persiapan di Python (bug `purpose` + setting bersama)

**Files:**
- Create: `docs/superpowers/plans/2026-12-03-rust-auth-tahap3.md` (salinan rencana ini), `backend/tests/test_token_purpose.py`
- Modify: `backend/app/config.py`, `.env.example`, `backend/app/services/auth.py`, `backend/app/routers/auth.py`, `backend/app/services/email.py`
- Memory: `rust-rewrite-plan.md` (keputusan 422 = opsi B)

**Interfaces:**
- Produces: `_decode_user_token` menolak payload yang punya key `purpose`; `create_password_reset_token` memakai `settings.PASSWORD_RESET_TOKEN_EXPIRE_MINUTES`; `authenticate_google` memanggil `google_id_token.verify_token(token, request, audience=settings.GOOGLE_CLIENT_ID, certs_url=settings.GOOGLE_ID_TOKEN_CERTS_URL)` lalu cek `idinfo["iss"]` ∈ `_GOOGLE_ISSUERS` (lempar `GoogleAuthError`) — persis yang dilakukan `verify_oauth2_token`.

- [ ] **Step 1: Test gagal** `test_token_purpose.py`: `test_password_reset_token_rejected_as_access_token` dan `test_calendar_state_token_rejected_as_access_token` (GET `/api/v1/auth/me` → 401, detail `"Token tidak valid atau sudah expired"`, header `www-authenticate: Bearer`); `test_access_token_still_accepted`.
- [ ] **Step 2:** `make test` → dua test pertama FAIL (200).
- [ ] **Step 3:** Implementasi perbaikan + 4 setting baru + pemakaian di Python (decorator `f"{settings.AUTH_RATE_LIMIT_PER_MINUTE}/minute"`, teks email `berlaku {…} menit`).
- [ ] **Step 4:** `make test` hijau seluruhnya (termasuk `test_env_example.py`, `test_password_reset.py`).
- [ ] **Step 5:** Commit `fix(auth): reject purpose-scoped tokens as access tokens; share auth settings`.

### Task 2: `pyjson` + datetime gaya Pydantic di `kioku-common`

**Files:** Create `backend-rs/kioku-common/src/pyjson.rs`; Modify `kioku-common/src/{lib,pycompat}.rs`, `Cargo.toml`, `parity/oracle/gen_oracle.py`, `oracle.json`

**Interfaces:**
- Produces:
  ```rust
  pub enum PyValue { Null, Bool(bool), Int(String /* digit kanonik */), Float(f64), Str(PyStr), List(Vec<PyValue>), Dict(Vec<(PyStr, PyValue)>) }
  pub struct PyStr { pub text: String, pub lone_surrogate: bool }   // lone surrogate disimpan sebagai U+FFFD + flag
  pub enum LoadError { Json { msg: String, pos: usize }, Fatal(String) } // Fatal → 500 (UnicodeDecodeError, batas digit int)
  pub fn loads(bytes: &[u8]) -> Result<PyValue, LoadError>
  pub fn dumps(v: &PyValue) -> Result<String, DumpError>          // separators (",",":"), ensure_ascii=False, allow_nan=False
  pub fn float_repr(f: f64) -> String
  pub fn truthy(v: &PyValue) -> bool
  // pycompat
  pub fn py_isoformat_utc(dt: chrono::DateTime<Utc>) -> String       // gaya serializer Pydantic
  ```
  `loads` adalah port `json.decoder` pure-Python (bukan serde) supaya pesan & posisi error sama.

- [ ] **Step 1:** Tambah corpus di `gen_oracle.py`: `json_loads` (≥40 kasus, input base64 → hasil `dumps` atau `{msg,pos}` atau `fatal`: koma berlebih, kosong, spasi saja, `[]`, `"s"`, `NaN`, `1e400`, `-0`, `1.0`, `1E5`, int 5000 digit, key dobel, BOM utf-8, utf-16 LE/BE, UTF-8 rusak, `\ud800`, kontrol mentah di string, escape salah, data ekstra, kedalaman), `float_repr` (≥20: `1e-05`, `1e16`, `0.1`, `123456789012345680.0`, `-0.0`, `5e-324`), `isoformat` (mikrodetik 0 & bukan 0). Regenerasi oracle.
- [ ] **Step 2: Test gagal** di `pyjson.rs`/`pycompat.rs`: `loads_matches_python_oracle`, `dumps_roundtrip_matches_python`, `float_repr_matches_python`, `isoformat_matches_pydantic`. `make rs-test` → FAIL.
- [ ] **Step 3:** Implementasi; `make rs-test` hijau.
- [ ] **Step 4:** Commit `feat(common): Python-exact JSON loads/dumps and Pydantic datetime format`.

### Task 3: Crate `kioku-api` — "FastAPI mini" (body, validasi, error)

**Files:** Create `backend-rs/kioku-api/{Cargo.toml, src/lib.rs, src/fastapi/{mod,body,validate,error}.rs}`; Modify `backend-rs/Cargo.toml`, `gen_oracle.py`, `oracle.json`

**Interfaces:**
- Consumes: `kioku_common::pyjson::*`.
- Produces:
  ```rust
  pub enum LocPart { Key(&'static str), Index(usize) }
  pub struct ErrorItem { pub kind: &'static str, pub loc: Vec<LocPart>, pub msg: String, pub input: PyValue, pub ctx: Option<Vec<(&'static str, PyValue)>> }
  pub enum ApiError {
      Detail { status: StatusCode, detail: String, bearer_challenge: bool },
      Validation(Vec<ErrorItem>), RateLimited(String), Integrity, Internal(anyhow::Error),
  }
  impl ApiError { pub fn into_response(self) -> (Response<Body>, bool /* pakai CORS? false untuk 500 */) }
  impl From<sqlx::Error> for ApiError   // SQLSTATE kelas "23" → Integrity, lainnya Internal

  pub enum BodyInput { Absent, Json(PyValue), Raw(Vec<u8>) }
  pub fn content_maintype_subtype(ct: Option<&str>) -> (String, String) // aturan email.message
  pub fn decode_json_body(ct: Option<&str>, bytes: &[u8]) -> Result<BodyInput, ApiError> // json_invalid → Validation

  // validate.rs — semantik Pydantic 2.13.4 lax untuk input Python
  pub fn body_object(b: &BodyInput) -> Result<&[(PyStr, PyValue)], ErrorItem>
  pub fn field_str(obj, name: &'static str) -> Result<String, ErrorItem>                 // missing / string_type
  pub fn field_opt_str(obj, name: &'static str) -> Result<Option<Option<String>>, ErrorItem> // None = tidak dikirim
  pub fn field_enum(obj, name: &'static str, allowed: &[&'static str]) -> Result<&'static str, ErrorItem>
  pub fn path_uuid(raw: &str, name: &'static str) -> Result<Uuid, ErrorItem>              // uuid_parsing; pesan uuid crate
  pub fn query_int(raw: Option<&str>, name: &'static str, default: i64, ge: i64, le: Option<i64>) -> Result<i64, ErrorItem>
  ```
  Pengumpulan error memakai urutan FastAPI: path → query → body (field sesuai urutan skema). Body object salah tipe menghentikan validasi field.

- [ ] **Step 1:** Corpus oracle `pydantic` (dibangkitkan dengan `TypeAdapter`/model asli dari `app.schemas`, `exc.errors(include_url=False)` lewat `jsonable_encoder`): `str` (int, float, bool, null, list, dict, str), `Optional[str]`, enum `UserRole` (`"Admin"`, `""`, `1`), UUID (≥15 bentuk: huruf besar, tanpa tanda hubung, kurung kurawal, `urn:uuid:`, kepanjangan, karakter asing di posisi berbeda, kosong), int query (`"0"`, `"201"`, `"abc"`, `"5.0"`, `" 5"`, `"+5"`, `"1_0"`, `""`, `"٣"`), body bukan objek, body kosong; dan `content_type` (≥12 header: kosong, `application/json; charset=utf-8`, `Application/JSON`, `application/vnd.api+json`, `text/json`, `application`, `multipart/form-data`).
- [ ] **Step 2: Test gagal** `validate_matches_pydantic_oracle`, `content_type_matches_email_message`, `error_body_shape` (bytes persis `{"detail":[{"type":"missing","loc":["body","password"],"msg":"Field required","input":{"email":"a@b.c"}}]}`), `internal_error_has_no_cors` (status 500, `text/plain; charset=utf-8`, flag CORS false).
- [ ] **Step 3:** Implementasi; `make rs-test` hijau.
- [ ] **Step 4:** Commit `feat(api): FastAPI-compatible body decoding, validation errors and error responses`.

### Task 4: Keamanan — JWT, bcrypt, rate limit, Google

**Files:** Create `backend-rs/kioku-api/src/security/{mod,jwt,password,ratelimit,google}.rs`; Modify `gen_oracle.py`, `oracle.json`

**Interfaces:**
- Produces:
  ```rust
  // jwt.rs (hmac + sha2 + base64; bukan crate jsonwebtoken karena urutan header & aturan klaim jose)
  pub fn encode_hs256(claims: &[(&str, PyValue)], secret: &str) -> String
  pub enum JwtError { Invalid, Expired, Fatal /* int(None) dsb. → 500 */ }
  pub fn decode_hs256(token: &str, secret: &str, now: i64) -> Result<Vec<(PyStr, PyValue)>, JwtError>
  pub fn access_token(sub: Uuid, secret: &str, expire_minutes: i64, now: i64) -> String
  pub fn password_reset_token(sub: Uuid, secret: &str, expire_minutes: i64, now: i64) -> String
  pub fn access_subject(claims) -> Option<Uuid>        // None bila tanpa sub / bukan UUID / ADA `purpose`
  pub fn reset_subject(claims) -> Option<Uuid>         // purpose == "password_reset"
  // password.rs
  pub const PASSLIB_BCRYPT_ROUNDS: u32 = 12;           // dicek oracle (passlib default_rounds)
  pub async fn hash_password(pw: String) -> Result<String, ApiError>          // spawn_blocking; NUL → Internal
  pub async fn verify_password(pw: String, hash: String) -> Result<bool, ApiError> // hash rusak → Internal
  // ratelimit.rs
  pub struct FixedWindow { /* Mutex<HashMap<(&'static str, IpAddr), (u32, Instant)>> */ }
  impl FixedWindow { pub fn new(per_minute: u32) -> Self; pub fn hit(&self, endpoint: &'static str, ip: IpAddr, now: Instant) -> bool; pub fn limit_text(&self) -> String }
  // google.rs
  pub struct GoogleVerifier { /* reqwest::Client, certs_url, client_id, cache */ }
  pub enum GoogleError { Invalid, Fatal }
  impl GoogleVerifier { pub async fn verify(&self, token: &str, now: i64) -> Result<Vec<(PyStr, PyValue)>, GoogleError> }
  ```
  `FixedWindow` membuang entri kedaluwarsa saat ukuran map melewati ambang (tidak tumbuh tanpa batas).

- [ ] **Step 1:** Corpus oracle: `jwt_encode` (sub+exp tetap → token python-jose persis, akses & reset), `jwt_decode` (token disusun & ditandatangani secret uji: kedaluwarsa tepat `now`/`now-1`, `exp` string angka / float / null, `nbf` masa depan, `iat` bukan angka, `aud` ada, `sub` int, header `alg` none/HS512, signature salah, padding base64 ekstra, segmen kurang, payload array) → `ok`/`invalid`/`expired`/`fatal`; `bcrypt` (hash passlib untuk `"rahasia"`, unicode, 80 byte, persis 72 byte, plus verdict verify untuk hash `$2a$`/`$2y$`/`"x"`/password ber-NUL) dan `passlib_default_rounds`; `limits_text` (`"10 per 1 minute"`).
- [ ] **Step 2: Test gagal**: `jwt_encode_matches_jose`, `jwt_decode_matches_jose`, `purpose_claim_is_not_an_access_token`, `bcrypt_matches_passlib_oracle`, `rust_hash_verifies_with_same_rules` (hash Rust lalu verify Rust; verify oleh passlib diuji di Task 6), `fixed_window_allows_10_then_blocks` (11 hit → 10 true, 1 false; setelah 60 dtk dari hit pertama → true lagi; endpoint berbeda tidak saling memengaruhi), `google_verify_cases` (server sertifikat tiruan in-process + kunci RSA uji: sah, `kid` tak dikenal, tanpa `kid`, kedaluwarsa, `iat` masa depan, tanpa `iat`, `aud` salah, `aud` diabaikan saat client id kosong, `iss` salah, tanda tangan salah, sertifikat tak terjangkau → `Invalid`; `iss` hilang → `Fatal`).
- [ ] **Step 3:** Implementasi; `make rs-test` hijau.
- [ ] **Step 4:** Commit `feat(api): jose-compatible JWT, passlib-compatible bcrypt, slowapi-style limiter, Google ID token verifier`.

### Task 5: Infra + sambungan ke gateway

**Files:** Create `backend-rs/kioku-common/src/s3.rs`, `backend-rs/kioku-api/src/{config,routes,state}.rs`, `src/infra/{db,storage,mail}.rs`, `src/fastapi/auth.rs`; Modify `kioku-pipeline/src/storage.rs` (pakai `kioku_common::s3`), `kioku-gateway/src/{routes,proxy,config,main}.rs`, `kioku-gateway/tests/proxy.rs` (`test_config`), `backend-rs/Dockerfile` (`ca-certificates` di target `gateway`), `gen_oracle.py` (`RUST_SETTINGS`), `oracle.json`

**Interfaces:**
- Produces:
  ```rust
  // kioku-api
  pub enum Group { Auth, Profile, Admin }
  pub enum ApiRoute { Register, Login, Google, ResetConfirm, MeGet, MePatch, AvatarPost, AvatarDelete,
                      AdminUsers, Suspend, Unsuspend, Role, ResetPassword, AccessRequest, DeleteMeeting, DeleteRecording, AuditLogs, AdminMeetings }
  pub struct Matched { pub route: ApiRoute, pub group: Group, pub params: Vec<String> /* segmen ter-decode, belum divalidasi */ }
  pub fn match_route(method: &Method, decoded_path: &str) -> Option<Matched>   // metode & path persis; tanpa slash akhir
  pub fn match_path_any_method(decoded_path: &str) -> Option<Group>          // untuk preflight
  pub struct ApiConfig { /* field dari tabel setting; from_env(&Env, needs: &[Group]) */ }
  pub const DEFAULTS: &[(&str, &str)];
  pub struct ApiState { pub cfg: ApiConfig, pub db: PgPool /* connect_lazy */, pub s3: aws_sdk_s3::Client, pub limiter: FixedWindow, pub google: GoogleVerifier, pub mailer: Mailer }
  pub async fn handle(st: &ApiState, m: Matched, req: Request<Body>, client_ip: IpAddr) -> (Response<Body>, bool /* CORS */)
  pub struct CurrentUser { pub id: Uuid, pub name: String, pub email: String, pub role: Role, /* + kolom profil */ }
  pub async fn bearer_user(st: &ApiState, headers: &HeaderMap) -> Result<CurrentUser, ApiError>  // urutan Task 1/Perilaku
  pub fn require_admin(u: &CurrentUser) -> Result<(), ApiError>; pub fn require_superadmin(u: &CurrentUser) -> Result<(), ApiError>
  pub trait UserLookup { async fn user_by_id(&self, id: Uuid) -> Result<Option<CurrentUser>, ApiError>; } // PgPool & mock test
  pub struct Mailer { /* lettre AsyncSmtpTransport dari setting SMTP_* */ }
  impl Mailer { pub async fn send_password_reset(&self, to_email: &str, to_name: &str, token: &str) -> Result<(), ApiError> }
  pub struct Storage { /* s3 client + bucket + public endpoint */ }
  impl Storage { pub async fn put_avatar(&self, user_id: Uuid, ext: &str, file: &Path) -> Result<String, ApiError>; pub async fn delete_best_effort(&self, key: &str); pub fn avatar_url(&self, key: &str) -> String }
  // gateway
  RouteGroup += Auth, Profile, Admin ("auth" | "profile" | "admin")
  Decision += Api(kioku_api::Matched)   // decide(): path di-percent-decode (gaya unquote uvicorn) sebelum dicocokkan
  AppState += api: Option<Arc<ApiState>> // Some hanya bila ada kelompok kioku-api aktif
  ```
  `handle` sementara menjawab 501 untuk semua `ApiRoute` (diisi Task 6–8). Preflight path kelompok aktif dijawab `cors_preflight`.

- [ ] **Step 1: Test gagal**: perluas `decide_matrix` (18 rute × metode benar → `Api`; HEAD/PUT/slash akhir/huruf besar/kelompok mati → `Proxy`; `/api/v1/auth/google/calendar/connect` & `/api/v1/me/calendar-status` → `Proxy`; `/api/v1/admin/users/%7Babc%7D/suspend` → `Api` dengan param `{abc}`; preflight di `/api/v1/admin/users/x/role` → `Preflight`); `config::unknown_group_rejected`; `api_config_requires_jwt_only_when_group_enabled`; `defaults_match_python` untuk `kioku_api::DEFAULTS`; `bearer_matrix` di `fastapi/auth.rs` (tanpa header, `Basic x`, `Bearer`, `Bearer  x`, `bearer <token>` → hasil sesuai FastAPI; DB di-mock lewat trait `UserLookup`).
- [ ] **Step 2:** Implementasi; `make rs-test` hijau; test proxy Tahap 2 tetap hijau.
- [ ] **Step 3:** Commit `feat(gateway): mount kioku-api route groups (auth, profile, admin) behind the switch`.

### Task 6: Kelompok `auth` + harness paritas berstatus

**Files:** Create `backend-rs/kioku-api/src/handlers/auth.rs`, `parity/auth/{conftest,helpers,test_auth,test_validation}.py`; Modify `docker-compose.yml`, `parity/mock_gemini/app.py`, `Makefile`

**Interfaces:**
- Consumes: Task 3–5.
- Produces (paritas):
  - Compose: anchor `x-parity-api-env` += `DATABASE_URL=…/meetmate_parity`, `MINIO_BUCKET=kioku-parity`, `SMTP_HOST=mailhog`, `SMTP_PORT=1025`, `JWT_SECRET_KEY=parity-secret`, `GOOGLE_CLIENT_ID=parity-client.apps.googleusercontent.com`, `GOOGLE_ID_TOKEN_CERTS_URL=http://mock-gemini:8090/oauth2/v1/certs`, `APP_BASE_URL=http://app.test`; `parity-gw-native`: `GATEWAY_RUST_ROUTES=health,config,auth,profile,admin`, `GATEWAY_TRUSTED_PROXIES=0.0.0.0/0,::/0` (supaya tiap test memilih IP klien lewat `X-Forwarded-For` → kantong rate limit terisolasi; `parity-gw-proxy` tetap tak tepercaya untuk test spoof Tahap 2).
  - `mock_gemini/app.py`: `GET /oauth2/v1/certs` → `{kid: PEM}` dari kunci uji tetap di `parity/mock_gemini/google_test_key.pem` (dibuat sekali, di-commit; hanya untuk uji).
  - `helpers.py`: `run_on(target, seed, request) -> Snapshot` (truncate → seed dengan UUID & waktu tetap → kirim dengan `X-Forwarded-For` unik → ambil respons + isi tabel `users`, `audit_logs`, `meetings`, `recordings`); `normalize(snapshot)` (UUID baru → `<id1>`…, waktu → `<ts>` setelah cek regex Pydantic, `password_hash` → hasil `passlib.verify(expected_pw)`, token → klaim ter-decode dengan `exp-now` dibulatkan ke menit); `assert_parity(case)` menjalankan `direct` lalu `native` dan membandingkan.
  - `make parity-auth` (ensure_db → up `mock-gemini parity-api parity-gw-proxy parity-gw-native` → pytest `/app/parity/auth`), dipanggil `make parity` setelah `parity-gateway`.

- [ ] **Step 1: Test gagal** `test_auth.py` (parametrize kasus, masing-masing `assert_parity`): register sukses / email dobel (huruf besar-kecil beda = akun beda) / string kosong; login benar / salah / email tak ada / akun Google (hash null) / hash rusak `"x"` (500) / user disuspend (tetap dapat token); google sah (akun baru, linking by email, by `google_sub`), `email_verified` false/`"false"`, `aud` salah, kedaluwarsa, SSO dimatikan (404, tetap dihitung rate limit); reset confirm sah / token akses / token kedaluwarsa / user hilang / dua kali pakai token yang sama (keduanya 200 — perilaku lama). Plus: `test_tokens_cross_engine` (token login native → `GET /api/v1/meetings` di direct 200; token Python → `GET /auth/me` di native 200), `test_register_native_login_direct` dan sebaliknya (password unicode & 80 byte), `test_purpose_tokens_rejected_everywhere`, `test_rate_limit_sequence_matches` (12 login per target dengan IP sama → status `[200|401]*10 + [429]*2`, body 429 sama; 422 tidak dihitung; register & login kantong terpisah).
- [ ] **Step 2: Test gagal** `test_validation.py`: corpus ≥40 request rusak untuk endpoint kelompok `auth` (JSON rusak sebelum auth, field hilang/salah tipe, body array/string, content-type `text/plain` & `application/x+json`, body kosong, NaN/1e400 di field yang di-echo, key dobel, BOM, utf-16, UTF-8 rusak) → `assert_parity`.
- [ ] **Step 3:** Implementasi `handlers/auth.rs`; `make parity-auth` hijau (test Tahap 1–2 tetap hijau lewat `make parity`).
- [ ] **Step 4:** Commit `feat(api): native auth group (register, login, Google SSO, reset confirm) with HTTP parity`.

### Task 7: Kelompok `profile` (me + avatar)

**Files:** Create `backend-rs/kioku-api/src/handlers/profile.rs`, `src/infra/image.rs`, `parity/auth/test_profile.py`, fixture gambar di `parity/auth/fixtures/` (dibangkitkan skrip `gen_images.py` dengan Pillow); Modify `gen_oracle.py`, `oracle.json`

**Interfaces:**
- Produces:
  ```rust
  pub enum PilOutcome { Format(&'static str) /* "JPEG","PNG","WEBP","GIF","BMP",… */, Unreadable }
  pub fn pil_open_verify(bytes: &[u8]) -> PilOutcome   // meniru Image.open + .format + verify(), batas decompression bomb Pillow 11
  pub async fn spool_multipart(req: Request<Body>) -> Result<SpooledForm, ApiError> // multer → file sementara; error parse → 400 "There was an error parsing the body"; batas Starlette (1000 file/field, 1 MiB field non-file)
  ```
- [ ] **Step 1:** Corpus oracle `pil` dari fixture: PNG/JPEG (baseline, progresif, CMYK)/WEBP (lossy, lossless, animasi)/GIF/BMP/TIFF/ICO, PNG CRC salah, PNG terpotong sebelum & sesudah IDAT, JPEG terpotong setelah SOF, WEBP terpotong, byte acak, file kosong, PNG berdimensi bom (IHDR 20000×20000) → format atau `unreadable`. Test gagal `pil_matches_pillow_oracle`.
- [ ] **Step 2: Test gagal** `test_profile.py`: GET me (avatar null / ada → `avatar_url` sama); PATCH me (field sebagian, `null` di job_title, `name: null` → 409, `email: null` → 409, email milik orang lain → 400, email sendiri → 200, field ekstra `role` diabaikan); `test_avatar_corpus_matches` (tiap fixture × ekstensi yang cocok/tidak, nama tanpa titik, `IMG.PNG`; bandingkan respons + objek di bucket: byte & content-type; objek lama terhapus); `test_avatar_oversize` (5 MB + 1 byte → 400; 200 MB lewat generator → 400 sama, RAM dicek di Task 9); multipart rusak / tanpa field `file` / `file` berupa teks / dua field `file` / content-type JSON; DELETE avatar dengan & tanpa avatar.
- [ ] **Step 3:** Implementasi; `make rs-test` dan `make parity-auth` hijau.
- [ ] **Step 4:** Commit `feat(api): native profile group (me, avatar) with Pillow-compatible image check`.

### Task 8: Kelompok `admin` (+ email reset)

**Files:** Create `backend-rs/kioku-api/src/handlers/admin.rs`, `parity/auth/test_admin.py`

**Interfaces:**
- Consumes: `Mailer::send_password_reset(to_email: &str, to_name: &str, token: &str) -> Result<(), ApiError>` (Task 5; MIME `multipart/mixed` berisi satu `text/html; charset=utf-8` base64, teks persis `services/email.py:177-185` dengan menit dari setting; SMTP_SSL bila `SMTP_USE_TLS`, login bila user & password terisi, tanpa STARTTLS).
- [ ] **Step 1: Test gagal** `test_admin.py`:
  - `test_admin_matrix`: aktor {user, admin, superadmin, superadmin disuspend} × target {user, admin, superadmin, diri sendiri, tak ada} × aksi {suspend, unsuspend, role ke tiap nilai, reset-password}, termasuk superadmin terakhir, superadmin disuspend yang tidak ikut dihitung, no-op idempoten (tanpa audit).
  - `test_reset_password_email_matches`: email dicari di Mailhog per penerima unik (`/api/v2/search?kind=to`), bandingkan Subject/From/To/struktur MIME/HTML (token dalam link di-decode: `sub` benar, `purpose`, umur 30 menit); akun Google → 400; SMTP mati (`SMTP_PORT` salah di service khusus) → 500 tanpa audit.
  - `test_meeting_content_access` (meeting dengan transcript bersegmen float `1.5`, `2.0`, `0.1`, unicode; tanpa transcript/summary; soft-deleted; tidak ada; `reason` kosong), `test_soft_delete_meeting_recording` (204 body kosong + header sama, idempoten, 404), `test_list_users_meetings` (urutan peserta/meeting yang sama-waktu dinormalisasi), `test_audit_logs` (admin vs superadmin, aktor null dari seeder, limit/offset batas).
  - Corpus 422/403 khusus admin di `test_validation.py`: UUID path aneh (lihat corpus Task 3) dengan & tanpa token (403 menang atas 422), `limit`/`offset` aneh, role `"Admin"`, body role hilang.
- [ ] **Step 2:** Implementasi; `make parity-auth` hijau.
- [ ] **Step 3:** Commit `feat(api): native admin group (users, roles, reset email, content access, soft delete, audit)`.

### Task 9: Dokumentasi, uji manual, ukur RAM

**Files:** Modify `CLAUDE.md` (bagian "Rust Gateway": kelompok `auth`/`profile`/`admin`, crate `kioku-api`, aturan "FastAPI mini" & pyjson, `make parity-auth`, setting baru; "Auth Model": perbaikan `purpose`), memory `rust-rewrite-plan.md`.

- [ ] **Step 1:** `make rs-test`, `make test`, `make parity` → semua hijau (catat jumlah test).
- [ ] **Step 2:** Uji manual di browser dengan `GATEWAY_RUST_ROUTES=health,config,auth,profile,admin` (`docker compose up -d gateway`): register → login → lengkapi profil → upload & hapus avatar → login Google asli → sebagai superadmin: promote, suspend (user tersebut langsung ter-logout), reset password (email di Mailhog → set password baru → login), buka konten meeting dengan alasan, lihat audit log. Lalu kosongkan saklar → user yang sama tetap login di Python (token & hash lintas engine).
- [ ] **Step 3:** `docker stats --no-stream` gateway: diam, saat 20 login beruntun (bcrypt), saat upload avatar 200 MB ditolak; target tetap puluhan MB.
- [ ] **Step 4:** Kembalikan `.env` user ke `GATEWAY_RUST_ROUTES=` kecuali user memutuskan lain; update memory (status Tahap 3, hasil RAM, temuan token reset bisa dipakai ulang).
- [ ] **Step 5:** Commit `docs: document native auth/profile/admin groups (rewrite stage 3)`.

## Jadwal (±3 hari)

- **Hari 1:** Task 1–3. **Hari 2:** Task 4–6 (kelompok `auth` hidup). **Hari 3:** Task 7–9.
- Kalau waktu habis: kelompok yang paritasnya belum hijau tidak dinyalakan; dilanjutkan sesi berikutnya. Code review (`/code-review high`) di percakapan terpisah setelah selesai.

## Verifikasi akhir Tahap 3

1. `make test` (termasuk `test_token_purpose.py`), `make rs-test`, `make parity` (pipeline + gateway + auth) hijau.
2. Uji manual Task 9 Step 2 lulus dengan saklar `auth,profile,admin`, lalu rollback ke proxy murni tanpa user ter-logout.
3. RAM gateway tetap puluhan MB saat beban login & upload ditolak.
