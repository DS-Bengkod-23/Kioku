# Rust Tahap 6 (notulen + PDF) — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans (native, seperti Tahap 3–5). Langkah pakai checkbox (`- [ ]`). Langkah pertama eksekusi: salin file ini ke `docs/superpowers/plans/2026-12-05-rust-notulen-tahap6.md` dan commit.

**Goal:** 6 endpoint notulen + pengiriman email/PDF notulen pindah ke Rust di balik kelompok `notulen` di `GATEWAY_RUST_ROUTES`; jam di PDF/email jadi WIB di kedua engine.

**Architecture:** Handler baru `kioku-api/src/handlers/notulen.rs` di atas mesin "FastAPI mini" Tahap 3; mesin PDF = port fpdf2 2.8.2 (metrik + pemotongan baris + halaman) di `kioku-api/src/pdf/`, ditulis dengan `pdf-writer`; kirim notulen = `tokio::spawn` setelah commit (pola `calendar_hooks.rs`).

**Tech Stack:** Rust (axum, sqlx, lettre, `pdf-writer`, `ttf-parser`, `subsetter`, `png`, `flate2`, `unicode-general-category`), Python/FastAPI acuan, pytest paritas + `pypdf`.

**Spec:** `docs/superpowers/specs/2026-12-05-rust-notulen-tahap6-design.md`

## Context

Tahap 6 dari rewrite Rust bertahap (tujuan akhir: hapus Python). Notulen = sisa besar terakhir sebelum Tahap 7 (Calendar OAuth). Keputusan user: kirim di latar gateway tanpa migrasi (A); bug lama "jam UTC berlabel WIB" diperbaiki di PDF + email undangan + email notulen, di kedua engine (C); PDF standar "isi & susunan sama"; test hemat.

## Global Constraints

