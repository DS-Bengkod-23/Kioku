# Meeting, Check-in, Action Item ke Rust (Rewrite Tahap 4) — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans (atau subagent-driven-development). Langkah pakai checkbox.

## Context

Tahap 1–3 selesai di branch `feature/backend-rust-pipeline` (pipeline, gateway, auth/profile/admin; mesin "FastAPI mini" + `pyjson` + oracle sudah teruji). Tahap 4 memindahkan satu kelompok data yang saling terkait — meeting, peserta, undangan (+QR), RSVP, absensi, check-in, action item — plus job pengingat, ke Rust di belakang saklar per kelompok. **Keputusan sesi ini (2026-12-03): sinkron Google Calendar (buat/ubah/hapus event peserta) ikut pindah ke Rust di tahap ini** (bukan tabel outbox / pesan Redis); alur OAuth connect/callback/status/disconnect tetap Python sampai Tahap 7.

**Aturan test (dari user, wajib):** per endpoint 1 sukses + cek izin (tanpa token / bukan peserta / bukan organizer) + 1–2 error yang memang bisa dialami pengguna. Tidak mengulang test mesin Tahap 3; 1–2 kasus 422 per jenis body baru (terutama tanggal/waktu). Wajib diuji: aturan bisnis (jendela check-in, `attendance_locked`, siapa boleh ubah apa), isi email undangan + QR, job pengingat (sekali kirim, `reminder_sent_at`), data lintas engine. Saat iterasi jalankan subset; suite penuh sekali di akhir. **Target suite paritas Tahap 4 < 5 menit** (±90 kasus).

**Goal:** gateway menjawab sendiri 17 endpoint (kelompok `meetings`, `checkin`, `action_items`) byte-identik FastAPI; sinkron Calendar dan email undangan dikerjakan Rust saat kelompok `meetings` aktif; pengingat harian dikerjakan worker Rust saat `REMINDER_ENGINE=rust`.

**Spec:** rencana induk `C:\Users\acer\.claude\plans\kenapa-worker-diganti-ke-tender-tiger-of-1af2153c-7716-4558-adc1-83a136d7b861.md` (Tahap 4 + Lampiran), CLAUDE.md "Rust API", rencana Tahap 3 `docs/superpowers/plans/2026-12-03-rust-auth-tahap3.md`.

## Global Constraints

- Branch tetap `feature/backend-rust-pipeline`; PR di akhir semua tahap. `git diff frontend/` kosong. Tanpa Learn by Doing / `TODO(human)`.
- Setting baru: field + default di `config.py`, `.env.example`, default Rust sama (`RUST_SETTINGS` di `gen_oracle.py`). Tidak ada angka/URL hardcode baru.
- Alembic pemilik skema; **tidak ada migrasi baru**. Rust menulis eksplisit semua kolom yang default-nya hanya di Python: `meetings.id/created_at/status`, `attendances.status`, `email_logs.sent_at`, `invitations.id`, **`action_items.source='manual'`** (server default DB = `ai`!), `calendar_sync_events.created_at`.
- FastAPI acuan; beda → perbaiki Rust. `.env` user tidak diubah kecuali user memutuskan.
- Satu keluaran satu bahasa: email undangan + event Calendar dibuat engine yang memegang kelompok `meetings`; email pengingat oleh engine `REMINDER_ENGINE`.

## Cakupan endpoint (17)

| Kelompok | Endpoint |
|---|---|
| `meetings` (10) | `POST /meetings/`, `GET /meetings/`, `GET /meetings/search`, `GET/PATCH/DELETE /meetings/{id}`, `PATCH /meetings/{id}/complete`, `PATCH /meetings/{id}/rsvp`, `PATCH /meetings/{id}/attendance/lock`, `PATCH /meetings/{id}/participants/{pid}/attendance` |
| `checkin` (3) | `GET /check-in/{token}`, `POST /check-in/{token}/confirm`, `PATCH /check-in/{token}/action-items/{id}` |
| `action_items` (4) | `POST /meetings/{id}/action-items`, `PATCH/DELETE /action-items/{id}`, `GET /me/action-items` |

