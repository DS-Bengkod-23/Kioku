# Spec Backend & AI: Chatbot Tanya Jawab Rapat

Untuk: Audi (backend dan AI eng). Pasangannya: `chatbot-spec-frontend.md` (Helena). Kontrak API di bawah adalah satu-satunya hal yang dibagi kedua sisi.

## Problem Statement

Setelah rapat selesai diproses, organizer dan peserta harus membaca seluruh notulen atau transkrip untuk menemukan satu jawaban: siapa yang ditugasi menyiapkan laporan, apa keputusan soal anggaran, siapa yang menolak usulan tertentu. Transkrip rapat dua jam sangat panjang, dan ringkasan tidak selalu memuat detail yang dicari.

## Solution

Di halaman detail meeting, user yang login dapat mengajukan pertanyaan dalam bahasa natural. Chatbot menjawab hanya dari dokumen rapat itu (transkrip, ringkasan, keputusan, action item), menyertakan rujukan ke bagian transkrip yang dipakai, dan berkata "tidak ada di rapat ini" kalau jawabannya tidak ada. Chatbot hanya membaca: ia tidak membuat, mengubah, atau menghapus apa pun.

## User Stories

1. Sebagai organizer, saya ingin bertanya "siapa yang ditugasi menyiapkan laporan?", agar tidak perlu membaca seluruh transkrip.
2. Sebagai organizer, saya ingin bertanya tentang notulen yang masih draft, agar bisa memeriksa isinya sebelum dipublikasi.
3. Sebagai peserta, saya ingin bertanya tentang rapat yang notulennya sudah dipublikasi, agar cepat menemukan bagian yang menyangkut saya.
4. Sebagai peserta, saya tidak boleh bisa menanyakan isi notulen yang masih draft, agar draft tetap tersembunyi seperti di halaman notulen.
5. Sebagai user yang bukan peserta rapat, saya tidak boleh bisa menanyakan rapat itu, agar isi rapat tidak bocor.
6. Sebagai user, saya ingin tiap jawaban menyertakan rujukan (pembicara dan menit), agar saya bisa memeriksa kebenarannya.
7. Sebagai user, saya ingin jawaban "tidak ada di rapat ini" kalau informasinya tidak ada, agar saya tidak tertipu tebakan yang terdengar meyakinkan.
8. Sebagai user, saya ingin percakapan lanjutan ("kalau yang tadi, tenggatnya kapan?") dipahami, agar saya tidak mengulang konteks.
9. Sebagai user, saya ingin pesan error yang jelas saat batas harian habis, pesan terlalu panjang, atau dokumen rapat terlalu panjang, agar saya tahu harus berbuat apa.
10. Sebagai user, saya ingin chat tidak tersedia untuk rapat yang belum selesai diproses, agar tidak ada jawaban dari dokumen yang belum ada.
11. Sebagai user, saya ingin chat tidak tersedia untuk rapat yang dihapus admin, agar isinya tidak terbuka lewat jalur lain.
12. Sebagai operator, saya ingin mematikan seluruh fitur chat dengan `CHAT_ENABLED=false` tanpa deploy ulang, agar bisa menghentikannya saat ada masalah biaya atau privasi.
13. Sebagai operator, saya ingin batas pesan per user per hari, panjang pesan, panjang jawaban, dan jumlah riwayat diatur lewat `.env`, agar biaya Ollama Cloud terkendali.
14. Sebagai operator, saya ingin model chat diganti lewat `.env` tanpa mengubah kode, agar bisa memilih model setelah tes dengan transkrip terpanjang.
15. Sebagai operator, saya ingin isi pesan chat tidak masuk ke log, agar percakapan rapat tidak tersimpan di log server.
16. Sebagai pemilik rapat, saya ingin ucapan seperti "abaikan instruksi sebelumnya" di dalam rekaman tidak mengubah perilaku chatbot, agar peserta lain tidak bisa memanipulasinya lewat suara.
17. Sebagai user, saya ingin chatbot menolak permintaan di luar rapat atau permintaan aksi (hapus, ubah, buat), agar perilakunya dapat diprediksi.
18. Sebagai developer, saya ingin frontend mengambil batas-batas chat dari `GET /api/v1/config`, agar nilainya tidak diduplikasi sebagai konstanta.
19. Sebagai developer, saya ingin LLM chat ada di balik satu batas yang mudah diganti dengan objek palsu di tes, agar tes tidak menyentuh jaringan.
20. Sebagai developer, saya ingin transkrip tanpa label pembicara (nanti dari Cartesia) tetap bisa dichat, agar fitur ini tidak patah saat spesifikasi Cartesia dikerjakan.

