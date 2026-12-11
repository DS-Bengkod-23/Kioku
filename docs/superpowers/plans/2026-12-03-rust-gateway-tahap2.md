# Gateway Rust (Rewrite Tahap 2) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Gateway Rust (`kioku-gateway`) mengambil alih port 8000: request yang rutenya sudah "dimiliki" Rust dijawab sendiri (`GET /health`, `GET /api/v1/config`), semua yang lain diteruskan apa adanya ke FastAPI yang pindah ke jaringan internal.

**Architecture:** Pola *strangler*. Satu handler axum menangkap semua request, lalu tabel rute murni (`native_route`) memutuskan: jawab sendiri, atau teruskan ke `GATEWAY_UPSTREAM_URL` lewat klien hyper (body di-stream dua arah, tanpa normalisasi path, tanpa mengikuti redirect). Kelompok rute yang dijawab Rust dipilih lewat `GATEWAY_RUST_ROUTES` di `.env`, jadi tiap kelompok bisa dikembalikan ke Python tanpa build ulang. FastAPI percaya `X-Forwarded-For` dari gateway (`FORWARDED_ALLOW_IPS=*`), dan gateway **menimpa** header itu dengan IP klien hasil hitungannya sendiri supaya rate limit tetap per klien dan tidak bisa dipalsukan.

**Tech Stack:** Rust 2021, tokio, axum 0.8, hyper 1 + hyper-util 0.1 (`client-legacy`, `http1`, `tokio`), http-body-util, ipnet 2, serde_json, tracing; test paritas pytest + httpx (image celery-worker yang sudah ada).

**Spec:** `C:\Users\acer\.claude\plans\kenapa-worker-diganti-ke-tender-tiger-of-1af2153c-7716-4558-adc1-83a136d7b861.md` (baris "Tahap 2" + Lampiran inventaris paritas) dan bagian "Rust Pipeline Worker" di `CLAUDE.md`.

## Global Constraints

- Branch tetap `feature/backend-rust-pipeline` (PR baru di akhir semua tahap). Jangan mulai dari `main`.
- `git diff frontend/` harus kosong. `NEXT_PUBLIC_API_URL` tetap `http://localhost:8000/api/v1`.
- Setiap setting: field + default di `backend/app/config.py` (satu-satunya tempat default), didokumentasikan di `.env.example`, default Rust sama persis dan dicek lewat `parity/oracle/oracle.json`.
- Saklar default = Python: `GATEWAY_RUST_ROUTES=""` (gateway murni proxy). Dipindah ke `health,config` oleh user setelah paritas hijau.
- Alembic tetap pemilik skema; tahap ini tidak menambah migrasi.
- File besar wajib streaming (upload rekaman sampai `MAX_UPLOAD_SIZE_MB`=200 MB, unduh audio): gateway tidak boleh menampung body utuh di RAM.
- Format error tetap `{"detail": "..."}`.
- Berhenti bersih saat SIGTERM (pelajaran Tahap 1: tanpa ini Docker membunuh paksa, exit 137).
- Perilaku yang ditiru Python (Starlette CORS, `str.strip`, bentuk JSON FastAPI) diuji dengan test paritas: dijalankan ke Python langsung dulu, lalu lewat gateway; hasil harus sama.

## Review Focus

1. **Upload 200 MB lewat hotspot lambat** — harus tetap di-stream (RAM gateway datar, tidak ada batas waktu total). Test: Task 5 `streams_large_body_without_buffering`, Task 8 `test_proxy_large_upload_matches_direct`.
2. **Rate limit setelah ada gateway** — kalau salah, semua pengguna berbagi satu "IP" (login 10/menit untuk seluruh kampus) atau klien bisa memalsukan `X-Forwarded-For` untuk lolos. Harapan: per klien asli, header palsu dari klien tak tepercaya diabaikan. Test: Task 4 (unit), Task 8 `test_spoofed_xff_is_ignored_by_gateway` + `test_direct_api_trusts_forwarded_for`.
3. **Metode/slash di rute native berbeda dari FastAPI** — axum `get()` otomatis menjawab `HEAD`, sedangkan FastAPI menjawab 405; `/health/` di FastAPI = 307. Harapan: identik. Test: Task 3 matriks rute, Task 8 `test_native_matches_direct` (parametrize metode & path).
4. **Redirect diikuti oleh proxy** — slash-redirect 307 dan `RedirectResponse` OAuth Calendar harus diteruskan ke browser apa adanya (status + `Location` dengan Host asli). Test: Task 5 `does_not_follow_redirects_and_keeps_host`, Task 8 kasus `/api/v1/config/`.
5. **502 acak setelah jeda** — uvicorn menutup koneksi keep-alive setelah 5 dtk; kalau pool gateway menyimpan koneksi lebih lama, request berikutnya gagal. Juga: backend-api restart (migrasi saat boot) → gateway harus 502 JSON lalu pulih sendiri. Test: Task 5 `survives_upstream_closing_idle_connection`, `returns_502_then_recovers`.