Tetap Python: kedua `notulen.pdf` (Tahap 6), rekaman (Tahap 5), notulen edit/publish (Tahap 6), OAuth Calendar (Tahap 7). `/api/v1/meetings` **tanpa slash** tetap diproxy → FastAPI menjawab 307 ke `/meetings/` (frontend memakai bentuk ini; redirect diikuti browser lalu dijawab Rust). Rust mengklaim hanya path ber-slash, sama seperti aturan Tahap 2.

## Perilaku yang wajib identik (ringkas; sumber `services/{meeting,checkin,action_item,notulen,email,invitation,calendar}.py`, `tasks/{calendar_sync,action_item_reminders}.py`, `schemas/{meeting,checkin,action_item,notulen,recording}.py`)

- **Validasi body baru** (Pydantic 2.13 lax): `datetime` (ISO dengan `Z`/offset/naif, spasi sebagai pemisah, tanggal saja, angka unix int/float/string), `date`, `int` dengan `ge=1` di body, `bool` lax (`dismiss_review`), `List[str]`, `Optional[UUID]` di body, `Literal` (RSVP), enum di body & query (`AttendanceStatus`, `ActionItemStatus`), `date` di query. Datetime naif disimpan sebagai UTC (sesi Postgres UTC).
- **Respons**: `MeetingDetail` persis (`_detail_for`: token check-in peserta lain di-null-kan kecuali viewer organizer; notulen draft disembunyikan untuk non-organizer → `summary/transcript=null`, `action_items=[]`, `needs_review_count=0`; rekaman soft-deleted disembunyikan; segmen transkrip JSONB dengan float gaya Python lewat `pyjson`); meeting soft-deleted → `MeetingDeletedNotice`; `MeetingListItem` (`attendance_count` = `hadir`); `ActionItemResponse`, `MyActionItemResponse` (`meeting.scheduled_at` `Any` → format datetime Pydantic); `CheckinPageResponse` (`attendance_locked = locked OR now > scheduled_at+duration`; `processing_status` dari rekaman **termasuk** yang soft-deleted); lock → `{"attendance_locked":true}`; check-in action item → dict `{id,task,due_date,status}`.
- **Urutan**: Python tidak menetapkan urutan peserta / action item / my-action-items (relasi tanpa `order_by`). Rust memakai urutan tetap (peserta: organizer dulu lalu urutan sisip; action item: urutan sisip); paritas membandingkan daftar ini setelah diurutkan. List/search: `scheduled_at DESC`, page/limit, `total` = jumlah meeting distinct.
- **Query**: `status` list dibandingkan ke enum → nilai asing = error Postgres → 500 polos (ditiru, bind `$1::meetingstatus`); `date_from` `>=`, `date_to` `< +1 hari`; search ILIKE **tanpa escape**, isi tldr/task hanya dicocokkan bila `published` atau viewer organizer.
- **Create/update meeting**: dedupe email jaga urutan, email organizer dilewati, `user_id` dicari dengan email persis; commit 1 (meeting+peserta) → token `token_urlsafe(32)` + `expires_at = now + CHECKIN_TOKEN_EXPIRE_HOURS` → email undangan dikirim **sinkron**, gagal ditelan → `email_logs` `sent`/`failed` → commit 2. Update: field `exclude_unset` (null eksplisit pada kolom NOT NULL → 409), `participant_emails` mengganti peserta (hapus yang hilang, tambah yang baru + undangan), email undangan memakai `scheduled_at` nilai request bila ikut diubah. Delete = hard delete (cascade DB).
- **Email undangan**: teks persis `email.py:45-57`, Subject `Undangan Rapat: {title}`, From `SMTP_USER or noreply@kioku.local`, `strftime("%d %B %Y %H:%M")` (bulan Inggris), tanpa escape HTML; MIME `multipart/mixed` = `text/html` (aturan `MIMEText`: isi ASCII → `us-ascii`/`7bit`, selain itu `utf-8`/`base64`) + `image/png` base64 `Content-Disposition: attachment; filename="qr-checkin.png"`. QR: isi `{APP_BASE_URL}/check-in/{token}`, ECC M, versi terkecil, box 10, border 4, PNG 1-bit.
- **RSVP/complete/lock/attendance manual/check-in**: pesan & urutan cek persis (mis. confirm: token → `used_at` sudah ada → 200 walau terkunci → `attendance_locked` → 403 "Absensi sudah ditutup…" → lewat akhir rapat → 403 "Waktu absensi sudah berakhir"; tidak ada batas awal). Complete/lock: peserta `pending`/tanpa attendance → `tidak_hadir`/`manual`. Attendance manual: `checked_in_at` = now bila `hadir`, null selain itu.
- **Action item**: urutan cek `update_action_item` persis (visibility 404 → status: organizer/assignee → assignee: organizer + anggota rapat 400 → due_date → task (strip; kosong → 422 `value_error` "Teks tugas tidak boleh kosong") → dismiss_review); `mark_edited` (set `meetings.notulen_edited_at`) kecuali toggle status; create menulis `source=manual`.
- **Rate limit check-in**: per (endpoint, IP), `CHECKIN_RATE_LIMIT_PER_MINUTE` (30), limiter terpisah dari auth; urutan sama Tahap 3 (422 sebelum hit).
- **Calendar** (saat `GOOGLE_CALENDAR_SYNC_ENABLED`): setelah commit, sync dijalankan di latar (tokio task, tanpa retry — sama dengan Python yang setting retry-nya tak terpakai). Create/update → per peserta ber-`user_id` dengan kredensial `connected`: token masih berlaku > 60 dtk → pakai; kalau tidak refresh (`invalid_grant` 400 → `connected=false`; tanpa refresh token → `connected=false`), access token baru dienkripsi Fernet; event ada → PATCH (404 → hapus baris, buat baru), tidak ada → POST + simpan `calendar_sync_events`. Body `{"summary","location": location or "","start":{"dateTime": isoformat()},"end":…}` (format `datetime.isoformat()` Python: `+00:00`). Delete meeting / peserta dikeluarkan → snapshot event **sebelum** delete, lalu DELETE (200/204/404/410 = ok). Satu peserta gagal tidak menghentikan yang lain; request tidak pernah gagal karena sync.
- **Pengingat**: item `open`, `due_date = besok (UTC)`, `reminder_sent_at IS NULL`, ada assignee, notulen `published`; penerima & nama dari user atau email peserta; URL `/check-in/{token}` bila ada undangan, selain itu `/action-items`; teks persis `email.py:209-226`; sukses → `reminder_sent_at=now` per item; gagal → tetap NULL (dicoba besok). Jadwal `ACTION_ITEM_REMINDER_HOUR_UTC`:00 UTC harian.