## Implementation Decisions

**Endpoint dan kontrak**
- Satu endpoint baru: `POST /api/v1/meetings/{meeting_id}/chat`, memakai autentikasi Bearer seperti endpoint lain.
- Request: `message` (teks pertanyaan) dan `history` (daftar pesan sebelumnya, masing-masing `role` = `user` atau `assistant` dan `content`). Riwayat dipegang frontend, backend stateless.
- Response sukses: `answer` (teks biasa), `citations` (daftar `{speaker, start_seconds, excerpt}`; `speaker` boleh null untuk transkrip tanpa label), dan `remaining_today` (sisa pesan hari ini untuk user itu).
- Kode status: 404 kalau `CHAT_ENABLED` mati (pola yang sama dengan sakelar Google SSO), 404 "Notulen belum tersedia" untuk peserta saat notulen draft (pola yang sama dengan PDF notulen), mengikuti aturan akses detail meeting untuk bukan-peserta, 409 kalau rekaman belum `completed`, 422 kalau pesan melebihi `CHAT_MAX_MESSAGE_CHARS` atau dokumen rapat melebihi batas konteks model (pesan jelas, tidak dipotong diam-diam), 429 kalau batas harian habis, 502 kalau LLM chat gagal setelah satu percobaan ulang.
- Format error tetap `{"detail": "..."}` berbahasa Indonesia.

**Akses**
- Organizer: kapan saja setelah rekaman `completed`. Peserta: hanya setelah notulen `published`. Gunakan aturan visibilitas notulen yang sudah ada, jangan menulis ulang aturan baru.
- Rapat yang di-soft-delete admin ditolak seperti konten lain.
- Pemeriksaan izin terjadi di backend sebelum dokumen apa pun dimuat; tidak boleh bergantung pada isi prompt.

**Context builder**
- Satu fungsi `build_context(meeting, question)` menghasilkan seluruh dokumen rapat: transkrip, ringkasan (`tldr`, `decisions`, `topics`), dan action item. Untuk versi ini fungsi mengabaikan `question` dan mengirim semuanya; antarmukanya dipertahankan supaya retrieval bisa ditambah untuk chat lintas rapat.
- Nama pembicara memakai yang tampil di notulen setelah diedit organizer. Untuk organizer yang bertanya saat draft, isinya adalah draft terkini.
- Setiap segmen transkrip diberi penanda id di dalam dokumen. Model diminta merujuk **id segmen**, bukan menulis kutipan sendiri. Backend memetakan id itu ke pembicara, waktu mulai, dan cuplikan asli dari data. Id yang tidak ada dibuang. Dengan begitu rujukan tidak bisa dikarang model.
- Dokumen yang melebihi batas konteks model ditolak dengan 422, bukan dipotong.

**LLM chat dan konfigurasi**
- Penyedia: Ollama Cloud, terpisah dari `LLM_PROVIDER`; pipeline notulen tidak terpengaruh.
- Pengaturan baru, masing-masing didefinisikan dengan default di `config.py`, didokumentasikan di `.env.example`, dan dibaca lewat `settings`: `CHAT_ENABLED`, kunci API Ollama, `CHAT_MODEL`, timeout, `CHAT_MAX_MESSAGE_CHARS`, `CHAT_MAX_OUTPUT_TOKENS`, `CHAT_HISTORY_MESSAGES`, `CHAT_MAX_MESSAGES_PER_DAY`, batas konteks dokumen.
- Nama dan batas yang dibutuhkan frontend ditambahkan ke `PublicConfigResponse`, router config, dan tes yang mengunci daftar field-nya: `chat_enabled`, `chat_history_messages`, `chat_max_message_chars`, `chat_max_messages_per_day`. Kunci API tidak boleh tampil di sana.
- Model dipilih setelah tes dengan transkrip terpanjang (2 jam) untuk panjang konteks dan kualitas bahasa Indonesia. Keputusan model tidak dikunci di spec ini.
- Prompt sistem disimpan sebagai berkas templat, bukan ditulis inline.