---

## Peta file

| File | Tanggung jawab |
|---|---|
| `backend-rs/kioku-common/` (baru, lib) | Dipakai bersama semua crate: `pycompat.rs` (dipindah dari pipeline), `env.rs` (baca env gaya pydantic-settings + tabel default), `oracle.rs` (cek default vs `oracle.json`) |
| `backend-rs/kioku-pipeline/` | Hanya ganti import ke `kioku-common`; perilaku tidak berubah |
| `backend-rs/kioku-gateway/src/config.rs` | `Config::from_env()`, `DEFAULTS`, parsing daftar gaya Python |
| `backend-rs/kioku-gateway/src/routes.rs` | `RouteGroup`, `native_route()` — tabel strangler, fungsi murni |
| `backend-rs/kioku-gateway/src/client_ip.rs` | `resolve_client()` — IP & proto klien, proxy tepercaya |
| `backend-rs/kioku-gateway/src/proxy.rs` | Teruskan request ke upstream: header hop-by-hop, `X-Forwarded-*`, stream, 502 |
| `backend-rs/kioku-gateway/src/cors.rs` | CORS gaya Starlette, hanya untuk respons native |
| `backend-rs/kioku-gateway/src/native.rs` | Handler `/health` dan `/api/v1/config` |
| `backend-rs/kioku-gateway/src/main.rs` | Wiring axum, ConnectInfo, shutdown SIGTERM |
| `backend-rs/kioku-gateway/tests/proxy.rs` | Test integrasi in-process (upstream tiruan di port acak) |
| `backend-rs/Dockerfile` | Build kedua binary; target runtime baru `gateway` |
| `docker-compose.yml` | Service `gateway`; `backend-api` pindah ke `127.0.0.1:8001`; service paritas gateway |
| `parity/ensure_db.py` (baru) | Buat DB `meetmate_parity` + migrasi + bucket (diambil dari conftest pipeline) |
| `parity/gateway/` (baru) | `conftest.py`, `test_gateway.py` — paritas HTTP |
| `backend/app/config.py`, `.env.example`, `parity/oracle/gen_oracle.py`, `oracle.json` | Setting baru |
| `Makefile`, `CLAUDE.md` | Target `rs-test`, `parity` diperluas; dokumentasi |

## Setting baru (semua di `config.py` + `.env.example`)

| Nama | Default | Arti |
|---|---|---|
| `GATEWAY_RUST_ROUTES` | `""` | Daftar kelompok rute yang dijawab Rust, dipisah koma. Tahap 2 mengenal `health`, `config`. Nama tak dikenal → gateway menolak start |
| `GATEWAY_UPSTREAM_URL` | `"http://backend-api:8000"` | FastAPI di jaringan internal |
| `GATEWAY_UPSTREAM_CONNECT_TIMEOUT_SECONDS` | `5` | Batas waktu membuka koneksi ke FastAPI (bukan batas total request) |
| `GATEWAY_UPSTREAM_POOL_IDLE_SECONDS` | `3` | Koneksi idle ke FastAPI dibuang setelah ini; **harus < keep-alive uvicorn (5 dtk)** |
| `GATEWAY_TRUSTED_PROXIES` | `""` | CIDR proxy di depan gateway (mis. Caddy di VPS), dipisah koma. Kosong = klien langsung |

Variabel compose (bukan field `config.py`, sama seperti `MINIO_IMAGE`; tetap didokumentasikan di `.env.example`): `GATEWAY_PUBLISH` (default `8000`), `API_PUBLISH` (default `127.0.0.1:8001`). Jalan pulang total tanpa gateway: `API_PUBLISH=8000`, `GATEWAY_PUBLISH=127.0.0.1:8002`, lalu `docker compose up -d backend-api gateway`. Catatan: dalam mode ini `X-Forwarded-For` bisa dipalsukan klien (FastAPI percaya `*`) — diterima untuk masa darurat.

## Perbedaan yang disengaja (dicatat, bukan kesalahan)

