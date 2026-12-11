# Spec Frontend: Chatbot Tanya Jawab Rapat

Untuk: Helena (frontend). Pasangannya: `chatbot-spec-backend.md` (Audi). Kontrak API di bawah mengikuti spec backend; kalau berbeda, spec backend yang benar.

## Problem Statement

User yang membuka halaman detail meeting harus menggulir notulen dan transkrip panjang untuk menemukan satu jawaban. Tidak ada cara bertanya langsung kepada isi rapat.

## Solution

Panel chat di halaman detail meeting. User mengetik pertanyaan, menerima jawaban singkat beserta rujukan ke bagian transkrip, dan bisa melanjutkan percakapan. Panel hanya muncul dan aktif kalau fitur menyala dan rapat sudah punya dokumen yang boleh dilihat user itu.

## User Stories

1. Sebagai user, saya ingin panel chat di halaman detail meeting, agar bertanya tanpa pindah halaman.
2. Sebagai user, saya ingin panel itu tidak muncul sama sekali kalau chat dimatikan operator, agar tidak ada tombol yang selalu gagal.
3. Sebagai user, saya ingin panel dinonaktifkan dengan penjelasan ("Rekaman belum selesai diproses") selama rapat belum `completed`, agar saya tahu kapan bisa dipakai.
4. Sebagai peserta, saya ingin panel muncul hanya setelah notulen dipublikasi, agar tidak ada petunjuk bahwa draft ada.
5. Sebagai organizer, saya ingin panel aktif saat notulen masih draft, agar bisa memeriksa isinya.
6. Sebagai user, saya ingin mengirim pesan dengan tombol kirim atau Enter, dan Shift+Enter untuk baris baru, agar mengetik terasa wajar.
7. Sebagai user, saya ingin tombol kirim dinonaktifkan dan ada indikator "sedang menjawab" selama menunggu, agar tidak mengirim dua kali.
8. Sebagai user, saya ingin penghitung karakter dan batas panjang pesan yang dibaca dari konfigurasi server, agar tahu sebelum pesan ditolak.
9. Sebagai user, saya ingin melihat sisa pesan hari ini, agar saya tahu kapan batasnya habis.
10. Sebagai user, saya ingin pesan "batas harian habis" yang jelas saat menerima 429, agar saya tahu harus menunggu besok.
11. Sebagai user, saya ingin pesan yang jelas saat dokumen rapat terlalu panjang (422), agar saya tahu masalahnya ada pada rapat, bukan pada pertanyaan saya.
12. Sebagai user, saya ingin pesan yang jelas dan tombol coba lagi saat chatbot bermasalah (502), agar tidak bingung.
13. Sebagai user, saya ingin tiap jawaban menampilkan rujukan (pembicara dan menit), agar saya bisa memeriksanya.
14. Sebagai user, saya ingin rujukan tanpa pembicara hanya menampilkan menit, agar tampilan tidak rusak untuk transkrip tanpa label.
15. Sebagai user, saya ingin jawaban selalu tampil sebagai teks biasa, agar tidak ada gambar atau tautan yang termuat otomatis dari keluaran model.
16. Sebagai user, saya ingin beberapa contoh pertanyaan di panel kosong ("Apa saja keputusan rapat ini?"), agar saya tahu apa yang bisa ditanyakan.
17. Sebagai user, saya ingin tombol "Hapus percakapan", agar bisa mulai dari awal.
18. Sebagai user, saya ingin catatan singkat bahwa teks rapat dikirim ke layanan AI pihak ketiga, agar saya tahu ke mana data saya pergi.
19. Sebagai user, saya ingin avatar chatbot (gambar dari Blender) di samping jawaban, agar chatbot punya identitas.
20. Sebagai user di HP, saya ingin panel yang nyaman dipakai di layar sempit, agar bisa bertanya dari ponsel.
21. Sebagai pengguna pembaca layar, saya ingin jawaban baru diumumkan dan kontrol punya label, agar fitur ini bisa dipakai tanpa melihat layar.
22. Sebagai developer, saya ingin batas-batas chat diambil dari `useAppConfig()` dan tidak ditulis sebagai konstanta, agar sesuai aturan satu tempat konfigurasi.

## Implementation Decisions

