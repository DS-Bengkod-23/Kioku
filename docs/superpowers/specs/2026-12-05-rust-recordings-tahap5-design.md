# Desain: Rewrite Rust Tahap 5 — rekaman, rekam langsung, hapus audio otomatis

Tanggal: 2026-12-05 · Branch: `feature/backend-rust-pipeline` (lanjutan Tahap 1–4 + verifikasi email; PR di akhir semua tahap).

## Tujuan

Memindahkan semua yang menyangkut file rekaman dari Python ke Rust, dengan kontrak HTTP byte-identik dengan FastAPI (FastAPI acuannya), lalu menambah satu fitur baru: audio dihapus otomatis 30 hari setelah diupload.

Alasannya sama dengan tahap lain: backend akhirnya 100% Rust agar muat di VPS 2 vCPU / 2 GB bersama app lain (lihat rencana induk). Fitur hapus audio menjaga disk/R2 tidak terus membesar.

**Bukan tujuan:** notulen/PDF (Tahap 6), OAuth Calendar (Tahap 7), menghapus kode Python (Tahap 7), lanjut sesi setelah crash, pause/resume, provider OpenAI di jalur Rust.

**Anti-tujuan:** rekaman yang macet tanpa pesan; audio dihapus sebelum diproses AI; frontend menampilkan error membingungkan untuk audio yang sudah dihapus.

## Lingkup

**Endpoint** (kelompok saklar baru `recordings`, 8 endpoint):

| Metode | Path (`/api/v1/meetings/{id}/…`) | Python |
|---|---|---|
| POST | `recording` (multipart `file`) → 202 | `upload_recording` |
| GET | `recording/status` | `get_recording_status` |
| GET | `recording/audio` (stream) | `get_recording_audio` |
| DELETE | `recording` → 204 | `delete_recording` |
| POST | `recording/sessions` → 201 | `start_session` |
| PUT | `recording/sessions/{sid}/chunks/{index}` (byte mentah) | `store_chunk` |
| POST | `recording/sessions/{sid}/finish` → 202 | `finish_session` |
| GET | `recording/sessions/{sid}` | `get_session` |

**Pekerjaan latar** (dari Celery ke `pipeline-worker`): finalize sesi rekam langsung (gabung potongan → ffmpeg → `store_recording_result`), sweep tiap `RECORDING_SWEEP_INTERVAL_MINUTES` (sesi terlantar, `finalizing` macet, sesi `failed` kedaluwarsa), dan job baru hapus audio harian.

`DELETE /admin/recordings/{id}` sudah di Rust (kelompok `admin`, Tahap 3) dan tidak berubah.

## Keputusan user (2026-12-05)

1. **Satu saklar.** Menambah `recordings` ke `GATEWAY_RUST_ROUTES` memindahkan endpoint **dan** pekerjaan latar sekaligus. Alasan: Rust tidak bisa mengantre task Celery, jadi kombinasi "endpoint Rust + pekerjaan latar Python" pasti macet; saklar kedua hanya menambah cara salah setel.
2. **Validasi audio upload meniru mutagen 1.48.1 persis** untuk mp3/mp4/m4a/wav: keputusan terima/tolak, pesan, dan nilai `duration` (float, masuk DB dan respons) identik. Format lain dikenali dari tanda tangan byte saja (pola avatar/Pillow Tahap 3).
3. **Hapus audio otomatis:** kolom `recordings.audio_deleted_at`, tampil di objek rekaman di respons; `GET …/recording/audio` untuk audio yang sudah dihapus menjawab **410** dengan pesan jelas. Kontrak ini dibuat sama di Python dan Rust; job penghapusnya hanya di Rust.

Keputusan lama yang berlaku (2026-12-02, rencana induk): job harian di aplikasi (bukan lifecycle rule storage); hanya rekaman `completed`/`failed`; patokan `uploaded_at`; `RECORDING_AUDIO_RETENTION_DAYS` default 30, `0` = tidak pernah; ffmpeg maks 1 bersamaan.