- Respons native tidak punya header `server: uvicorn`. Test paritas mengabaikan `date` dan `server`.
- FastAPI mati / sedang boot: dulu koneksi ditolak, sekarang **502** `{"detail": "Server sedang tidak bisa dihubungi. Coba lagi sebentar lagi."}`.
- Rate limit FastAPI sekarang memakai IP klien dari gateway. Sebelumnya di Docker semua klien terlihat sebagai IP bridge Docker (rate limit praktis global) — ini perbaikan.

---

### Task 1: Crate bersama `kioku-common` + `make rs-test`

**Files:**
- Create: `backend-rs/kioku-common/Cargo.toml`, `src/lib.rs`, `src/env.rs`, `src/oracle.rs`
- Move: `backend-rs/kioku-pipeline/src/pycompat.rs` → `backend-rs/kioku-common/src/pycompat.rs` (`git mv`, tes ikut pindah)
- Modify: `backend-rs/Cargo.toml` (members), `backend-rs/kioku-pipeline/Cargo.toml`, `src/main.rs`, `src/config.rs`, file yang `use crate::pycompat`
- Modify: `Makefile` (target `rs-test`)

**Interfaces:**
- Produces:
  - `kioku_common::pycompat::{round2, fromisoformat, py_strip, py_format, normalize_newlines, FormatError}` — signature tidak berubah.
  - `kioku_common::env::Env { defaults: &'static [(&'static str, &'static str)] }` dengan `fn raw(&self, name) -> Option<String>`, `fn required(&self, name) -> anyhow::Result<String>`, `fn parse<T: FromStr>(&self, name) -> anyhow::Result<T>`, `fn parse_bool(&self, name) -> anyhow::Result<bool>` — perilaku sama dengan `raw/required/parse` di `kioku-pipeline/src/config.rs` sekarang (nama tak peka huruf besar/kecil, env menang atas default).
  - `kioku_common::oracle::assert_defaults_match(defaults: &[(&str, &str)])` — panik dengan pesan `default {name} beda dengan config.py` / `{name} tidak ada di oracle (tambahkan ke RUST_SETTINGS di gen_oracle.py)`.

- [ ] **Step 1:** Pindahkan `pycompat.rs` dengan `git mv`; jalur oracle di test-nya menjadi `concat!(env!("CARGO_MANIFEST_DIR"), "/../../parity/oracle/oracle.json")` (kedalaman sama, tetap benar).
- [ ] **Step 2:** Pindahkan `raw/required/parse` ke `Env`; `kioku-pipeline::config` memakai `const ENV: Env = Env { defaults: DEFAULTS }`.
- [ ] **Step 3:** Ganti `defaults_match_python` di pipeline menjadi `assert_defaults_match(DEFAULTS)`. Cek panjang (`py.len() == DEFAULTS.len()`) **dibuang** karena oracle kini berisi gabungan setting semua crate; key yang hilang tetap tertangkap.
- [ ] **Step 4:** Tambah target Makefile:
  ```make
  rs-test:
  	docker build --target dev -t kioku-rs-dev -f backend-rs/Dockerfile .
  	MSYS_NO_PATHCONV=1 docker run --rm -v "$(CURDIR)":/repo -v kioku-cargo-registry:/usr/local/cargo/registry -v kioku-cargo-target:/repo/backend-rs/target -w /repo/backend-rs kioku-rs-dev cargo test --workspace
  ```
- [ ] **Step 5:** Run `make rs-test` (GNU make ezwinports). Expected: semua test pipeline yang ada lulus, jumlah sama dengan sebelum refactor (catat angkanya sebelum Step 1).
- [ ] **Step 6:** Commit `refactor(rust): extract kioku-common crate (pycompat, env, oracle)`.

### Task 2: Setting gateway + crate `kioku-gateway` (config)

**Files:**
- Modify: `backend/app/config.py` (5 field di tabel "Setting baru", blok komentar `# Gateway Rust`), `.env.example`, `parity/oracle/gen_oracle.py` (`RUST_SETTINGS` += 5 setting baru + `APP_ENV`, `CORS_ORIGINS`, `MAX_UPLOAD_SIZE_MB`, `ALLOWED_AUDIO_FORMATS`, `AVATAR_MAX_SIZE_MB`, `RECORDING_POLL_INTERVAL_SECONDS`, `RECORDING_POLL_MAX_MINUTES`, `RECORDING_CHUNK_SECONDS`, `MAX_AUDIO_DURATION_HOURS`), `parity/oracle/oracle.json` (regenerasi)
- Create: `backend-rs/kioku-gateway/Cargo.toml`, `src/main.rs` (sementara: muat config lalu keluar), `src/config.rs`