## Perbedaan yang disengaja

- PNG QR tidak harus byte-identik (encoder berbeda); yang wajib sama: isi QR terbaca = URL check-in, ukuran piksel sama.
- Urutan peserta/action item di Rust tetap (Python tak tentu).
- Rust mengklaim item pengingat dengan `FOR UPDATE SKIP LOCKED` (aman bila dua engine sempat jalan bersamaan saat saklar dipindah); Python tidak.
- Email dari Rust boleh membawa header `Date`/`Message-ID`; yang dibandingkan Subject (ter-decode), From, To, struktur MIME, charset/CTE, HTML, lampiran.
- Sync Calendar di gateway hilang bila gateway restart tepat saat sync berjalan (setara risiko sekarang).

## Setting baru (`config.py` + `.env.example`, dipakai Python & Rust)

| Nama | Default | Arti |
|---|---|---|
| `CHECKIN_RATE_LIMIT_PER_MINUTE` | `30` | Ganti literal `"30/minute"` di `routers/checkin.py` (termasuk PDF) |
| `REMINDER_ENGINE` | `python` | `rust` → task Celery pengingat no-op, worker Rust yang mengirim |
| `ACTION_ITEM_REMINDER_HOUR_UTC` | `8` | Ganti literal `crontab(hour=8)` di `worker.py` |
| `GOOGLE_CALENDAR_API_BASE_URL` | `https://www.googleapis.com/calendar/v3` | Ganti konstanta `EVENTS_BASE_URL` (supaya bisa diarahkan ke mock) |
| `GOOGLE_OAUTH_TOKEN_URL` | `https://oauth2.googleapis.com/token` | Ganti konstanta `TOKEN_URL` (refresh & callback OAuth) |