## Pendekatan yang dipertimbangkan

**Saklar** — A: satu saklar (dipilih), B: kelompok rute + `RECORDING_JOBS_ENGINE` terpisah (pola `REMINDER_ENGINE`). B ditolak: satu dari empat kombinasinya tidak bisa jalan dan tetap harus diblok.

**Validasi audio** — A: port logika mutagen untuk 4 format + oracle (dipilih). B: symphonia/ffprobe; durasi bisa beda di digit belakang dan file batas diterima/ditolak berbeda → melanggar paritas.

**Jawaban audio terhapus** — 410 (dipilih) vs 404; 404 tak bisa dibedakan dari "rekaman tidak ada".

## Desain

### 1. Saklar dan syarat start

- `routes::Group::Recordings` + 8 rute di `kioku-api/src/routes.rs` (urutan tabel mengikuti deklarasi FastAPI).
- Gateway **menolak start** kalau `recordings` aktif dan `PIPELINE_ENGINE≠rust` (rekaman baru tidak akan pernah diproses), atau `LLM_PROVIDER≠gemini`.
- `pipeline-worker` membaca `GATEWAY_RUST_ROUTES` (pembaca yang sama dengan gateway, dipindah ke `kioku-common`): kalau ada `recordings`, ia menjalankan finalize/sweep/hapus-audio. Tanpa itu, bagian ini menganggur.
- Python: `sweep_recording_sessions_task` menjadi no-op kalau `recordings` ada di `GATEWAY_RUST_ROUTES` (setting baru di `config.py`, hanya dibaca, sama seperti `REMINDER_ENGINE`). `finish_session` Python tetap mengantre Celery (tidak terjangkau saat saklar Rust aktif).
- Cara pindah: `docker compose up -d gateway pipeline-worker celery-worker celery-beat`. Pindah saat tidak ada sesi `finalizing` (dokumentasikan, sama seperti `PIPELINE_ENGINE`).

### 2. Kode bersama `store_recording_result`

Upload (gateway) dan finalize (pipeline-worker) memakai jalur yang sama, jadi logikanya tinggal di crate bersama (modul baru di `kioku-common`, atau crate kecil `kioku-recording` kalau dependensi sqlx/S3 terlalu berat untuk `kioku-common` — **diputuskan builder**). Isinya, urutan persis Python:
ukuran > `MAX_UPLOAD_SIZE_MB` → 413 · `LLM_PROVIDER=openai` dan > `OPENAI_TRANSCRIBE_MAX_UPLOAD_MB` → 413 (tetap disalin walau gateway menolak start non-Gemini; murah dan menjaga urutan) · mutagen-mimic → 400 "tidak dapat dibaca" / "tidak sesuai" / durasi → 400 · upload ke storage `recordings/{meeting_id}/{uuid4}.{ext}` · cek ulang pipeline aktif (hapus objek kalau gagal) · bersihkan hasil lama (action item `ai`, summary, transcript, baris recording; `notulen_status`/`notulen_edited_at` NULL) · insert `queued` + `attendance_locked=true` · commit; pelanggaran unik → 409 + hapus objek · hapus file lama (best-effort). **Tidak** mengantre apa pun: worker Rust mengambil baris `queued` dari tabel.

Mengembalikan baris recording; kegagalan dikembalikan sebagai `(status, detail)` supaya finalize bisa menuliskannya sebagai `error_message` sesi persis seperti `str(exc.detail)` Python.

### 3. Validasi audio (mutagen-mimic)