**Interfaces:**
- Consumes: `kioku_common::env::Env`, `kioku_common::pycompat::py_strip`, `kioku_common::oracle::assert_defaults_match`.
- Produces:
  ```rust
  pub struct Config {
      pub rust_routes: Vec<RouteGroup>,          // dari routes.rs (Task 3); Task 2 boleh mendefinisikan enum-nya dulu
      pub upstream_url: String,                  // tanpa '/' di akhir
      pub upstream_connect_timeout: Duration,
      pub upstream_pool_idle: Duration,
      pub trusted_proxies: Vec<ipnet::IpNet>,
      pub app_env: String,
      pub cors_origins: Vec<String>,
      pub public: PublicConfig,
  }
  #[derive(Serialize)] // urutan field = urutan JSON FastAPI, jangan diubah
  pub struct PublicConfig {
      pub max_upload_size_mb: i64, pub allowed_audio_formats: Vec<String>, pub avatar_max_size_mb: i64,
      pub recording_poll_interval_seconds: i64, pub recording_poll_max_minutes: i64,
      pub recording_chunk_seconds: i64, pub max_audio_duration_hours: i64,
  }
  pub fn py_split_list(s: &str) -> Vec<String>  // [x.strip() for x in s.split(",")]
  impl Config { pub fn from_env() -> anyhow::Result<Config> }
  ```
  `GATEWAY_RUST_ROUTES` dan `GATEWAY_TRUSTED_PROXIES` dipecah dengan `py_split_list` lalu elemen kosong **dibuang** (beda dengan `CORS_ORIGINS`/`ALLOWED_AUDIO_FORMATS` yang mempertahankan elemen kosong persis seperti Python).

- [ ] **Step 1: Test gagal** di `config.rs`:
  - `defaults_match_python`: `assert_defaults_match(DEFAULTS)`.
  - `py_split_list_keeps_empty_items_like_python`: `py_split_list("mp3,,wav ")` == `["mp3", "", "wav"]`; `py_split_list("")` == `[""]`.
  - `unknown_route_group_is_rejected`: env `GATEWAY_RUST_ROUTES=health,konfig` → `from_env()` error yang memuat `konfig`.
  - `empty_route_list_means_pure_proxy`: `GATEWAY_RUST_ROUTES=" , "` → `rust_routes` kosong.
  - `invalid_trusted_proxy_is_rejected`: `GATEWAY_TRUSTED_PROXIES=10.0.0.0/8,bukan-ip` → error memuat `bukan-ip`. IP tunggal (`172.18.0.5`) diterima sebagai /32.
  (Test yang mengubah env memakai satu `Mutex` statis supaya tidak balapan antar-thread.)
- [ ] **Step 2:** Tambah field di `config.py` + `.env.example`; regenerasi oracle: `MSYS_NO_PATHCONV=1 docker compose run --rm --no-deps -v ./parity:/app/parity celery-worker python /app/parity/oracle/gen_oracle.py`. Run `make test` → `test_env_example.py` hijau.
- [ ] **Step 3:** Implementasi `config.rs`; run `make rs-test`. Expected: 5 test baru lulus.
- [ ] **Step 4:** Commit `feat(gateway): gateway settings and kioku-gateway config`.

### Task 3: Tabel rute strangler (`routes.rs`)

**Files:** Create `backend-rs/kioku-gateway/src/routes.rs`

**Interfaces:**
- Produces:
  ```rust
  #[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum RouteGroup { Health, Config }
  impl FromStr for RouteGroup   // "health" | "config", lainnya Err
  #[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum NativeRoute { Health, PublicConfig }
  pub enum Decision { Native(NativeRoute), Preflight(NativeRoute), Proxy }
  pub fn decide(method: &Method, path: &str, has_acr_method: bool, enabled: &[RouteGroup]) -> Decision
  ```
  Path dicocokkan **persis** (tanpa query, tanpa normalisasi). Hanya `GET` yang native; `OPTIONS` + header `Access-Control-Request-Method` pada path native → `Preflight`; selain itu (HEAD, POST, `/health/`, `/api/v1/config/`) → `Proxy`, sehingga FastAPI yang menjawab 405/307 seperti sekarang. Jangan pakai routing axum `get()` untuk ini (otomatis menjawab HEAD).