Setting lama yang kini dibaca Rust (default sama, masuk `RUST_SETTINGS`): `CHECKIN_TOKEN_EXPIRE_HOURS`, `GOOGLE_CALENDAR_SYNC_ENABLED`, `GOOGLE_CLIENT_SECRET`, `GOOGLE_TOKEN_ENCRYPTION_KEY`, `CALENDAR_API_TIMEOUT_SECONDS`. Gateway hanya menuntut SMTP bila kelompok `meetings` atau `admin` aktif; kunci Fernet hanya bila `meetings` aktif **dan** sync Calendar menyala.

## Peta file

| File | Tanggung jawab |
|---|---|
| `backend/app/{config.py,worker.py,routers/checkin.py,services/calendar.py,tasks/calendar_sync.py,tasks/action_item_reminders.py}`, `.env.example` | Setting baru dipakai Python, saklar pengingat |
| `backend/tests/test_reminders.py` (baru) | Sekali kirim, `reminder_sent_at`, SMTP gagal, no-op saat `rust` |
| `backend-rs/kioku-common/src/mail.rs` (baru, feature `mail`) | Transport SMTP (dipindah dari `kioku-api/infra/mail.rs`) + builder MIME gaya `email.mime` (aturan charset `MIMEText`, lampiran) |
| `backend-rs/kioku-api/src/fastapi/validate.rs` | + `field_datetime`, `field_date`, `field_int_ge`, `field_opt_bool`, `field_str_list`, `field_opt_uuid`, `field_literal`, `query_date`, `query_enum`; builder error dengan `loc` generik |
| `backend-rs/kioku-common/src/pycompat.rs` | + `py_isoformat_offset` (`datetime.isoformat()`), `py_date_iso`, `strftime_dBYHM`, `token_urlsafe` |
| `backend-rs/kioku-api/src/infra/{qr,fernet,calendar}.rs` (baru) | QR PNG; Fernet (crate `fernet`, fitur rustcrypto); klien Google token + events |
| `backend-rs/kioku-api/src/handlers/{meetings,checkin,action_items}.rs` (baru), `handlers/meeting_view.rs` (baru) | Endpoint; pemuat + serializer `MeetingDetail`/`ListItem`/`NotulenMeta` bersama |
| `backend-rs/kioku-api/src/{routes,config,state}.rs`, `kioku-gateway/src/routes.rs` | 3 kelompok baru, 17 rute, limiter check-in, kebutuhan setting per kelompok |
| `backend-rs/kioku-pipeline/src/{main,reminders}.rs` | Loop pengingat terjadwal (independen dari `PIPELINE_ENGINE`) |
| `parity/mock_gemini/app.py` | + Google token & Calendar events tiruan (skenario + log request) |
| `parity/oracle/gen_oracle.py`, `oracle.json` | Korpus kecil: datetime/date/int/bool/literal Pydantic, `isoformat`, email undangan & pengingat asli, Fernet, setting |
| `parity/auth/helpers.py` | `db_snapshot` menerima daftar tabel + normalisasi token undangan & kredensial terenkripsi |
| `parity/meetings/{conftest,test_meetings,test_checkin,test_action_items,test_calendar,test_cross_engine}.py` (baru) | Paritas HTTP berstatus |
| `docker-compose.yml`, `Makefile` | Anchor: mock Calendar URL, kunci Fernet uji, `GOOGLE_CLIENT_SECRET`; `parity-gw-native` += `meetings,checkin,action_items`; `pipeline-worker` SMTP override; target `parity-meetings` (+ `PARITY_K=` untuk subset) |
| `CLAUDE.md`, memory | Dokumentasi |

---

### Task 1: Persiapan Python + setting