- Kontrak HTTP byte-identik dengan FastAPI (error ikut); PDF: jumlah halaman + teks per halaman sama.
- WIB = UTC+7 tetap. Datetime naive dianggap UTC. Format email: `%d <Bulan> %Y %H:%M WIB` (contoh `05 Desember 2026 21:00 WIB`), bulan: Januari Februari Maret April Mei Juni Juli Agustus September Oktober November Desember.
- Tidak ada migrasi. Tidak ada Celery/Redis di jalur Rust. Tidak ada setting baru kecuali terpaksa (lalu ikuti "Configuration" CLAUDE.md). Default Rust = `config.py` (`ORG_NAME`, `ORG_LOGO_PATH` dibaca lewat `kioku_common::env::Env`).
- Test hemat (user, 2026-12-05: "yang penting penting aja biar cepet"): paritas ±15 kasus total; subset saat iterasi; suite penuh sekali di Task 7.
- Commit per task, di `feature/backend-rust-pipeline`, tanpa push/PR. Akhiri pesan commit dengan `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
- Jalankan make dari Git Bash dengan `MSYS_NO_PATHCONV=1`; GNU make ezwinports. `docker compose build <svc>` eksplisit sebelum `up` (kadang `--build` tidak membangun ulang gateway).

## Review Focus

1. Kata/token lebih panjang dari lebar kolom tabel (URL di task action item) → dipecah per karakter seperti fpdf, tidak meluber. *Test:* kasus di oracle wrap (Task 2).
2. Rapat 00:30 WIB (= 17:30 UTC hari sebelumnya) → tanggal sampul/header/email ikut hari WIB. *Test:* unit Python + Rust (Task 1).
3. Peserta tanpa invitation token / organizer tanpa undangan → publish tetap 200, peserta itu tidak dikirimi. *Test:* kasus publish paritas (Task 4) memakai satu peserta tanpa token.
4. Judul rapat dengan karakter non-latin-1 (`Rapat 日本`) → `GET /meetings/{id}/notulen.pdf` 500 plain text tanpa CORS (perilaku Starlette). *Test:* unit `content_disposition()` (Task 5).
5. SMTP mati saat kirim → request publish tetap 200, tiap peserta `email_logs.status=failed`. *Test:* manual di Task 7 (stop mailhog sebentar) — tidak diotomasi.

---

### Task 1: Jam WIB di email undangan + PDF (Python & Rust)

**Files:**
- Create: `backend/app/services/datefmt.py`
- Modify: `backend/app/services/email.py` (undangan + notulen: `scheduled_str`), `backend/app/services/pdf.py` (`_fmt_date_slash`, `_fmt_time_wib`, `end_dt`), `backend/app/services/notulen.py::version_label` (tanggal "diperbarui")
- Modify: `backend-rs/kioku-common/src/mail.rs` (ganti `strftime_dbyhm` → `wib_long`; `strftime_dby` tetap untuk pengingat), `backend-rs/kioku-api/src/infra/mail.rs::send_invitation` + pemanggilnya di `handlers/meetings.rs`
- Test: `backend/tests/test_datefmt.py`, unit test di `kioku-common/src/mail.rs`; hapus/ganti kasus `mail.strftime` oracle yang tidak lagi relevan

**Interfaces — Produces:**
- Python `datefmt.WIB: timezone` (`timezone(timedelta(hours=7))`), `to_wib(dt: datetime) -> datetime` (naive → UTC dulu), `fmt_long_wib(dt) -> str`, `BULAN: list[str]` (indeks 1–12; `pdf.LOCALE_MONTHS` diganti ini).
- Rust `kioku_common::mail::{to_wib(DateTime<Utc>) -> DateTime<FixedOffset>, wib_long(DateTime<Utc>) -> String, BULAN: [&str; 13]}`. `send_invitation` menerima `DateTime<Utc>` (pemanggil yang memegang nilai request PATCH ber-offset mengonversinya ke UTC; naive = UTC).

- [ ] **Step 1: test gagal** — `test_fmt_long_wib`: `datetime(2026,12,4,17,30,tzinfo=utc)` → `"05 Desember 2026 00:30 WIB"`; naive `datetime(2026,1,2,3,4)` → `"02 Januari 2026 10:04 WIB"`; aware `+07:00` 21:00 → jam 21:00. Rust `wib_long_matches_python` dengan nilai literal sama. Cari test Python/paritas lama yang memeriksa string tanggal email/PDF (`grep -rn "%B\|November\|December" backend/tests parity`) dan perbarui ekspektasinya.
- [ ] **Step 2:** jalankan `make test` subset (`docker compose exec backend-api pytest tests/test_datefmt.py -q`) + `cargo test -p kioku-common mail` di image dev → FAIL.
- [ ] **Step 3:** implementasi di kedua engine; PDF Python memakai `to_wib(meeting.scheduled_at)` untuk tanggal & jam, end = `to_wib(scheduled_at + duration)`; `version_label` memakai `to_wib(notulen_edited_at)`.
- [ ] **Step 4:** test di atas PASS; `make parity-meetings PARITY_K=invit` (atau nama kasus undangan) hijau.
- [ ] **Step 5:** commit `fix(time): print meeting times in WIB in invitation/notulen emails and PDF`.

### Task 2: Mesin PDF Rust (port fpdf2) + aset font/logo

**Files:**
- Create: `backend-rs/kioku-api/src/pdf/{mod.rs,font.rs,line_break.rs,doc.rs,writer.rs,notulen.rs}`
- Modify: `backend-rs/kioku-api/Cargo.toml` (+`pdf-writer`, `ttf-parser`, `subsetter`, `png`, `flate2`), `backend-rs/Dockerfile` (stage `dev` + `gateway`: `fonts-dejavu-core fonts-dejavu-extra`; gateway: salin `backend/assets/` ke jalur yang sama relatif terhadap WORKDIR seperti backend-api, supaya `ORG_LOGO_PATH=assets/logo.png` sama artinya)
- Modify: `parity/oracle/gen_oracle.py` (+ bagian `fpdf_wrap`), `parity/oracle/oracle.json` (regenerate)
- Test: unit di `pdf/font.rs`, `pdf/line_break.rs`, `pdf/notulen.rs`

**Acuan port (fpdf2 2.8.2, baca di container backend-api `/usr/local/lib/python3.11/site-packages/fpdf/`):** A4 210×297 mm, `k = 72/25.4`, margin kiri/atas/kanan 10 mm, `c_margin` 1 mm, auto page break margin 15 (diset notulen); `cw[ch] = round(1000/unitsPerEm * advance + 0.001)` (ROUND_HALF_UP), glyph tak ada = `default_width` fpdf; lebar = `Σcw * size_pt * 0.001 / k`; pemotongan = `line_break.py` `MultiLineBreak` mode WORD untuk satu fragmen polos (spasi, `\n`, kata kepanjangan dipecah per karakter); `cell`/`multi_cell` (`new_x/new_y`, `align`, `dry_run` LINES), `line`, `rect`, `image` (tinggi 14, lebar proporsional), `header()`/`footer()` dilewati di halaman 1, alias `{nb}`.

**Interfaces — Produces:**
- `pdf::PdfAssets::load(org_logo_path: &str) -> anyhow::Result<PdfAssets>` — baca 4 TTF DejaVu Serif dari `/usr/share/fonts/truetype/dejavu/` (gagal = error yang menyebut kelompok `notulen`); logo: file tidak ada = `None` (seperti `is_file()`), ada tapi gagal decode = error; PNG didecode sekali → stream RGB + SMask terkompresi disimpan.
- `pdf::notulen::NotulenPdfInput { title, scheduled_at: DateTime<Utc>, duration_minutes: i64, location, location_building, location_room, location_city: Option<String>, org_name: String, organizer_name: String, participants: Vec<PdfParticipant{name, job_title, department, attendance: Option<String>}>, tldr: String, topics: Vec<String>, decisions: Vec<String>, action_items: Vec<PdfActionItem{task, assignee_name: Option<String>, due_date: Option<NaiveDate>}>, version_label: String }`
- `pdf::notulen::render(assets: &PdfAssets, input: &NotulenPdfInput) -> anyhow::Result<Vec<u8>>` (CPU; pemanggil membungkus dengan `spawn_blocking`).
- Struktur & teks persis `services/pdf.py::generate_notulen_pdf` setelah Task 1 (sampul, RINGKASAN, 1–7, tabel dengan header diulang saat pindah halaman). Filter action item milik peserta dilakukan pemanggil, bukan `render`.

- [ ] **Step 1:** tambah `fpdf_wrap` ke `gen_oracle.py`: untuk (gaya ""/"B", ukuran 8.5/9/10/18, lebar sel 10/46/82/190, teks) catat `get_string_width` dan baris `multi_cell(dry_run=True, output=LINES)`. Teks: kalimat Indonesia biasa, kata 120 karakter tanpa spasi, URL panjang, `•  topik`, `DRAFT — belum dipublikasikan`, teks dengan `\n`, string kosong. Regenerate `oracle.json`.
- [ ] **Step 2:** test Rust `wrap_matches_fpdf` + `width_matches_fpdf` (toleransi 1e-9) terhadap oracle → FAIL.
- [ ] **Step 3:** implementasi `font.rs` + `line_break.rs` → PASS.
- [ ] **Step 4:** implementasi `doc.rs` (state halaman, header/footer, auto page break), `writer.rs` (font TrueType disubset, `Identity-H` + `ToUnicode` supaya teks bisa diekstrak, `{nb}` diganti saat tulis), `notulen.rs`.
- [ ] **Step 5:** test `render_long_notulen_paginates`: input 40 peserta + 30 action item → diawali `%PDF-`, `/Count` ≥ 3, dan baris tabel peserta terakhir ada di halaman setelah header tabel diulang (cek lewat daftar baris per halaman yang dikembalikan `doc.rs` dalam mode test). Kesamaan teks dengan Python diuji di paritas Task 5.
- [ ] **Step 6:** `cargo test -p kioku-api pdf` PASS; commit `feat(pdf): fpdf2-compatible notulen PDF renderer in Rust`.

### Task 3: Kelompok `notulen` + edit ringkasan & ganti nama speaker

**Files:**
- Modify: `kioku-api/src/routes.rs` (`Group::Notulen`, `ApiRoute::{SummaryPatch, SpeakersPatch, NotulenPublish, NotulenResend, MeetingPdf, CheckinPdf}`, path persis), `kioku-gateway/src/routes.rs` (`RouteGroup::Notulen` + nama `notulen`), `kioku-api/src/handlers/mod.rs`, `kioku-api/src/config.rs` (SMTP wajib untuk `Notulen`; `org_name`, `org_logo_path`), `kioku-api/src/state.rs` (`pdf: Option<Arc<PdfAssets>>` dimuat saat `notulen` aktif → gateway gagal start kalau font hilang)
- Create: `kioku-api/src/handlers/notulen.rs`
- Modify: `parity/oracle/gen_oracle.py` (kasus validasi `SummaryUpdateRequest`, `SpeakerRenameRequest` di bagian validasi skema Kioku yang sudah ada), `docker-compose.yml` (`notulen` ditambahkan ke `GATEWAY_RUST_ROUTES` `parity-gw-native`), `Makefile` (`parity-notulen`, masuk `parity`), `backend/requirements.txt` (+`pypdf`, untuk runner paritas)
- Create: `parity/notulen/{conftest.py,nhelpers.py,test_notulen.py}` (pakai `parity/meetings/mhelpers.py`)

**Interfaces — Produces:** `nhelpers.seed_notulen(db, meeting_id, *, status="draft", segments=..., items=...)` (isi `summaries`, `transcripts`, `action_items`, `meetings.notulen_status`); `handlers::notulen::{organizer_meeting(st, id, user) -> Result<MeetingRow, ApiError>}` (404 `Meeting not found` / 403 `Hanya organizer yang bisa mengedit notulen`, tanpa filter `deleted_at`).

- [ ] **Step 1: kasus paritas** (`test_notulen.py`, bandingkan respons + baris DB seperti `parity/meetings`):
  `summary_ok` (tldr `"  Baru  "`→`"Baru"`, `decisions: [" a ", "  "]`→`["a"]`, `topics: null` tidak berubah; `notulen_edited_at` terisi), `summary_not_organizer_403`, `summary_blank_tldr_422`, `summary_no_notulen_404`, `speakers_ok` (`notulen_edited_at` tidak berubah), `speakers_unknown_label_400` (tidak ada yang tersimpan), `speakers_empty_422`.
- [ ] **Step 2:** `make parity-notulen PARITY_K="summary or speakers"` → Python lulus, Rust FAIL/404-proxy terdeteksi beda.
- [ ] **Step 3:** implementasi (urutan FastAPI mini: JSON 422 → auth → path+body 422 → logika); validator memakai pesan `Value error, Ringkasan eksekutif tidak boleh kosong` / `Value error, Nama speaker harus 1-100 karakter`; respons `SummaryResponse` `{id,tldr,decisions,topics}` dan `TranscriptResponse` `{id,segments}` (segments dibaca `::text` seperti `meeting_view.rs`).
- [ ] **Step 4:** subset paritas hijau + `cargo test -p kioku-api` (oracle validasi) PASS.
- [ ] **Step 5:** commit `feat(notulen): summary edit and speaker rename in Rust (group notulen)`.

### Task 4: Publish / kirim ulang + pengiriman email di latar

**Files:**
- Modify: `kioku-api/src/handlers/notulen.rs`, `kioku-common/src/mail.rs` (`notulen_subject`, `notulen_html`, `safe_title`), `kioku-common/src/pycompat.rs` (`py_isalnum(char) -> bool` = kategori umum L*/Nd/Nl/No via `unicode-general-category`), `kioku-api/src/infra/mail.rs` (`Mailer::send_notulen`), `kioku-common/src/mail.rs::Smtp` (varian `message` yang menerima Message-ID / In-Reply-To / References)
- Create: `kioku-api/src/handlers/notulen_send.rs`
- Test: `parity/notulen/test_notulen.py`, unit `notulen_html_matches_python` (literal dari f-string Python, v1 & v2)

**Interfaces:**
- Consumes: `pdf::notulen::render`, `PdfAssets` (Task 2), `organizer_meeting` (Task 3), `meeting_view::{load_participants, load_action_items, latest_published, notulen_meta}`.
- Produces: `notulen_send::build_input(db, meeting_id, viewer: Option<Uuid>) -> Result<Option<NotulenPdfInput>, ApiError>` (dipakai Task 5; `viewer` = filter action item peserta; `version_label` = `version_label` Python); `notulen_send::spawn_send(st, meeting_id: Uuid, version: i32)`.

Aturan (dari `services/notulen.py::_send_new_version`, `tasks/send_notulen.py`, `services/email.py::send_notulen_email`): versi = `COALESCE(MAX(version),0)+1` (kind published) dari DB; snapshot `content` = `build_published_snapshot` (item `ORDER BY id`, `assignee_name` = nama user atau email peserta); unique violation → 409 `Notulen sedang dikirim, muat ulang halaman` (bukan 409 generik); respons `NotulenMeta` dibaca ulang setelah commit. Kirim: PDF sekali (`spawn_blocking`), penerima = peserta dengan invitation token, `checkin_url = {APP_BASE_URL}/check-in/{token}`, satu per satu, gagal = log & lanjut; `email_logs` (`distribution`, `sent|failed`) semua di-insert dalam satu transaksi di akhir; meeting/summary hilang → log error, berhenti. Message-ID v1 `<notulen-{meeting}-{participant}@{domain}>`, v≥2 acak `@domain` + `In-Reply-To`/`References` = ID v1; `domain` = bagian setelah `@` di `SMTP_USER`, kosong → `kioku.local`. Lampiran `application/octet-stream`, base64, `filename="notulen-{safe_title}.pdf"`.

- [ ] **Step 1: kasus paritas:** `publish_ok` (2 peserta bertoken + 1 tanpa token; bandingkan baris `notulen_versions`, `meetings.notulen_status`, `email_logs`, email baru: subjek, penerima, `Message-ID` v1 persis, nama lampiran, teks PDF lampiran per halaman via pypdf), `publish_twice_409`, `resend_no_changes_409`, `resend_after_edit_ok` (v2: notice "Versi 2", `In-Reply-To` = ID v1). Python: jalankan task Celery yang diantrekan (helper `mhelpers` yang ada); Rust: tunggu sampai jumlah pesan Mailhog baru = jumlah penerima (timeout 20 dtk).
- [ ] **Step 2:** subset → Rust FAIL.
- [ ] **Step 3:** implementasi; gateway refuse start dengan `notulen` bila `SMTP_USER` bukan alamat (aturan yang sama dengan `meetings`).
- [ ] **Step 4:** subset + unit PASS.
- [ ] **Step 5:** commit `feat(notulen): publish/resend with background email + PDF in Rust`.

### Task 5: Dua endpoint unduh PDF + lintas engine

**Files:** Modify `kioku-api/src/handlers/notulen.rs`; Test `parity/notulen/test_notulen.py`, `parity/notulen/test_cross_engine.py`, unit `content_disposition`.

**Interfaces — Consumes:** `build_input` (Task 4), akses `participant_meeting` (`handlers/meetings.rs`), `resolve` + `rate_limit` (`handlers/checkin.rs`, jadikan `pub(crate)`).

Aturan: meeting PDF = akses `get_meeting` (403/404 yang ada), lalu 404 `Notulen belum tersedia` bila tak ada summary atau tak terlihat; respons `application/pdf` + `content-length` + `content-disposition: attachment; filename="notulen-<safe_title>.pdf"`; nilai header di luar latin-1 → `ApiError::Internal` (500 plain, tanpa CORS). Check-in PDF = rate limit endpoint `download_checkin_notulen_pdf` setelah validasi, `resolve` token, visibilitas `notulen_visible(participant.user_id)`, action item hanya milik peserta; respons **tanpa** `content-length` (streaming Starlette), `content-disposition: attachment; filename=notulen.pdf`.

- [ ] **Step 1: kasus paritas:** `pdf_organizer_draft` (label `DRAFT — belum dipublikasikan`), `pdf_participant_draft_404`, `pdf_long_published` (40 peserta, 30 item, URL panjang di task → bandingkan jumlah halaman + teks tiap halaman + header respons), `checkin_pdf_own_items` (peserta lihat itemnya saja), `checkin_pdf_draft_404`; lintas engine: `publish` di engine X lalu `resend` di engine Y (param kedua arah) → v2 membalas thread v1. Unit: `content_disposition("Rapat 日本")` → error; `"Rapat/Q4: é"` → `notulen-Rapat_Q4_ é.pdf`.
- [ ] **Step 2:** subset → Rust FAIL. **Step 3:** implementasi. **Step 4:** subset PASS.
- [ ] **Step 5:** commit `feat(notulen): notulen PDF downloads in Rust`.

### Task 6: Verifikasi penuh, uji manual, dokumentasi, RAM

- [ ] **Step 1:** suite penuh sekali: `make parity` (semua), `make test`, `make rs-test`; semua hijau (catat jumlah).
- [ ] **Step 2:** uji manual dev: catat `.env` asli; tambah `notulen` ke `GATEWAY_RUST_ROUTES`; `docker compose build gateway && docker compose up -d gateway`; dengan akun yang sudah ada (super/admin dari `.env`): edit ringkasan → ganti nama speaker → publish → email + PDF di inbox (WIB benar) → edit → kirim ulang (thread) → unduh PDF organizer & dari portal check-in; stop mailhog/SMTP sesaat → publish berikutnya tetap 200, `email_logs` failed (Review Focus 5). Kembalikan `.env` persis seperti semula dan `docker compose up -d gateway`.
- [ ] **Step 3:** ukur RAM: `docker stats --no-stream gateway pipeline-worker` diam, dan setelah publish ke ±20 peserta + 10 unduhan PDF.
- [ ] **Step 4:** CLAUDE.md: bagian baru "Rust API (rewrite Tahap 6: notulen)" (grup, start conditions, kirim di latar & hilang saat restart, WIB, perbedaan disengaja, `make parity-notulen`), perbarui daftar "Still Python" di Tahap 4 dan daftar grup di Tahap 2; memori `rust-rewrite-plan` (status Tahap 6, keputusan A & C, hasil test, RAM).
- [ ] **Step 5:** commit `docs: Tahap 6 (notulen + PDF in Rust)`.

## Verification (ringkas)

`make parity-notulen` (Python & Rust identik; PDF lewat teks per halaman) → `make parity`, `make test`, `make rs-test` → uji manual dev lewat gateway port 8000 dengan akun yang ada → `.env` dikembalikan.

## Eksekusi

Native (Claude mengerjakan semua task di sesi ini, seperti Tahap 3–5), lalu code review di percakapan terpisah (pola yang disepakati).