- [ ] **Step 1: Test gagal** `decide_matrix`: tabel kasus (method, path, acr, groups, expected), minimal:
  `GET /health [health]→Native(Health)`; `GET /health []→Proxy`; `GET /health [config]→Proxy`; `HEAD /health [health]→Proxy`; `POST /api/v1/config [config]→Proxy`; `GET /api/v1/config/ [config]→Proxy`; `GET /api/v1/config [config]→Native(PublicConfig)`; `OPTIONS /api/v1/config acr [config]→Preflight(PublicConfig)`; `OPTIONS /api/v1/config tanpa acr [config]→Proxy`; `GET /api/v1/meetings [health,config]→Proxy`; `GET /HEALTH [health]→Proxy`.
- [ ] **Step 2:** Implementasi; `make rs-test` hijau.
- [ ] **Step 3:** Commit `feat(gateway): strangler route table`.

### Task 4: IP klien & proxy tepercaya (`client_ip.rs`) — Learn by Doing untuk user

**Files:** Create `backend-rs/kioku-gateway/src/client_ip.rs`

**Interfaces:**
- Produces:
  ```rust
  pub struct ClientInfo { pub ip: IpAddr, pub proto: String }  // proto: "http" | "https"
  pub fn resolve_client(peer: IpAddr, headers: &HeaderMap, trusted: &[IpNet]) -> ClientInfo
  ```
  Aturan: peer tidak tepercaya → `ip = peer`, `proto = "http"`, header masuk diabaikan. Peer tepercaya → telusuri `X-Forwarded-For` dari **kanan**, ambil alamat pertama yang tidak tepercaya (semua tepercaya → paling kiri; header kosong/rusak → peer); `proto` dari `X-Forwarded-Proto` kalau nilainya `http`/`https`, selain itu `"http"`. Alamat IPv6 ter-map IPv4 (`::ffff:a.b.c.d`) dinormalisasi ke IPv4 sebelum dicocokkan.

- [ ] **Step 1: Test gagal** (ditulis Claude): `untrusted_peer_ignores_spoofed_header` (peer 203.0.113.9, XFF `1.2.3.4` → ip 203.0.113.9); `trusted_peer_takes_rightmost_untrusted` (trusted 10.0.0.0/8, peer 10.0.0.2, XFF `1.2.3.4, 198.51.100.7, 10.0.0.3` → 198.51.100.7); `all_trusted_takes_leftmost`; `garbage_xff_falls_back_to_peer` (`"bukan-ip"`); `multiple_xff_headers_are_joined` (dua baris header); `proto_only_from_trusted_peer` (`https` dari tak tepercaya → `http`); `mapped_ipv6_peer_matches_ipv4_cidr`.
- [ ] **Step 2: Learn by Doing** — Claude menyiapkan signature + test, user menulis isi `resolve_client` (bagian `TODO(human)`, ±10 baris).
- [ ] **Step 3:** `make rs-test` hijau; commit `feat(gateway): client IP resolution with trusted proxies`.

### Task 5: Proxy (`proxy.rs`) + test integrasi

**Files:** Create `backend-rs/kioku-gateway/src/proxy.rs`, `backend-rs/kioku-gateway/src/lib.rs` (ekspor modul supaya `tests/` bisa memakai), `backend-rs/kioku-gateway/tests/proxy.rs`

**Interfaces:**
- Consumes: `ClientInfo` (Task 4), `Config` (Task 2).
- Produces:
  ```rust
  pub type Upstream = hyper_util::client::legacy::Client<HttpConnector, axum::body::Body>;
  pub fn build_upstream(cfg: &Config) -> Upstream   // connect timeout + pool idle dari cfg, http1
  pub async fn forward(up: &Upstream, base: &str, req: Request<Body>, client: &ClientInfo) -> Response<Body>
  pub fn app(state: AppState) -> axum::Router       // satu fallback handler: decide() → native/preflight/forward
  pub struct AppState { pub cfg: Arc<Config>, pub upstream: Upstream }
  ```
  `forward`: URI upstream = `base` + `path_and_query` mentah (gabung string, jangan parse ulang lewat `Url`); header `Host` asli dipertahankan; hapus hop-by-hop (`connection`, `keep-alive`, `proxy-connection`, `te`, `trailer`, `transfer-encoding`, `upgrade`, dan nama yang disebut di `Connection`) di request **dan** respons; hapus `x-forwarded-for`, `x-forwarded-proto`, `forwarded` yang masuk lalu set `x-forwarded-for: {client.ip}` (satu nilai) dan `x-forwarded-proto: {client.proto}`; body diteruskan sebagai stream; `content-length` dipertahankan. Gagal sebelum respons → 502 JSON (teks di "Perbedaan yang disengaja") + `tracing::warn!`. Redirect tidak pernah diikuti.
  `app` boleh berisi stub untuk Native/Preflight (diisi Task 6).