- [ ] Simpan salinan rencana ke `docs/superpowers/plans/2026-12-03-rust-meetings-tahap4.md`; update memory `rust-rewrite-plan.md` (keputusan Calendar full Rust di Tahap 4).
- [ ] Test gagal `backend/tests/test_reminders.py`: skenario 6 item (due besok published open + assignee user; + assignee tanpa akun dengan undangan; due lusa; done; draft; sudah `reminder_sent_at`) → tepat 2 email (SMTP di-monkeypatch), `reminder_sent_at` terisi; jalan kedua → 0 email; SMTP gagal → tetap NULL; `REMINDER_ENGINE=rust` → no-op.
- [ ] Implementasi 5 setting + pemakaian (decorator limiter, crontab, konstanta URL Calendar → setting, guard engine). `make test` hijau (termasuk `test_env_example.py`).
- [ ] Commit `feat(backend): settings for check-in limit, reminder engine and Google endpoints`.

### Task 2: Validasi & format baru (oracle kecil)

- [ ] `gen_oracle.py`: korpus ≤15 per tipe, bentuk realistis saja — datetime (`…Z`, `….000Z`, `+07:00`, naif, spasi, tanggal saja, unix int & string, `""`, `"besok"`, null, bulan 13, jam 25), date (`2026-12-04`, datetime jam 0, datetime jam ≠ 0, `""`, `"04/12/2026"`), int ge=1 (`60`, `"60"`, `60.0`, `60.5`, `0`, `true`, null), bool (`true`, `"yes"`, `1`, `"x"`), Literal RSVP, enum, list[str] (string bukan list, item int); plus `datetime.isoformat()` dan `strftime("%d %B %Y %H:%M")`.
- [ ] Test gagal `validate_new_types_match_pydantic_oracle`, `isoformat_matches_python`; implementasi; `make rs-test` hijau.
- [ ] Commit `feat(api): Pydantic-compatible datetime/date/int/bool/list validation`.

### Task 3: Mail bersama, email undangan & pengingat, QR

- [ ] Pindah transport SMTP ke `kioku_common::mail` (reset email Tahap 3 tetap lewat paritas lama). Builder `MimeMessage` (multipart/mixed, part html dengan aturan charset `MIMEText`, lampiran image/png).
- [ ] `gen_oracle.py` menangkap email **asli** Python (SMTP tiruan in-process) untuk: undangan judul ASCII & judul non-ASCII, pengingat → bagian-bagian MIME. Test gagal `invitation_email_matches_python`, `reminder_email_matches_python`, `qr_decodes_to_url_and_matches_size` (dev-dep `rqrr` mendekode PNG Rust; ukuran = PNG Python di oracle).
- [ ] Implementasi; commit `feat(common): shared SMTP mailer, invitation/reminder emails and QR code`.

### Task 4: Kerangka kelompok + harness paritas

- [ ] `Group::{Meetings,Checkin,ActionItems}`, 17 `ApiRoute` (`/meetings/search` sebelum `/meetings/*`), nama saklar `meetings`,`checkin`,`action_items`; `ApiConfig` menuntut setting sesuai kelompok; limiter check-in kedua. Test: perluas `table_matches…` (35 rute; `/api/v1/meetings` tanpa slash & `…/notulen.pdf` & `…/recording` → bukan Api).
- [ ] `meeting_view.rs`: muat meeting + relasi dalam beberapa query (bukan satu JOIN besar), serializer `MeetingDetail`, `MeetingListItem`, `NotulenMeta`, `ActionItemResponse`.
- [ ] Harness `parity/meetings/` memakai `parity/auth/helpers.py` (`db_snapshot(tables=…)`; normalisasi token undangan `<tok:N>`, kredensial Fernet → didekripsi); seed meeting dengan waktu relatif terhadap `now` (jendela check-in). Compose + `make parity-meetings` (`PARITY_K` opsional → `pytest -k`).
- [ ] Commit `feat(gateway): route skeleton for meetings, check-in and action-item groups`.

### Task 5: Kelompok `meetings` (10 endpoint)