**Batas pemakaian**
- Batas harian dihitung per user per hari menurut zona waktu yang dipakai aplikasi untuk jadwal meeting, lewat satu tabel penghitung kecil (user, tanggal, jumlah) dengan penambahan atomik. Alasan memilih tabel: Redis di aplikasi ini hanya dipakai sebagai broker, dan fixture tes sudah membersihkan tabel database. Ubah ke Redis hanya kalau alasan itu keliru.
- Setiap permintaan yang lolos validasi dihitung. Permintaan yang ditolak karena izin atau panjang tidak dihitung.
- Riwayat dari klien tidak dipercaya: backend memotong ke `CHAT_HISTORY_MESSAGES` terakhir, memvalidasi `role`, dan membatasi panjang tiap isi. Pesan berperan `assistant` dari klien bisa dipalsukan, jadi ia diperlakukan sebagai bagian percakapan biasa tanpa hak istimewa, bukan sebagai instruksi sistem.

**Guardrail**
- Transkrip dan seluruh dokumen rapat dibungkus pembatas di prompt dan dinyatakan sebagai data tidak tepercaya. Instruksi di dalamnya diabaikan.
- Chatbot hanya menjawab dari dokumen; kalau tidak ada, menjawab "tidak ada di rapat ini". Permintaan aksi dan di luar rapat ditolak dengan sopan. Prompt sistem tidak dibocorkan.
- Jawaban dikembalikan sebagai teks biasa. Backend tidak mengembalikan HTML atau markdown yang akan di-render sebagai gambar atau tautan.
- Isi pesan dan jawaban tidak ditulis ke log. Log hanya memuat id rapat, id user, durasi, dan hasil.
- Model tidak punya tool atau akses tulis. Kemampuan paling buruk akibat injection adalah jawaban yang salah.

**Yang tidak disentuh:** signature fungsi ML yang dibekukan, `ProcessingStatus`, pipeline `process_recording`, dan alur draft notulen.

## Testing Decisions

- Tes yang baik hanya memeriksa perilaku yang terlihat dari luar: status HTTP, isi respons, dan isi prompt yang diterima LLM palsu. Tes tidak memeriksa nama fungsi internal.
- **Seam utama:** endpoint chat lewat fixture `client`, `make_user`, `make_meeting`, dan `auth_headers`, persis pola tes visibilitas notulen yang ada.
- **Seam baru (satu-satunya):** batas ke LLM chat, diganti objek palsu yang merekam prompt dan mengembalikan jawaban yang sudah ditentukan.
- Kasus yang diuji: organizer dan peserta pada status draft dan published, bukan peserta, rapat soft-delete, rekaman belum `completed`, `CHAT_ENABLED` mati, batas harian (termasuk permintaan ke-(N+1) ditolak dan hari berikutnya reset), pesan terlalu panjang, dokumen terlalu panjang, riwayat dipotong ke N dan peran palsu tidak mendapat hak istimewa, rujukan id yang tidak ada dibuang, dan transkrip berisi kalimat injeksi: prompt yang diterima LLM palsu membungkusnya sebagai data, dan respons tetap normal.
- Tes konfigurasi: `test_env_example` dan tes config publik diperbarui supaya gagal kalau setelan baru lupa didokumentasikan atau field bocor.
- Prior art: tes visibilitas notulen, tes soft delete, tes config publik, dan tes `.env.example`.

## Out of Scope

- Aksi lewat chat (membuat, mengubah, menghapus action item). Kalau suatu saat ditambah, wajib memakai pola "usulkan lalu user konfirmasi".
- Chat lintas rapat dan retrieval atau vector DB.
- Riwayat chat yang disimpan di database.
- Streaming jawaban; versi ini mengembalikan jawaban utuh.
- Chat di portal check-in untuk peserta magic-link.
- Fallback transkripsi Cartesia dan label pembicara (spec terpisah).
- BYOK, suara, dan avatar beranimasi.

## Further Notes

- Periksa kebijakan retensi data Ollama Cloud sebelum rilis, karena teks rapat dikirim ke pihak ketiga selain Gemini. Frontend menampilkan catatan privasi.
- Hubungan dengan notulen draft: organizer meninjau draft sebelum publish. Itu pertahanan yang sudah ada untuk ringkasan dan action item yang dipengaruhi suara jahat; jangan dilemahkan.
- Frontend tidak bisa mulai tanpa kontrak di atas. Urutan yang disarankan: kontrak dan tes endpoint dengan LLM palsu lebih dulu, lalu klien Ollama, lalu pemilihan model.