- [ ] **Step 1: Test gagal** di `tests/proxy.rs`, masing-masing menyalakan upstream axum tiruan di `127.0.0.1:0` dan gateway di port acak:
  - `passes_status_headers_body_and_query` (path `/api/v1/check-in/%E2%9C%93?q=a%20b&q=c` sampai upstream persis sama; header respons ganda `set-cookie` dua-duanya sampai).
  - `does_not_follow_redirects_and_keeps_host` (upstream 307 `Location: http://kioku.test/x`; klien kirim `Host: kioku.test`; upstream melihat Host `kioku.test`).
  - `overwrites_forwarded_headers` (klien kirim `X-Forwarded-For: 6.6.6.6`; upstream melihat tepat `127.0.0.1` dan `x-forwarded-proto: http`).
  - `strips_hop_by_hop` (`Connection: x-rahasia`, `X-Rahasia: 1` tidak sampai).
  - `streams_large_body_without_buffering` (request 64 MB dari stream generator tanpa `content-length`; upstream menjawab jumlah byte + SHA-256; dan respons 64 MB dari upstream sampai utuh). Cukup cek integritas; pengukuran RAM di Task 9.
  - `returns_502_then_recovers` (upstream belum hidup → 502 dengan body `{"detail": ...}`; nyalakan upstream di port yang sama → request berikutnya 200 tanpa restart gateway).
  - `survives_upstream_closing_idle_connection` (upstream TCP mentah: jawab satu respons keep-alive lalu tutup socket setelah 1 dtk; gateway `pool_idle` 0,5 dtk; request kedua setelah jeda 1,5 dtk → 200).
- [ ] **Step 2:** Implementasi; `make rs-test` hijau.
- [ ] **Step 3:** Commit `feat(gateway): streaming reverse proxy to FastAPI`.

### Task 6: Rute native + CORS gaya Starlette

**Files:** Create `backend-rs/kioku-gateway/src/native.rs`, `src/cors.rs`; Modify `src/proxy.rs` (`app` memanggilnya)

**Interfaces:**
- Produces:
  ```rust
  pub fn health_body(app_env: &str) -> Vec<u8>          // {"status":"ok","env":"<APP_ENV>"}
  pub fn public_config_body(p: &PublicConfig) -> Vec<u8> // serde_json::to_vec, ringkas
  pub fn cors_simple(origins: &[String], req: &HeaderMap, resp: &mut HeaderMap)
  pub fn cors_preflight(origins: &[String], req: &HeaderMap) -> Response<Body>
  ```
  Respons native: `200`, `content-type: application/json`, `content-length`. Acuan CORS = `starlette/middleware/cors.py` di image backend-api (Starlette versi yang dipakai FastAPI 0.115.12), dengan konfigurasi `main.py`: origin dari `CORS_ORIGINS`, `allow_credentials=True`, methods & headers `*`. Yang harus sama: header simple response (termasuk `access-control-allow-credentials: true` walau origin ditolak, `vary: Origin` hanya saat origin diterima), preflight `200 "OK"` / `400 "Disallowed CORS origin"` text/plain beserta header-nya (`access-control-allow-methods`, `max-age`, echo `access-control-request-headers`).

- [ ] **Step 1: Test gagal** (unit): `health_body_is_fastapi_compact_json` (`APP_ENV=parity` → bytes persis `{"status":"ok","env":"parity"}`); `config_body_field_order` (bytes persis `{"max_upload_size_mb":200,"allowed_audio_formats":["mp3","mp4","wav","m4a"],"avatar_max_size_mb":5,"recording_poll_interval_seconds":3,"recording_poll_max_minutes":60,"recording_chunk_seconds":10,"max_audio_duration_hours":2}`); `cors_allowed_origin_echoed`; `cors_disallowed_origin_still_gets_credentials_header`; `preflight_disallowed_is_400`. Nilai header persisnya dipastikan oleh test paritas Task 8 — kalau unit test dan paritas berbeda, paritas yang benar.
- [ ] **Step 2:** Implementasi; `make rs-test` hijau.
- [ ] **Step 3:** Commit `feat(gateway): native /health and /config with Starlette-compatible CORS`.

