# Rust rewrite Tahap 6 — notulen + PDF (desain)

Tanggal: 2026-12-05 · Branch: `feature/backend-rust-pipeline` · Lanjutan Tahap 1–5 (lihat CLAUDE.md).

## Tujuan

Memindahkan semua yang menyangkut notulen dari FastAPI/Celery ke Rust (`kioku-api`, dipasang di
gateway), di balik saklar `GATEWAY_RUST_ROUTES`, supaya Tahap 7 tinggal Calendar OAuth lalu hapus
Python. Sekalian memperbaiki bug lama: jam rapat dicetak dalam UTC tapi diberi label "WIB".

**Bukan tujuan:** mengubah tampilan PDF, menambah fitur notulen, menyentuh frontend.
**Anti-tujuan:** PDF Rust yang isinya/urutannya/pemenggalan halamannya berbeda dari Python;
pengiriman notulen yang memblokir request publish.

## Lingkup: 6 endpoint, satu kelompok saklar `notulen`

| Endpoint | Acuan Python |
|---|---|
| `PATCH /api/v1/meetings/{id}/summary` | `routers/notulen.py`, `services/notulen.py::update_summary` |
| `PATCH /api/v1/meetings/{id}/transcript/speakers` | `rename_speakers` |
| `POST /api/v1/meetings/{id}/notulen/publish` | `publish_notulen` → `_send_new_version` |
| `POST /api/v1/meetings/{id}/notulen/resend` | `resend_notulen` → `_send_new_version` |
| `GET /api/v1/meetings/{id}/notulen.pdf` | `routers/meetings.py::download_notulen_pdf` |
| `GET /api/v1/check-in/{token}/notulen.pdf` | `routers/checkin.py` + `services/checkin.py::get_checkin_notulen_pdf` (rate limit `_CHECKIN_LIMIT`) |

Pekerjaan latar `tasks/send_notulen.py::send_notulen_task` (PDF + email `services/email.py::send_notulen_email`
+ `email_logs` `distribution`) pindah bersama kelompok ini.

## Keputusan

1. **Satu kelompok `notulen`** untuk keenam endpoint (termasuk PDF check-in). Tidak bergantung pada
   kelompok lain menyala. *(Claude)*
2. **Pengiriman notulen = tugas latar di gateway** (`tokio::spawn` setelah commit), pola sync Calendar
   Tahap 4. Tanpa migrasi, tanpa Celery/Redis. Gateway restart di tengah pengiriman → sisa peserta
   tidak dikirimi dan tidak diulang — sama dengan Python sekarang (Celery tanpa `acks_late`/retry).
   *(User, opsi A; opsi B = antrean DB di `pipeline-worker` ditolak: migrasi + pelacakan per peserta,
   ±1,5× kerja, untuk kejadian langka.)*
3. **Bug WIB diperbaiki di kedua engine** *(User, opsi C)*: semua tanggal/jam yang dicetak di PDF
   (tanggal sampul & header, jam mulai/selesai, tanggal "diperbarui" di label versi) dan di email
   undangan + email notulen dikonversi ke WIB (UTC+7 tetap; Indonesia tidak memakai DST). Format email
   menjadi `%d <bulan Indonesia> %Y %H:%M WIB`, mis. `05 Desember 2026 21:00 WIB` (nama bulan dari
   `LOCALE_MONTHS` di `services/pdf.py`). Python memakai `timezone(timedelta(hours=7))` (bukan
   `ZoneInfo`, supaya tidak bergantung tzdata di image). Email pengingat action item (`due_date`,
   tanggal tanpa jam) tidak diubah. Tempat yang berubah: Python `services/email.py` (undangan + notulen)
   dan `services/pdf.py`; Rust `kioku-common/src/mail.rs::strftime_dbyhm` (kasus oracle-nya diganti
   nilai literal baru) dan modul PDF baru. Ini dikerjakan sebagai langkah pertama, terpisah, supaya
   paritas Tahap 4 tetap hijau sebelum endpoint notulen dimulai.