Test paritas (`test_meetings.py`, ±35 kasus), tiap kasus `assert_parity` + snapshot tabel `meetings, meeting_participants, invitations, attendances, email_logs`:
- [ ] create: sukses (peserta terdaftar + email luar + email dobel + email organizer) → respons, baris, **email undangan di Mailhog** (Subject/HTML/charset; lampiran PNG dengan nama & ukuran piksel sama — isi QR sudah dicek di Task 3); tanpa token 403; `scheduled_at: "besok"` 422; `duration_minutes: 0` 422; scheduled_at naif & `+07:00` → tersimpan UTC.
- [ ] list: halaman 2 limit 2, filter status + tanggal, meeting orang lain tak muncul, `status=bogus` 500. search: judul, tldr draft (peserta tak lihat, organizer lihat), `%`. 
- [ ] detail: organizer vs peserta (token & draft disembunyikan), bukan peserta 403, tidak ada 404, soft-deleted notice, UUID rusak 422.
- [ ] update: ubah judul + tambah/hapus peserta (undangan baru di Mailhog, baris lama hilang), peserta 403, 404, `title: null` 409.
- [ ] complete (sukses, sudah selesai 400, peserta 403); rsvp (hadir, tidak hadir + alasan, bukan peserta 403, 404, `response` salah 422); delete (204 + cascade, peserta 403, 404); lock (sukses, bukan organizer 403); attendance manual (hadir, koreksi ke tidak_hadir → `checked_in_at` null, peserta rapat lain 404, bukan organizer 403, status salah 422).
- [ ] Implementasi `handlers/meetings.rs` (tanpa Calendar dulu; `GOOGLE_CALENDAR_SYNC_ENABLED=false` di subset ini). `make parity-meetings PARITY_K=meetings` hijau.
- [ ] Commit `feat(api): native meetings group (CRUD, list/search, RSVP, complete, attendance) with invitations`.

### Task 6: Sinkron Google Calendar di Rust

- [ ] `mock_gemini/app.py`: `POST /token` (skenario: sukses / `invalid_grant`), `POST/PATCH/DELETE /calendar/v3/calendars/primary/events[/{id}]` (skenario PATCH → 404), log request (`GET /_calendar/log`, `POST /_calendar/reset`).
- [ ] Test gagal `test_calendar.py` (±6 kasus; Python: setelah request, test memanggil `sync_meeting_calendar_task.run(...)`/`delete_meeting_calendar_events_task.run(...)` in-process seperti worker Celery; Rust: tunggu log mock ≤5 dtk): create dengan 1 peserta terhubung (token kedaluwarsa → refresh → POST), update → PATCH, PATCH 404 → buat ulang, peserta dikeluarkan → DELETE, delete meeting → DELETE, `invalid_grant` → `connected=false`. Dibandingkan: urutan & isi request ke mock (body JSON di-parse), baris `calendar_sync_events`, kredensial (token didekripsi).
- [ ] Oracle: token terenkripsi Python → Rust mendekripsi; Rust mengenkripsi → Python mendekripsi (test unit + paritas).
- [ ] Implementasi `infra/{fernet,calendar}.rs`, panggil dari handler meetings setelah commit. Commit `feat(api): Google Calendar sync for native meetings`.

### Task 7: Kelompok `checkin` (3 endpoint)

- [ ] Test gagal `test_checkin.py` (±13 kasus): halaman (rapat berjalan; sudah lewat → `attendance_locked: true`; notulen published menampilkan action item milik sendiri saja; draft disembunyikan; token salah 404); confirm (sukses → attendance `hadir/link`, `used_at`; dobel klik setelah terkunci → 200; terkunci → 403; lewat akhir rapat → 403; token salah 404); action item (milik sendiri 200, milik orang lain 404, draft 404, status salah 422); rate limit (31 GET dari IP sama → 30× 200 + 429 body sama).
- [ ] Implementasi; `make parity-meetings PARITY_K=checkin` hijau. Commit `feat(api): native check-in group with time-window and lock rules`.

### Task 8: Kelompok `action_items` (4 endpoint) + lintas engine