### Task 7: Binary, Docker, compose dev

**Files:** Modify `backend-rs/kioku-gateway/src/main.rs`, `backend-rs/Dockerfile`, `docker-compose.yml`, `.env.example` (variabel compose)

**Interfaces:**
- Consumes: `app(AppState)`, `build_upstream`, `Config::from_env`.
- Produces: image target `gateway` (binary `/usr/local/bin/kioku-gateway`, listen `0.0.0.0:8000` — tata letak image, bukan setting); service compose `gateway`.

- [ ] **Step 1:** `main.rs`: tracing seperti pipeline; log saat start `GATEWAY_RUST_ROUTES=[...] upstream=...`; `axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>()).with_graceful_shutdown(shutdown_signal())` (salin `shutdown_signal` dari pipeline).
- [ ] **Step 2:** Dockerfile: builder mem-`touch` kedua crate dan `cargo build --release -p kioku-pipeline -p kioku-gateway`; target `runtime` (pipeline) tidak berubah namanya; target baru `gateway` dari `debian:trixie-slim` tanpa paket tambahan.
- [ ] **Step 3:** Compose: service `gateway` (`target: gateway`, `env_file: .env`, `ports: "${GATEWAY_PUBLISH:-8000}:8000"`, `depends_on: backend-api`, `restart: unless-stopped`); `backend-api` → `ports: "${API_PUBLISH:-127.0.0.1:8001}:8000"` + `environment: FORWARDED_ALLOW_IPS=*` (uvicorn membacanya sendiri; komentar: aman karena port API hanya terbuka ke localhost/jaringan internal); `frontend.depends_on` += `gateway`.
- [ ] **Step 4: Verifikasi manual** dengan `GATEWAY_RUST_ROUTES` kosong: `make build && make up`; `curl -i http://localhost:8000/health` → 200 `server: uvicorn` (diteruskan); `curl -i http://localhost:8001/health` → 200 langsung; `docker stop meetmate_gateway` selesai < 2 dtk dengan exit 0.
- [ ] **Step 5:** Commit `feat(gateway): docker image and compose service in front of FastAPI`.

### Task 8: Test paritas HTTP

**Files:** Create `parity/ensure_db.py`, `parity/gateway/conftest.py`, `parity/gateway/test_gateway.py`; Modify `parity/tests/conftest.py` (pakai `ensure_db`), `docker-compose.yml`, `Makefile`

**Interfaces:**
- Produces:
  - `parity/ensure_db.py`: `def ensure_parity_db() -> None` (cek nama DB berakhiran `_parity`, buat kalau belum ada, `alembic upgrade head`, buat bucket) — isi diambil dari `_parity_database_ready` sekarang; bisa dijalankan sebagai skrip.
  - Compose (profile `parity`), satu anchor env `x-parity-api-env` dipakai ketiganya supaya setting Python & Rust tidak bisa beda: `DATABASE_URL=…/meetmate_parity`, `MINIO_BUCKET=kioku-parity`, `APP_ENV=parity`, `CORS_ORIGINS=http://allowed.test,http://kedua.test`, `PIPELINE_ENGINE=rust` (upload tidak masuk Celery).
    - `parity-api`: image backend-api, `FORWARDED_ALLOW_IPS=*`.
    - `parity-gw-proxy`: target `gateway`, `GATEWAY_UPSTREAM_URL=http://parity-api:8000`, `GATEWAY_RUST_ROUTES=`.
    - `parity-gw-native`: sama, `GATEWAY_RUST_ROUTES=health,config`.
  - Fixture `targets`: `{"direct": "http://parity-api:8000", "proxy": "http://parity-gw-proxy:8000", "native": "http://parity-gw-native:8000"}`; helper `same(resp_a, resp_b)` membandingkan status, body bytes, dan header (huruf kecil, multi-nilai, tanpa urutan) kecuali `date`, `server`, `connection`, `keep-alive`, `transfer-encoding`. Semua request mengirim `Host: kioku.test` supaya `Location` bisa dibandingkan. Token dibuat langsung dengan `create_access_token({"sub": str(user.id)})` dari user yang di-insert lewat SQLAlchemy (tidak memanggil login → tidak menghabiskan rate limit).

