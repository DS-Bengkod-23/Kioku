# Rust Tahap 7 (Calendar OAuth) — Implementation Plan

> Eksekusi native (Claude mengerjakan semua task di sesi ini), lalu review subagent di akhir.

**Goal:** 4 endpoint Calendar OAuth pindah ke Rust di balik kelompok `calendar` di `GATEWAY_RUST_ROUTES`; callback diikat ke cookie sesi di kedua engine.

**Architecture:** handler baru `kioku-api/src/handlers/calendar_oauth.rs` di atas "FastAPI mini"; cookie parser + `RedirectResponse` gaya Starlette di `kioku_api::fastapi`; tukar kode via `reqwest`, Fernet via crate `fernet` (sama dengan sync Tahap 4).

**Spec:** `docs/superpowers/specs/2026-12-06-rust-calendar-oauth-tahap7-design.md`

## Global Constraints

- Kontrak HTTP byte-identik dengan FastAPI (header `location` persis, 401/404 persis). Kode Python tidak dihapus.
- Tanpa migrasi, tanpa setting baru; default Rust = `config.py`.
- Test hemat: paritas ±12 kasus, pytest 2 kasus (Ruling 2), unit cookie/quote; suite penuh sekali di Task 4.
- Commit per task di `feature/backend-rust-pipeline`, tanpa push/PR.

## Review Focus

1. State token milik akun A dipakai saat cookie akun B → tidak tersimpan, `?calendar=error` (Ruling 2).
2. Token state dipakai sebagai access token (Bearer) → 401 (sudah ditolak sejak Tahap 3; dicek ulang di kasus status).
3. Google mengembalikan tanpa `refresh_token` → refresh lama dipertahankan.
4. `GOOGLE_TOKEN_ENCRYPTION_KEY` salah → `?calendar=error`, tidak ada baris setengah jadi.
5. Cookie berisi kutip/escape (`"abc"`, `a\073b`) → di-unquote seperti Python.

---

### Task 1: Python — callback diikat ke cookie (acuan dulu)

**Files:** `backend/app/routers/calendar.py`, `backend/app/services/calendar.py` (`handle_oauth_callback(db, code, state, cookie_user_id)`), test `backend/tests/test_calendar_oauth.py`.
- [ ] test gagal: callback dengan state user A + cookie user B → redirect `?calendar=error`, tidak ada kredensial; tanpa cookie → error; cookie A → `connected` (token endpoint di-monkeypatch).
- [ ] implementasi: router membaca `request.cookies.get("access_token")`, decode dengan `_decode_user_token` dalam `try`, bandingkan dengan `decode_calendar_state_token(state)` sebelum menukar kode.
- [ ] pytest subset hijau; commit `fix(calendar): bind OAuth callback to the browser session`.

### Task 2: Kelompok `calendar` + status/disconnect + connect

**Files:** `kioku-api/src/routes.rs` (`Group::Calendar`, `ApiRoute::{CalendarConnect, CalendarCallback, CalendarStatus, CalendarDisconnect}`), `kioku-gateway/src/routes.rs`, `kioku-api/src/config.rs` (`calendar_oauth: Option<CalendarOAuthConfig>` saat kelompok aktif; `GOOGLE_CALENDAR_REDIRECT_URI` default ""), `kioku-api/src/fastapi/cookies.rs` (port `cookie_parser` + `_unquote`), `kioku-api/src/fastapi/redirect.rs` (`redirect_307(url)` dengan `quote` Starlette), `kioku-api/src/handlers/calendar_oauth.rs`, `parity/calendar/{conftest.py,test_calendar_oauth.py}`, `parity/mock_gemini/app.py` (grant `authorization_code`), `docker-compose.yml` (parity-gw-native += `calendar`; `GOOGLE_CALENDAR_REDIRECT_URI` untuk parity), `Makefile` (`parity-calendar`, masuk `parity`), oracle `RUST_SETTINGS` += `GOOGLE_CALENDAR_REDIRECT_URI`.
- [ ] kasus paritas status/disconnect/connect; unit cookie parser & quote.
- [ ] implementasi; subset hijau; commit `feat(calendar): calendar status/disconnect/connect in Rust (group calendar)`.

### Task 3: Callback

**Files:** `handlers/calendar_oauth.rs`, kasus paritas callback (sukses baru/update tanpa refresh, error param, state rusak/purpose salah, Google 400, cookie beda user, kunci Fernet salah via unit).
- [ ] kasus paritas → implementasi → hijau; commit `feat(calendar): OAuth callback in Rust`.

### Task 4: Verifikasi penuh, dokumen, RAM

- [ ] `make parity`, pytest penuh, `cargo test --workspace` (sekali).
- [ ] uji manual dev dengan akun yang ada (status/disconnect lewat gateway dengan `calendar` dinyalakan sementara; `.env` dikembalikan persis).
- [ ] RAM gateway; CLAUDE.md bagian Tahap 7 + daftar kelompok; memori `rust-rewrite-plan`; commit `docs: Tahap 7 (Calendar OAuth in Rust)`.