- Modul `audio_probe` (crate bersama) dengan satu fungsi: dari path file → `Unreadable | Mismatch | Ok{duration}` untuk ekstensi yang diklaim.
- Meniru `mutagen.File(fileobj)` tanpa nama file: pemilihan format lewat skor header seluruh format mutagen (format di luar mp3/mp4/wav cukup dikenali dari tanda tangannya agar hasilnya "Mismatch", bukan "Unreadable"), lalu parser MP3 (ID3v2 skip, sinkronisasi frame, header Xing/Info/VBRI, estimasi bitrate untuk CBR), MP4 (`moov/mvhd` atau `trak/mdhd` seperti `MP4Info`), WAVE (chunk `fmt `/`data`).
- **Oracle:** `parity/oracle/gen_oracle.py` menambah korpus ±15 file (dibuat ffmpeg di image worker: mp3 CBR/VBR/dengan ID3, m4a/mp4 AAC, wav PCM, file terpotong, file bukan audio, file FLAC/OGG berganti nama) beserta hasil mutagen asli (`type`, `length` sebagai repr float). Test Rust membandingkan semuanya. Korpus kecil sesuai [lean testing].
- File dibaca dari disk (multipart sudah di-spool), tidak dimuat utuh ke RAM.

### 4. Endpoint

Mesin "FastAPI mini" Tahap 3 dipakai apa adanya (urutan: multipart/JSON error → auth → path/query/body 422 → logika). Catatan per endpoint:

- **Upload:** multipart di-spool ke disk (sudah ada); upload ke MinIO di-stream dari file. Python memuat 200 MB ke RAM — perbedaan internal, tidak terlihat di kontrak. Respons `RecordingResponse` + field baru `audio_deleted_at`.
- **Status:** peserta mana pun; `ProcessingStatusResponse`.
- **Audio:** stream dari MinIO (tanpa Range, `Content-Length` = `recording.size`, content-type dari ekstensi). Objek hilang → 404 "Recording file not found in storage" (seperti Python). `audio_deleted_at` terisi → **410**.
- **Hapus:** organizer, tolak kalau pipeline aktif, hapus objek lalu baris (transkrip/notulen tetap).
- **Sesi:** salin `recording_session.py` persis, termasuk 409 ber-field saudara (`session_id`, `chunk_count`, `missing_indices`), klaim atomik `UPDATE … WHERE status IN (…)`, dan rumus `max_chunk_count` integer. `PUT chunk` membaca badan maksimal `RECORDING_CHUNK_MAX_SIZE_MB` + 1 byte lalu berhenti (hasil 413 sama, tanpa menampung badan raksasa).
- **Detail meeting** (`meeting_view.rs`, Tahap 4) ikut menampilkan `audio_deleted_at` di objek `recording`.

### 5. Pekerjaan latar di `pipeline-worker`

- **Antrean finalize = tabel `recording_sessions`** (pola Tahap 1). Migrasi Alembic aditif: `recording_sessions.finalize_locked_until timestamptz NULL`. Worker mengklaim sesi `finalizing` yang tidak terkunci (`FOR UPDATE SKIP LOCKED`), mengunci dengan lease + heartbeat. Ini menggantikan "antre ulang yang macet 30 menit" Python untuk jalur Rust: sesi yang worker-nya mati diambil lagi setelah lease habis. `RECORDING_FINALIZE_STALE_MINUTES` tetap dipakai sebagai lease.
- **Finalize:** potongan 0..N-1 di-stream ke file sementara, `ffmpeg -y -loglevel error -i src -vn -ac 1 -ar {rate} -c:a aac -b:a {kbps}k dst` (argumen persis Python), **maks 1 ffmpeg bersamaan** (semaphore), batas waktu `PIPELINE_SOFT_TIME_LIMIT_SECONDS`, lalu `store_recording_result`. Pesan gagal persis Python (`Konversi audio gagal: …`, `Potongan rekaman ke-{i} tidak ditemukan…`, pesan tak terduga). File sementara selalu dihapus; potongan dihapus setelah sukses.
- **Sweep** tiap `RECORDING_SWEEP_INTERVAL_MINUTES`: sesi terlantar (deret berurutan dari 0 → `finalizing`, tanpa potongan → `abandoned` + hapus potongan), sesi `failed` lewat `RECORDING_FAILED_RETENTION_HOURS` → `abandoned` + hapus potongan. Transisi atomik dengan syarat `last_activity_at < cutoff` seperti Python.
- **Hapus audio harian** (baru, setting `RECORDING_AUDIO_RETENTION_DAYS`, default 30, `0` = mati; jam jalan: tiap `RECORDING_SWEEP_INTERVAL_MINUTES` juga, memilih baris yang memenuhi syarat — tidak perlu jadwal jam tetap): baris `recordings` dengan status `completed`/`failed`, `audio_deleted_at IS NULL`, `uploaded_at < now() - N hari`. Klaim per baris (`UPDATE … SET audio_deleted_at = now() WHERE … AND processing_status IN ('completed','failed') RETURNING file_url`), lalu hapus objek (best-effort, kegagalan dicatat log). Baris, `size`, `duration`, transkrip, notulen tetap.