4. **PDF = salinan logika tata letak fpdf2 2.8.2**, bukan mesin tata letak lain. Standar (diputuskan
   sebelumnya): "isi & susunan sama", bukan byte-identik — diartikan: jumlah halaman sama dan teks tiap
   halaman sama, berurutan. Dicapai dengan meniru persis yang menentukan pemenggalan: lebar glyph
   DejaVu Serif (font dan file yang sama), `get_string_width`, algoritme pemotongan baris `multi_cell`,
   `c_margin`, margin A4 default, `set_auto_page_break(margin=15)`, header/footer + alias `{nb}`.
   Font disubset (ukuran lampiran email tetap kecil). Logo `ORG_LOGO_PATH` (PNG RGBA 2652² di dev)
   didecode **sekali saat start** dan aliran terkompresinya (RGB + SMask) dipakai ulang; tanpa logo →
   cabang `ORG_NAME` di tengah seperti Python. *(Claude)*
5. **Test hemat** *(aturan user)*: per endpoint sukses + izin + 1–2 error utama; PDF dibandingkan lewat
   ekstraksi teks per halaman (paritas) + header respons identik; suite penuh sekali di akhir.

## Pendekatan yang dipertimbangkan

- **Pengiriman:** A gateway latar (dipilih) · B antrean DB + `pipeline-worker` (lihat keputusan 2).
- **PDF:** (i) port fpdf2 di atas penulis PDF tingkat rendah (`pdf-writer` + `ttf-parser` + `subsetter`,
  + `png`/`flate2` yang sudah ada di lockfile) — dipilih, satu-satunya cara pemenggalan sama persis;
  (ii) mesin tata letak tinggi (typst/genpdf) — ditolak: pemenggalan baris/halaman berbeda, biner & RAM
  lebih besar; (iii) panggil Python/fpdf2 dari Rust — ditolak, bertentangan dengan tujuan hapus Python.
- **WIB:** A salin bug · B PDF saja · C PDF + email (dipilih).

## Kontrak & perilaku yang harus ditiru (FastAPI acuan, byte-identik)

- **Urutan pemeriksaan** ikut mesin "FastAPI mini" Tahap 3: JSON decode 422 → auth → path/body 422 →
  rate limit (hanya PDF check-in) → logika.
- **Validasi body:** `SummaryUpdateRequest` (tldr di-strip, kosong → `Value error, Ringkasan eksekutif
  tidak boleh kosong`; `decisions`/`topics` di-strip dan item kosong dibuang; `null` eksplisit = tidak
  diubah karena `exclude_unset` + `value is not None`), `SpeakerRenameRequest` (`dict[str,str]`,
  `min_length=1`, nama di-strip, 1–100 karakter → `Value error, Nama speaker harus 1-100 karakter`).
  Tambahkan kasusnya ke oracle validasi FastAPI in-process yang sudah ada.
- **Logika:** `get_organizer_meeting` (404 `Meeting not found` / 403 `Hanya organizer yang bisa mengedit
  notulen`, tidak memfilter `deleted_at`); 404 `Notulen belum tersedia`; rename memvalidasi semua label
  dulu (400 `Speaker '<label>' tidak ada di transkrip`) dan **tidak** menyentuh `notulen_edited_at`;
  edit ringkasan menyetel `notulen_edited_at = now`. Publish 409 `Notulen sudah dipublikasikan`; resend
  409 `Notulen belum dipublikasikan` / `Tidak ada perubahan sejak versi terakhir`; versi baru =
  `max(version)+1` dari DB, unique violation → 409 `Notulen sedang dikirim, muat ulang halaman`.
  Snapshot `content` versi published = `build_published_snapshot` (action item urut `id`).
- **Respons:** `SummaryResponse`, `TranscriptResponse` (urutan kunci `segments` mengikuti JSONB — pakai
  cara `meeting_view.rs` yang membaca `segments::text`), `NotulenMeta` (sudah ada di `meeting_view.rs`).
- **PDF meeting:** akses via aturan `get_meeting` (403/404 yang sudah ada di Rust), lalu 404 kalau tidak
  ada summary atau tidak terlihat (`is_notulen_visible`). `Response` FastAPI: `content-type:
  application/pdf`, `content-length`, `content-disposition: attachment; filename="notulen-<safe_title>.pdf"`.
  `safe_title` = `str.isalnum()` Python (Unicode) atau ` _-`, lainnya `_`; nilai header di-encode
  latin-1 oleh Starlette (karakter di luar latin-1 → 500 plain text) — tiru.
