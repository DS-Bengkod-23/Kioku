# Spec Frontend: Hapus Audio Rekaman Otomatis

Untuk: Helena (frontend). Backend (Python dan Rust) sudah selesai di branch `feature/backend-rust-pipeline`. Kontrak API di bawah persis seperti yang dijawab server; kalau ada yang tidak cocok, kabari Audi.

## Masalah

File audio rekaman (sampai 200 MB per rapat) disimpan selamanya, padahal setelah transkrip dan notulen jadi, audionya jarang diputar lagi. Storage terus membengkak.

## Solusi

Server sekarang menghapus **file audio** secara otomatis **30 hari setelah diupload** (angkanya setting server, lihat di bawah). Yang dihapus hanya audionya:

- Transkrip, ringkasan, action item, dan notulen **tetap ada**.
- Baris rekaman tetap ada; hanya ditandai "audio sudah dihapus".
- Hanya rekaman yang sudah **selesai** atau **gagal** diproses yang dihapus. Rekaman yang masih diproses AI tidak disentuh.

Frontend perlu mengganti tombol "Putar Rekaman Asli" dengan keterangan saat audio sudah dihapus, dan menangani jawaban baru **410** dari endpoint audio.

## Kontrak API

Base URL tetap `/api/v1`. Error tetap `{"detail": "..."}`, jadi `extractApiError()` bisa dipakai apa adanya.

### 1. Field baru di objek rekaman

`RecordingResponse` (dipakai di `GET /meetings/:id` → `recording`, dan di jawaban upload `POST /meetings/:id/recording`) punya field baru di paling akhir:

```json
{
  "id": "…",
  "file_url": "recordings/…/….m4a",
  "duration": 3605.2,
  "size": 28311552,
  "uploaded_at": "2026-11-02T08:00:00Z",
  "processing_status": "completed",
  "audio_deleted_at": "2026-12-02T08:05:00Z"
}
```

- `audio_deleted_at: string | null`. `null` = audio masih ada. Terisi = audio sudah dihapus pada waktu itu (format ISO, UTC, sama seperti `uploaded_at`).
- Rekaman baru (hasil upload) selalu `null`.

### 2. Putar audio: jawaban 410

`GET /meetings/:id/recording/audio` sekarang bisa menjawab:

| Status | Body | Arti |
|---|---|---|
| **410** | `{"detail": "Audio rekaman dihapus otomatis setelah 30 hari. Transkrip dan notulen tetap tersedia."}` | Audio sudah dihapus. Angka di pesan mengikuti setting server. |

Jawaban lain tidak berubah (200 stream audio, 403, 404).

### 3. Setting baru di `GET /config`

Field baru `recording_audio_retention_days: number` (setelah `max_audio_duration_hours`). Nilai default `30`. **`0` berarti audio tidak pernah dihapus** — termasuk saat server belum menjalankan penghapusan otomatis (worker Rust untuk rekaman belum dinyalakan); jadi angka ini selalu mencerminkan apa yang benar-benar terjadi. Jangan hardcode angka 30 di frontend; baca dari `useAppConfig()`.

## Perubahan yang dibutuhkan

### a. Tipe (`frontend/types/index.ts`)

```ts
export interface RecordingResponse {
  // …field yang sudah ada…
  audio_deleted_at: string | null;
}

export interface AppConfig {
  // …field yang sudah ada…
  recording_audio_retention_days: number;
}
```

### b. Bagian "Rekaman Audio" di halaman detail meeting

Sekarang (`app/(main)/meetings/[id]/page.tsx`) bagian ini tampil kalau ada rekaman, lalu memuat `<AudioPlayer>`.

Ubah menjadi:

- `recording.audio_deleted_at === null` → seperti sekarang (tombol "Putar Rekaman Asli").
- `recording.audio_deleted_at` terisi → **jangan tampilkan tombol putar**. Ganti dengan teks abu-abu, misalnya:

  > Audio rekaman ini sudah dihapus otomatis pada 2 Des 2026 untuk menghemat penyimpanan. Transkrip dan notulen tetap tersedia.

  Tanggal diambil dari `audio_deleted_at` (format tanggal lokal seperti tanggal lain di halaman).

### c. `AudioPlayer`: tangani 410

Data halaman bisa basi (misalnya halaman dibuka sebelum penghapusan berjalan, lalu tombol diklik sesudahnya). Kalau `getRecordingAudioBlobUrl` gagal dengan **410**:

- tampilkan teks `detail` dari server di tempat tombol (bukan toast saja), dan
- invalidate `["meeting", meetingId]` supaya halaman memuat `audio_deleted_at` yang baru.

### d. (Opsional) Info sebelum dihapus

Kalau `recording_audio_retention_days > 0` dan audio masih ada, boleh tampilkan keterangan kecil di bawah tombol putar:

> Audio akan dihapus otomatis 30 hari setelah diupload (sekitar 1 Jan 2027).

Tanggal = `uploaded_at` + `recording_audio_retention_days` hari. Penghapusan berjalan berkala, jadi bisa terjadi sedikit (beberapa menit) setelah tanggal itu. Kalau setting `0`, jangan tampilkan apa pun.

## Cara mengetes di dev

1. Upload rekaman, tunggu sampai `completed`.
2. Di database dev, mundurkan waktu upload:
   ```sql
   UPDATE recordings SET uploaded_at = now() - interval '31 days' WHERE meeting_id = '<id meeting>';
   ```
3. Tunggu satu putaran penghapusan (`RECORDING_SWEEP_INTERVAL_MINUTES`, default 5 menit). Penghapusan hanya berjalan saat backend memakai worker Rust untuk rekaman (`recordings` ada di `GATEWAY_RUST_ROUTES`); minta Audi menyalakannya kalau perlu.
4. Muat ulang halaman meeting: tombol putar diganti keterangan; `GET …/recording/audio` menjawab 410.

## Di luar cakupan

- Tidak ada tombol "hapus audio sekarang" atau "simpan audio lebih lama" per rapat.
- Admin tidak mendapat tampilan khusus; hapus rekaman manual (`DELETE /meetings/:id/recording`) tidak berubah.