### 6. Hapus audio: kontrak di kedua engine

- Migrasi: `recordings.audio_deleted_at timestamptz NULL`.
- `RecordingResponse` (upload, detail meeting) menambah `audio_deleted_at` (null/ISO datetime) — Python schema + Rust.
- `GET …/recording/audio` saat `audio_deleted_at` terisi: `410 {"detail": "Audio rekaman dihapus otomatis setelah {N} hari. Transkrip dan notulen tetap tersedia."}` (N dari setting). Python + Rust.
- Hapus rekaman manual/upload ulang saat audio sudah terhapus: tetap jalan (hapus objek best-effort tidak gagal untuk objek yang tidak ada).
- `GET /api/v1/config` menambah `recording_audio_retention_days` supaya frontend bisa menulis "30 hari" tanpa konstanta (tes field config publik diperbarui).
- **Handoff Helena:** `docs/hapus-audio-otomatis-spec-frontend.md` (field baru, 410, teks, kapan pemutar disembunyikan) + issue GitHub label `frontend`.

### 7. Setting baru

`RECORDING_AUDIO_RETENTION_DAYS` (30). Pembacaan `GATEWAY_RUST_ROUTES` di Python dan pipeline-worker. Semua default di `config.py`, didokumentasikan di `.env.example`, default Rust dicek oracle.

## Test (lean)

- **Paritas `make parity-recordings`** (subset baru di `parity/recordings`, pola `parity/meetings`): per endpoint sukses + izin + 1–2 error utama; alur rekam langsung lengkap (mulai → potongan → selesai → finalize → `queued`), potongan hilang 409, sesi aktif kedua 409, sweep terlantar + celah, upload pengganti membersihkan hasil lama, audio terhapus 410. Python menjalankan task Celery di proses test (sudah ada pola); Rust menunggu pipeline-worker paritas. ±40 kasus.
- **Perbedaan disengaja yang dinormalisasi di paritas:** ffmpeg Python (worker, Debian bookworm) dan Rust (trixie) beda versi → byte m4a hasil finalize, `size`, dan `duration` hasil rekam langsung boleh beda; dibandingkan "ada dan wajar", bukan persis. Upload manual tetap dibandingkan persis.
- **Rust unit:** oracle mutagen, `max_chunk_count`, deret berurutan.
- **pytest:** tes yang ada tetap hijau + `audio_deleted_at`/410/config.
- Suite penuh `make parity` sekali di akhir.

## Diputuskan Claude (bisa dikoreksi)

- Lease finalize memakai `RECORDING_FINALIZE_STALE_MINUTES` (bukan setting baru).
- Job hapus audio jalan di siklus sweep, bukan jam tetap.
- Lokasi kode bersama (`kioku-common` vs crate baru) diputuskan saat implementasi.
- `PUT chunk` berhenti membaca setelah batas + 1 byte.

## Belum diverifikasi

- Ffmpeg dengan rekaman browser asli (WebM/Ogg/MP4) — sama seperti Python, uji manual sekali.
- UI (Claude tidak punya browser).