- [ ] **Step 1: Test** (`test_gateway.py`):
  - `test_native_matches_direct[...]` — parametrize, bandingkan `direct` vs `native`: `GET /health`, `GET /api/v1/config`, `HEAD /health`, `POST /health`, `GET /health/`, `GET /api/v1/config/`, `GET /api/v1/config?x=1`; masing-masing tanpa `Origin`, dengan `Origin: http://allowed.test`, dengan `Origin: http://jahat.test`; preflight `OPTIONS /api/v1/config` (origin diterima/ditolak, dengan `Access-Control-Request-Headers: authorization,content-type`).
  - `test_proxy_matches_direct[...]` — bandingkan `direct` vs `proxy`: 404 path tak dikenal, `/docs`, `/openapi.json`, `GET /api/v1/auth/me` (token sah / tanpa token 403 / token rusak 401 + `www-authenticate`), path dengan `%E2%9C%93` dan `..`, preflight pada `/api/v1/meetings`.
  - `test_proxy_large_upload_matches_direct` — WAV hening ±50 MB (dibangkitkan di test dengan modul `wave`) di-upload ke `POST /api/v1/meetings/{id}/recording` lewat `direct` dan `proxy` (meeting berbeda, organizer sama); kedua respons 202 dengan bentuk sama (abaikan `id`/waktu), lalu `GET …/recording/audio` lewat `proxy` mengembalikan byte identik dengan `content-length` sama.
  - `test_proxy_raw_chunk_put` — `POST …/recording/sessions` lalu `PUT …/chunks/0` body mentah `audio/webm` lewat `proxy` → `{"chunk_count": 1}`, sama dengan lewat `direct` pada sesi lain. Juga satu PUT dengan body generator (chunked, tanpa `content-length`).
  - `test_direct_api_trusts_forwarded_for` — ke `direct`, `POST /api/v1/auth/login` 10× dengan `X-Forwarded-For: 192.0.2.1` lalu ke-11 → 429; lalu dengan `X-Forwarded-For: 192.0.2.2` → bukan 429.
  - `test_spoofed_xff_is_ignored_by_gateway` — ke `proxy`, 10× login dengan XFF acak berbeda-beda lalu ke-11 → 429 (semua dihitung sebagai IP container test). Taruh paling akhir di file; beri komentar bahwa bucket rate limit IP container test terpakai selama 1 menit.
- [ ] **Step 2:** Makefile: `parity` menjalankan target baru `parity-gateway` setelah paritas pipeline:
  ```make
  parity-gateway:
  	docker compose --profile parity run --rm parity-tests python /app/parity/ensure_db.py
  	docker compose --profile parity up -d --build parity-api parity-gw-proxy parity-gw-native
  	docker compose --profile parity run --rm parity-tests python -m pytest -p no:cacheprovider /app/parity/gateway
  	docker compose --profile parity stop parity-api parity-gw-proxy parity-gw-native
  ```
- [ ] **Step 3:** Run `make parity`. Expected: 14 skenario pipeline × 2 engine hijau (tidak berubah) + semua test gateway hijau. Kalau `test_native_matches_direct` merah, perbaiki Rust (Python adalah acuan), bukan test-nya.
- [ ] **Step 4:** Commit `test(parity): HTTP parity for the Rust gateway`.

### Task 9: Dokumentasi, uji manual, ukur RAM

**Files:** Modify `CLAUDE.md` (Service Map: 8000 = gateway, 8001 = FastAPI lokal; bagian baru "Rust Gateway (rewrite Tahap 2)" setelah "Rust Pipeline Worker": saklar, cara rollback per kelompok & total, aturan menambah kelompok rute baru di tahap 3+, `make rs-test`, `make parity` kini termasuk gateway), memory `rust-rewrite-plan.md`.

- [ ] **Step 1:** Uji manual di browser dengan `GATEWAY_RUST_ROUTES=` (proxy murni): login email + Google SSO, buat meeting (email undangan di Mailhog), upload rekaman, rekam langsung → finalize, putar audio, hubungkan Google Calendar (redirect OAuth lewat gateway).
- [ ] **Step 2:** Ulangi cek cepat dengan `GATEWAY_RUST_ROUTES=health,config` (`docker compose up -d gateway`): halaman rekaman membaca `/config` tanpa error CORS di console.
- [ ] **Step 3:** `docker stats --no-stream` saat diam dan saat upload 200 MB lewat gateway; catat RAM gateway (target: puluhan MB paling banyak, tidak naik sebanding ukuran file).
- [ ] **Step 4:** Kembalikan `.env` user ke `GATEWAY_RUST_ROUTES=` kecuali user memutuskan lain; update memory (status Tahap 2, hasil RAM).
- [ ] **Step 5:** Commit `docs: document the Rust gateway (rewrite stage 2)`.