- [ ] Test gagal `test_action_items.py` (±15 kasus): create (sukses dengan assignee + due → `source=manual`, `notulen_edited_at` terisi; assignee rapat lain 400; peserta 403; `due_date` salah 422); patch (assignee toggle status 200 tanpa `mark_edited`; assignee ubah task 403; organizer ubah task/due/assignee/dismiss_review; peserta saat draft 404; task `"  "` 422); delete (organizer 204, peserta 403, 404); my (hanya published, filter status, status salah 422, tanpa token 403).
- [ ] `test_cross_engine.py` (3 kasus): meeting dibuat lewat Rust → dibaca/diubah lewat Python (detail, update, PDF masih Python 200) dan sebaliknya; token undangan buatan Rust → confirm lewat Python; action item buatan Rust → muncul di `/me/action-items` Python.
- [ ] Implementasi; commit `feat(api): native action-items group; cross-engine parity`.

### Task 9: Job pengingat di worker Rust

- [ ] `kioku-pipeline`: loop pengingat jalan bila `REMINDER_ENGINE=rust` (terpisah dari loop pipeline; pipeline tetap idle bila `PIPELINE_ENGINE=python`), tidur sampai `ACTION_ITEM_REMINDER_HOUR_UTC`:00 berikutnya, `run_once(now)` mengklaim tiap item `FOR UPDATE SKIP LOCKED`, kirim, set `reminder_sent_at`, commit per item. Compose: `pipeline-worker` + `SMTP_HOST=${SMTP_HOST_DOCKER:-mailhog}`.
- [ ] Test Rust `#[ignore]` (pola test lease, DB `meetmate_parity` + Mailhog): skenario sama dengan `test_reminders.py` → 2 email (isi = oracle Task 3), jalan kedua 0 email, SMTP salah → NULL; `next_run_after` (unit, tanpa DB).
- [ ] Commit `feat(worker): action-item reminders in Rust behind REMINDER_ENGINE`.

### Task 10: Dokumentasi, suite penuh sekali, uji manual, RAM

- [ ] `CLAUDE.md`: bagian "Rust API" (3 kelompok baru, Calendar sync pindah, `REMINDER_ENGINE`, `make parity-meetings`), "Google Calendar Sync" (engine pemegang), setting baru.
- [ ] Sekali di akhir: `make test`, `make rs-test` (+ ignored lease & reminder), `make parity` (catat waktu; `parity-meetings` < 5 menit).
- [ ] Uji manual dengan `GATEWAY_RUST_ROUTES=…,meetings,checkin,action_items`: buat rapat → email undangan + QR di Mailhog dipindai HP → check-in → RSVP → lock/complete → action item → (bila Calendar terhubung) event muncul/berubah/hilang. Lalu saklar kembali → data tetap terbaca Python.
- [ ] `docker stats` gateway & worker (diam / setelah create rapat 20 peserta). Update memory (status Tahap 4, hasil). `.env` user tidak diubah kecuali user memutuskan.
- [ ] Commit `docs: document native meetings/check-in/action-item groups (rewrite stage 4)`.

## Review Focus

1. **Data lintas engine** — kolom ber-default Python (terutama `action_items.source`), token undangan, kredensial Fernet. Test: `test_cross_engine.py`, Task 6 oracle Fernet.
2. **Aturan check-in** — jendela waktu, `attendance_locked`, idempoten setelah terkunci. Test: `test_checkin.py`.
3. **Izin ubah action item** — organizer vs assignee vs peserta, visibilitas draft. Test: `test_action_items.py`.
4. **Email undangan + QR** — isi, charset, QR terbaca. Test: Task 3 oracle + Task 5 Mailhog.
5. **Pengingat sekali kirim** — Task 1 & Task 9.

## Jadwal (±3,5 hari)

Hari 1: Task 1–3. Hari 2: Task 4–5. Hari 3: Task 6–7. Hari 4 (½): Task 8–10. Kelompok yang paritasnya belum hijau tidak dinyalakan. Code review `/code-review high` di percakapan terpisah.

## Verifikasi akhir

1. `make test`, `make rs-test` (+ `--include-ignored` untuk lease & pengingat), `make parity` hijau; `parity-meetings` < 5 menit.
2. Uji manual Task 10 lulus dengan tiga kelompok aktif, lalu rollback tanpa data rusak.
3. RAM gateway & worker tetap puluhan MB.