- **PDF check-in:** `StreamingResponse` → **tanpa** `content-length` (chunked), `content-disposition:
  attachment; filename=notulen.pdf`; action item hanya milik peserta itu; terlihat kalau published atau
  pemegang token adalah organizer.
- **Email notulen:** dikirim ke peserta yang punya invitation token; PDF dibuat sekali; subjek
  `Notulen Rapat: <judul>`; HTML sama (teks di-escape `py_html_escape`, notice versi untuk v≥2); lampiran
  `application/octet-stream` base64 `notulen-<safe_title>.pdf`; Message-ID v1 =
  `<notulen-{meeting}-{participant}@{domain SMTP_USER atau kioku.local}>`, v≥2 = Message-ID acak +
  `In-Reply-To`/`References` ke ID v1. Satu baris `email_logs` (`distribution`, `sent`/`failed`) per
  peserta, commit sekali di akhir. Kegagalan satu peserta tidak menghentikan yang lain.

## Perbedaan yang disengaja (didokumentasikan di CLAUDE.md)

PDF tidak byte-identik (metadata, subset font, kompresi); urutan peserta di PDF = urutan Rust Tahap 4
(organizer dulu, lalu urutan sisip); email notulen membawa `Date` lettre; pengiriman yang terputus
restart gateway hilang (sama seperti Python, dicatat).

## Infrastruktur

- Image gateway (dan image dev Rust untuk test) memasang `fonts-dejavu-core` + `fonts-dejavu-extra`
  (sumber font sama dengan `backend/Dockerfile.api`) dan menyertakan `backend/assets/` di jalur yang
  sama relatifnya dengan `ORG_LOGO_PATH` Python.
- Gateway **menolak start** dengan kelompok `notulen` kalau: font DejaVu Serif (4 gaya) tidak ada,
  `SMTP_USER` bukan alamat email (aturan Tahap 3/4), atau `ORG_LOGO_PATH` diisi tetapi file ada dan
  gagal didecode. File logo yang tidak ada = tanpa logo (seperti Python `is_file()`).
- Python: saat `notulen` ada di `GATEWAY_RUST_ROUTES`, FastAPI tidak menerima rute ini (gateway yang
  menjawab), jadi Celery tidak diantrekan; tidak perlu no-op tambahan di Celery.
- Tidak ada setting baru yang diperkirakan; kalau ternyata perlu, ikuti aturan Configuration CLAUDE.md.

## Test

- **Paritas** `make parity-notulen` (masuk `make parity`, subset `PARITY_K=...`), di `parity/notulen/`
  memakai helper `parity/meetings/mhelpers.py`: ±25 kasus — tiap endpoint sukses + izin + error utama;
  publish/resend membandingkan baris `notulen_versions`, `email_logs`, pesan Mailhog baru (subjek,
  penerima, header thread, nama lampiran, teks PDF lampiran); PDF dibandingkan per halaman lewat
  ekstraksi teks (pypdf di runner paritas) + header respons; satu kasus lintas engine (publish di satu
  engine, resend di yang lain → versi 2 membalas thread versi 1). Notulen panjang (banyak peserta +
  action item) untuk menguji pindah halaman & header tabel berulang.
- **Rust unit:** lebar string & pemotongan baris terhadap oracle dari fpdf2 asli (beberapa kalimat,
  termasuk kata lebih panjang dari sel dan `•`/`—`); format tanggal WIB.
- **pytest:** test Python yang memeriksa jam/format email/PDF diperbarui untuk WIB.
- Di akhir: `make parity`, `make test`, `make rs-test` sekali; uji manual dev dengan akun yang ada
  (edit → publish → email di Mailhog/Gmail → resend → unduh dua PDF), `.env` dikembalikan.

## Dokumentasi & penutup

CLAUDE.md bagian "Rust API (rewrite Tahap 6: notulen)" + memori `rust-rewrite-plan`; ukur RAM gateway
(diam, setelah publish ke ±20 peserta) dan worker. Tidak ada perubahan yang terlihat frontend (format
jam di email/PDF bukan kontrak API) → tidak perlu handoff/issue.

## Diserahkan ke pelaksana

Pemilihan crate PDF final dan pembagian modul (`kioku-api/src/pdf/` atau crate sendiri), detail port
fpdf2 (dibaca dari source 2.8.2 di image backend-api), bentuk oracle lebar teks.
