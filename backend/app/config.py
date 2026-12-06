from pathlib import Path
from typing import Literal

from pydantic import Field
from pydantic_settings import BaseSettings, SettingsConfigDict

# .env lives at the repo root, two levels up from this file (app/config.py → app/ → backend/ → root)
_ROOT_ENV = Path(__file__).resolve().parent.parent.parent / ".env"


class Settings(BaseSettings):
    model_config = SettingsConfigDict(
        env_file=str(_ROOT_ENV),
        env_file_encoding="utf-8",
        case_sensitive=False,
        extra="ignore",
    )

    # Database
    DATABASE_URL: str

    # Redis
    REDIS_URL: str

    # MinIO
    MINIO_ENDPOINT: str
    MINIO_ACCESS_KEY: str
    MINIO_SECRET_KEY: str
    MINIO_BUCKET: str
    MINIO_SECURE: bool = False
    # Host:port yang bisa diakses langsung dari browser user (beda dari
    # MINIO_ENDPOINT yang dipakai backend-api/celery-worker di dalam network
    # Docker, mis. "minio:9000") -- dipakai buat bikin avatar_url yang
    # ditaruh langsung di <img src> tanpa lewat proxy backend. Kosong berarti
    # sama dengan MINIO_ENDPOINT (berlaku di prod: R2 endpoint sudah publik).
    MINIO_PUBLIC_ENDPOINT: str = ""

    # Email
    SMTP_HOST: str
    SMTP_PORT: int
    SMTP_USER: str = ""
    SMTP_PASSWORD: str = ""
    SMTP_USE_TLS: bool = False

    # Auth
    JWT_SECRET_KEY: str
    JWT_EXPIRE_MINUTES: int = 1440
    CHECKIN_TOKEN_EXPIRE_HOURS: int = 24
    # Umur link reset password yang dikirim lewat email (token JWT purpose=password_reset).
    PASSWORD_RESET_TOKEN_EXPIRE_MINUTES: int = 30
    # Umur tautan verifikasi email (register & ganti email; token JWT purpose=email_verify).
    EMAIL_VERIFICATION_TOKEN_EXPIRE_MINUTES: int = 1440
    # Batas percobaan per IP per menit untuk register, login, dan login Google
    # (masing-masing endpoint punya hitungan sendiri). Dipakai FastAPI dan gateway Rust.
    AUTH_RATE_LIMIT_PER_MINUTE: int = 10
    # Batas request per IP per menit untuk tiap endpoint portal check-in (link magic tanpa login).
    CHECKIN_RATE_LIMIT_PER_MINUTE: int = 30

    # Akun admin/superadmin yang dibuat otomatis saat backend-api start.
    # Kosong = dilewati. Lihat services/seed.py untuk aturan idempotensinya.
    SUPERADMIN_EMAIL: str = ""
    SUPERADMIN_PASSWORD: str = ""
    ADMIN_EMAIL: str = ""
    ADMIN_PASSWORD: str = ""

    # Google SSO
    GOOGLE_CLIENT_ID: str = ""
    GOOGLE_SSO_ENABLED: bool = True
    # Sertifikat publik Google untuk memverifikasi ID token SSO. Hanya diubah untuk test
    # (server tiruan di parity/mock_gemini), supaya Python dan Rust diuji dengan kunci yang sama.
    GOOGLE_ID_TOKEN_CERTS_URL: str = "https://www.googleapis.com/oauth2/v1/certs"
    # Batas waktu (detik) mengambil sertifikat Google di atas (default google-auth: 120).
    GOOGLE_CERTS_TIMEOUT_SECONDS: int = Field(default=120, ge=1)

    # Google Calendar sync
    GOOGLE_CLIENT_SECRET: str = ""
    GOOGLE_CALENDAR_REDIRECT_URI: str = ""
    GOOGLE_TOKEN_ENCRYPTION_KEY: str = ""
    GOOGLE_CALENDAR_SYNC_ENABLED: bool = True
    # Endpoint Google untuk sync Calendar. Hanya diubah untuk test (server tiruan di
    # parity/mock_gemini), supaya Python dan Rust diuji terhadap server yang sama.
    GOOGLE_CALENDAR_API_BASE_URL: str = "https://www.googleapis.com/calendar/v3"
    GOOGLE_OAUTH_TOKEN_URL: str = "https://oauth2.googleapis.com/token"

    # Provider LLM aktif untuk transcribe + summary/action item extraction.
    # Pilihan: 'openai' atau 'gemini'. Ganti nilai ini di .env lalu rebuild+restart
    # celery-worker untuk pindah provider tanpa ubah kode.
    LLM_PROVIDER: str = "gemini"

    # Gemini (dipakai untuk transcribe, summary, dan action item extraction kalau LLM_PROVIDER=gemini)
    GEMINI_API_KEY: str = ""
    GEMINI_MODEL: str = "gemini-3.1-flash-lite"
    # Alamat API Gemini. Hanya diubah untuk test (server tiruan parity/mock_gemini);
    # dibaca ml/ Python dan worker Rust supaya keduanya diuji terhadap respons yang sama.
    GEMINI_BASE_URL: str = "https://generativelanguage.googleapis.com/"
    # File audio yang diupload ke Gemini diproses dulu (state PROCESSING) sebelum bisa
    # ditranskripsi: tunggu maks sekian detik, dicek ulang tiap POLL_INTERVAL detik.
    GEMINI_FILE_PROCESSING_TIMEOUT_SECONDS: int = 120
    # Minimal 1: dengan 0 loop tunggu tidak pernah maju ke batas waktu di atas.
    GEMINI_FILE_POLL_INTERVAL_SECONDS: int = Field(default=2, ge=1)
    # Khusus worker Rust: berapa kali upload audio ke Gemini dicoba kalau jawabannya tidak membawa
    # header status upload (meniru SDK google-genai Python, yang memakai 3 tetap).
    GEMINI_UPLOAD_STATUS_RETRIES: int = Field(default=3, ge=1)

    # OpenAI (dipakai untuk transcribe, summary, dan action item extraction kalau LLM_PROVIDER=openai)
    OPENAI_API_KEY: str = ""
    OPENAI_TRANSCRIBE_MODEL: str = "whisper-1"
    OPENAI_MODEL: str = "gpt-4o-mini"

    # Hugging Face
    HF_TOKEN: str = ""

    # Timeout panggilan ke OpenAI/Gemini (detik). Transcribe lebih longgar karena
    # request-nya membawa file audio; extract cuma teks.
    LLM_TRANSCRIBE_TIMEOUT_SECONDS: int = 300
    LLM_EXTRACT_TIMEOUT_SECONDS: int = 120

    # Celery pipeline pemrosesan rekaman. Batas waktu sengaja longgar supaya audio
    # 2 jam yang sah tidak terbunuh: soft limit bisa ditangkap untuk cleanup, hard
    # limit membunuh task.
    PIPELINE_MAX_RETRIES: int = 3
    PIPELINE_RETRY_BACKOFF_SECONDS: int = 60
    PIPELINE_RETRY_BACKOFF_MAX_SECONDS: int = 600
    PIPELINE_SOFT_TIME_LIMIT_SECONDS: int = 10800
    PIPELINE_TIME_LIMIT_SECONDS: int = 12600

    # Saklar engine pipeline rekaman (rewrite Rust Tahap 1). "python" = Celery
    # process_recording_task seperti biasa; "rust" = worker Rust mengambil rekaman
    # berstatus aktif langsung dari tabel recordings. Bisa dibalik kapan saja tanpa build.
    PIPELINE_ENGINE: Literal["python", "rust"] = "python"
    # Khusus worker Rust: maks rekaman yang diproses ke Gemini bersamaan (global),
    # lama "kunci" sebuah rekaman sebelum dianggap ditinggal worker yang mati, dan
    # jeda antar-pengecekan antrean.
    PIPELINE_MAX_CONCURRENT: int = 3
    PIPELINE_LEASE_SECONDS: int = 300
    PIPELINE_POLL_INTERVAL_SECONDS: int = 5
    # Khusus worker Rust: ukuran pool koneksi Postgres untuk pemrosesan rekaman. Minimal
    # PIPELINE_MAX_CONCURRENT + 2 (satu per rekaman, plus pengambil antrean dan heartbeat).
    PIPELINE_DB_MAX_CONNECTIONS: int = 5
    # Seberapa sering worker Rust memperpanjang kunci rekaman yang sedang diproses. Harus
    # lebih kecil dari PIPELINE_LEASE_SECONDS (default sepertiganya: dua perpanjangan boleh
    # gagal sebelum kunci habis); worker menolak start kalau tidak.
    PIPELINE_HEARTBEAT_SECONDS: int = 100
    # Jumlah proses anak Celery worker (prefork). Tanpa batas ini Celery membuat
    # satu proses per CPU, masing-masing ±60–140 MB.
    CELERY_WORKER_CONCURRENCY: int = 2

    # Gateway Rust (rewrite Tahap 2) di port 8000, di depan FastAPI. Selain
    # GATEWAY_RUST_ROUTES tidak dibaca Python; didefinisikan di sini supaya default tetap
    # satu sumber (oracle Rust).
    # GATEWAY_RUST_ROUTES: kelompok rute yang dijawab Rust, dipisah koma (kosong =
    # semua diteruskan ke FastAPI). Kelompok: health, config, auth, profile, admin,
    # meetings, checkin, action_items, notulen, calendar, recordings. Dengan `recordings`, pekerjaan latar
    # rekam langsung juga pindah ke worker Rust dan sweep Celery diam.
    GATEWAY_RUST_ROUTES: str = ""
    GATEWAY_UPSTREAM_URL: str = "http://backend-api:8000"
    GATEWAY_UPSTREAM_CONNECT_TIMEOUT_SECONDS: int = 5
    # Harus lebih kecil dari keep-alive uvicorn (5 dtk), kalau tidak gateway bisa
    # memakai koneksi yang sudah ditutup FastAPI → 502 sesekali.
    GATEWAY_UPSTREAM_POOL_IDLE_SECONDS: int = 3
    # CIDR/IP proxy tepercaya di depan gateway (mis. Caddy di VPS), dipisah koma.
    GATEWAY_TRUSTED_PROXIES: str = ""
    # Ukuran pool koneksi Postgres milik gateway (dipakai rute yang dijawab Rust).
    GATEWAY_DB_MAX_CONNECTIONS: int = 5

    # File upload
    MAX_UPLOAD_SIZE_MB: int = 200
    MAX_AUDIO_DURATION_HOURS: int = 2
    ALLOWED_AUDIO_FORMATS: str = "mp3,mp4,wav,m4a"
    # Hard-cap endpoint transkripsi OpenAI (berlaku endpoint-wide, bukan per-model).
    # Hanya dipakai kalau LLM_PROVIDER=openai; ubah kalau OpenAI mengubah batasnya.
    OPENAI_TRANSCRIBE_MAX_UPLOAD_MB: int = 25
    AVATAR_MAX_SIZE_MB: int = 5

    # Google Calendar sync (timeout HTTP). Setting RETRY di bawah TIDAK dipakai siapa pun
    # (task tidak pernah retry; mengulang insert bisa menggandakan event).
    CALENDAR_API_TIMEOUT_SECONDS: int = 10
    CALENDAR_SYNC_MAX_RETRIES: int = 3
    CALENDAR_SYNC_RETRY_BACKOFF_SECONDS: int = 30
    CALENDAR_SYNC_RETRY_BACKOFF_MAX_SECONDS: int = 300

    # Pengingat action item harian (jatuh tempo besok). Jam kirim dalam UTC.
    ACTION_ITEM_REMINDER_HOUR_UTC: int = 8
    # Engine yang mengirim pengingat: "python" (Celery beat) atau "rust" (pipeline-worker).
    # Hanya satu yang aktif; yang lain diam.
    REMINDER_ENGINE: Literal["python", "rust"] = "python"
    # Ukuran pool koneksi Postgres untuk pengingat di worker Rust (sekali sehari, kecil saja).
    REMINDER_DB_MAX_CONNECTIONS: int = 2

    # Polling status rekaman di frontend (dikirim lewat GET /config)
    RECORDING_POLL_INTERVAL_SECONDS: int = 3
    RECORDING_POLL_MAX_MINUTES: int = 60

    # Rekam langsung di browser (potongan audio -> digabung & dikonversi di worker)
    RECORDING_CHUNK_SECONDS: int = 10  # dikirim ke frontend lewat GET /config
    RECORDING_CHUNK_MAX_SIZE_MB: int = 5
    # Toleransi jumlah potongan di atas MAX_AUDIO_DURATION_HOURS / RECORDING_CHUNK_SECONDS
    RECORDING_CHUNK_COUNT_TOLERANCE_PERCENT: int = 10
    RECORDING_SESSION_ABANDON_MINUTES: int = 10
    RECORDING_FINALIZE_STALE_MINUTES: int = 30
    RECORDING_FAILED_RETENTION_HOURS: int = 24
    RECORDING_SWEEP_INTERVAL_MINUTES: int = 5
    RECORDING_OUTPUT_SAMPLE_RATE: int = 16000
    RECORDING_OUTPUT_BITRATE_KBPS: int = 48
    # Audio rekaman yang sudah selesai/gagal diproses dihapus otomatis sekian hari setelah
    # diupload (transkrip & notulen tetap). 0 = tidak pernah. Dijalankan worker Rust
    # (kelompok `recordings` di GATEWAY_RUST_ROUTES); angkanya juga dikirim lewat GET /config.
    RECORDING_AUDIO_RETENTION_DAYS: int = 30
    # Ukuran pool koneksi Postgres untuk pekerjaan rekaman di worker Rust (finalize rekam
    # langsung, sweep, hapus audio); finalize satu per satu, jadi kecil saja.
    RECORDING_WORKER_DB_MAX_CONNECTIONS: int = 3

    # App
    APP_ENV: str = "development"
    APP_BASE_URL: str = "http://localhost:3000"
    BACKEND_BASE_URL: str = "http://localhost:8000"
    CORS_ORIGINS: str = "http://localhost:3000"

    # Branding (notulen PDF header)
    ORG_NAME: str = "UNIVERSITAS DIAN NUSWANTORO"
    ORG_LOGO_PATH: str = "assets/logo.png"

    @property
    def minio_public_endpoint(self) -> str:
        return self.MINIO_PUBLIC_ENDPOINT or self.MINIO_ENDPOINT

    @property
    def cors_origins_list(self) -> list[str]:
        return [origin.strip() for origin in self.CORS_ORIGINS.split(",")]

    @property
    def allowed_audio_formats_list(self) -> list[str]:
        return [fmt.strip() for fmt in self.ALLOWED_AUDIO_FORMATS.split(",")]

    @property
    def rust_route_groups(self) -> set[str]:
        return {g.strip() for g in self.GATEWAY_RUST_ROUTES.split(",") if g.strip()}

    @property
    def effective_audio_retention_days(self) -> int:
        """Yang dilaporkan GET /config: hanya worker Rust yang menghapus audio, jadi selama
        kelompok `recordings` belum di Rust tidak ada yang dihapus (0 = tidak pernah)."""
        return self.RECORDING_AUDIO_RETENTION_DAYS if "recordings" in self.rust_route_groups else 0

    @property
    def max_audio_duration_seconds(self) -> float:
        return self.MAX_AUDIO_DURATION_HOURS * 3600


settings = Settings()