**Kontrak yang dipakai** (rincian di spec backend)
- Kirim `POST /api/v1/meetings/{id}/chat` dengan `message` dan `history` (pesan sebelumnya berperan `user` atau `assistant`, hanya N terakhir, dengan N = `chat_history_messages` dari konfigurasi).
- Terima `answer` (teks biasa), `citations` (`speaker` boleh null, `start_seconds`, `excerpt`), dan `remaining_today`.
- Field konfigurasi baru di `GET /api/v1/config` yang dipakai: `chat_enabled`, `chat_history_messages`, `chat_max_message_chars`, `chat_max_messages_per_day`. Tipe `AppConfig` dan tipe permintaan/respons chat ditambahkan di berkas tipe bersama.
- Pemetaan error: 404 saat chat tidak tersedia (sembunyikan panel), 409 rekaman belum selesai, 422 pesan atau dokumen terlalu panjang (tampilkan `detail`), 429 batas harian, 502 chatbot bermasalah. Pesan memakai `extractApiError()` yang sudah ada.

**Perilaku panel**
- Panel ditempatkan di halaman detail meeting. Kapan ia tampil ditentukan oleh `chat_enabled`, status pemrosesan rekaman, status notulen, dan peran user di rapat itu. Frontend hanya menyembunyikan atau menonaktifkan tampilan; keputusan akses sebenarnya ada di backend.
- Riwayat percakapan hanya ada di state komponen. Ia hilang saat halaman dimuat ulang, dan itu disengaja. Tiap pengiriman membawa N pesan terakhir.
- Pengiriman memakai satu mutation React Query. Tidak ada cache yang perlu di-invalidate, dan chat tidak mengubah data meeting, jadi `["meeting", id]` tidak disentuh.
- Jawaban dirender sebagai **teks biasa**: tanpa markdown, tanpa HTML, tanpa gambar atau tautan otomatis dari keluaran model. Ini pertahanan terhadap kebocoran data lewat tautan gambar yang disisipkan lewat suara di rapat.
- Rujukan ditampilkan sebagai chip di bawah jawaban, misalnya "Budi · menit 12", dengan cuplikan terlihat saat disorot atau diketuk. Versi ini tidak melompat ke bagian transkrip.
- Avatar adalah gambar statis dari Blender yang dikirim Helena sebagai aset. Nama berkas dan ukuran ditentukan Helena.
- Catatan privasi tampil di panel dengan teks yang disetujui bersama Audi setelah kebijakan retensi Ollama Cloud diperiksa.
- Semua teks antarmuka berbahasa Indonesia.

## Testing Decisions

- Frontend belum punya test runner (skrip yang ada hanya `lint`), jadi spec ini tidak mewajibkan menambahkannya. Tes yang baik di sini adalah verifikasi perilaku terlihat, bukan struktur komponen.
- Syarat selesai: `next lint` dan build tanpa error, tipe baru konsisten dengan kontrak, dan daftar periksa manual lulus pada layar lebar dan sempit dengan backend asli atau tiruan.
- Daftar periksa manual: panel tersembunyi saat `chat_enabled` false, nonaktif sebelum `completed`, peserta tidak melihatnya saat draft, kirim dan terima jawaban, rujukan dengan dan tanpa pembicara, setiap kode error menampilkan pesan yang benar, penghitung karakter, tombol kirim terkunci saat menunggu, "Hapus percakapan", dan jawaban yang berisi sintaks markdown gambar tampil sebagai teks mentah.
- Prior art: pola hook React Query yang ada (`useRecordingStatus`, `useUploadRecording`) dan penanganan error lewat `extractApiError()`.

## Out of Scope

- Aksi lewat chat (membuat, mengubah, menghapus action item).
- Riwayat tersimpan di server atau di `localStorage`.
- Streaming jawaban per kata.
- Melompat dari rujukan ke bagian transkrip.
- Chat di portal check-in untuk peserta magic-link.
- Avatar beranimasi atau bersuara.
- Banner "transkrip tanpa label pembicara" (bagian spec Cartesia, terpisah).

## Further Notes

- Kerjakan dengan data tiruan lebih dulu: bentuk respons di atas cukup untuk membangun seluruh panel sebelum endpoint backend siap.
- Perhatikan transkrip berlabel pembicara kosong: ia akan muncul setelah fitur Cartesia dikerjakan, jadi rujukan tanpa pembicara harus sudah terbaca wajar sejak sekarang.
