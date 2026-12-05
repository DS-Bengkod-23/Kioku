//! Pekerjaan latar rekaman (rewrite Tahap 5), pengganti `finalize_recording_session_task` dan
//! `sweep_recording_sessions_task` (Celery). Aktif bila kelompok `recordings` ada di
//! `GATEWAY_RUST_ROUTES` (satu saklar dengan endpoint-nya); task Python menjadi no-op saat itu.
//!
//! - **Finalize**: antreannya = sesi `finalizing` di tabel `recording_sessions`. Satu sesi diambil
//!   dengan kunci `finalize_locked_until` (`FOR UPDATE SKIP LOCKED`), kuncinya diperpanjang selama
//!   dikerjakan. Kunci habis (worker mati) → sesi diambil ulang; ini menggantikan langkah
//!   "antre ulang sesi macet" Python. Satu konversi ffmpeg sekaligus.
//! - **Sweep** tiap `RECORDING_SWEEP_INTERVAL_MINUTES`: sesi terlantar, potongan sesi gagal yang
//!   kedaluwarsa, dan hapus audio otomatis (`RECORDING_AUDIO_RETENTION_DAYS`, fitur baru).

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{anyhow, Result};
use chrono::{DateTime, Utc};
use kioku_common::env::Env;
use kioku_common::pycompat::py_strip;
use kioku_recording::session::{chunk_key, chunk_prefix, contiguous_prefix_length, ext_for_mime, index_of_key};
use kioku_recording::storage::RecStorage;
use kioku_recording::store::{self, SessionFinalize, StoreError, StoreLimits};
use sqlx::{PgPool, Row};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::config::DEFAULTS;
use crate::guards::Heartbeat;

const ENV: Env = Env { defaults: DEFAULTS };

pub const UNEXPECTED: &str = "Terjadi kesalahan tak terduga saat memproses rekaman. Coba selesaikan lagi.";
pub const ABANDONED_EMPTY: &str = "Sesi terlantar tanpa potongan yang dapat dipakai.";

#[derive(Clone, Debug)]
pub struct RecConfig {
    pub database_url: String,
    pub db_max_connections: u32,
    pub minio_endpoint: String,
    pub minio_access_key: String,
    pub minio_secret_key: String,
    pub minio_bucket: String,
    pub minio_secure: bool,
    pub limits: StoreLimits,
    pub sample_rate: i64,
    pub bitrate_kbps: i64,
    /// Kunci finalize = `RECORDING_FINALIZE_STALE_MINUTES` (batas "macet" Python).
    pub lease: Duration,
    pub heartbeat: Duration,
    pub abandon: chrono::Duration,
    pub failed_retention: chrono::Duration,
    pub sweep_interval: Duration,
    pub audio_retention_days: i64,
    /// `PIPELINE_SOFT_TIME_LIMIT_SECONDS` (time limit task finalize Celery).
    pub time_limit: Duration,
    pub poll_interval: Duration,
}

/// `GATEWAY_RUST_ROUTES` berisi `recordings`?
pub fn recordings_enabled(routes: &str) -> bool {
    routes.split(',').any(|g| g.trim() == "recordings")
}

/// `None` bila kelompok `recordings` masih dijawab FastAPI (Celery yang memfinalisasi & sweep).
pub fn config_from_env() -> Result<Option<RecConfig>> {
    if !recordings_enabled(&ENV.required("GATEWAY_RUST_ROUTES")?) {
        return Ok(None);
    }
    let engine = ENV.required("PIPELINE_ENGINE")?;
    if engine != "rust" {
        return Err(anyhow!("kelompok recordings di GATEWAY_RUST_ROUTES butuh PIPELINE_ENGINE=rust (sekarang {engine:?})"));
    }
    let minutes = |name: &str| -> Result<i64> { ENV.parse::<i64>(name) };
    let lease_minutes = minutes("RECORDING_FINALIZE_STALE_MINUTES")?;
    let heartbeat = Duration::from_secs(ENV.parse::<u64>("PIPELINE_HEARTBEAT_SECONDS")?.max(1));
    if lease_minutes <= 0 || heartbeat.as_secs() as i64 >= lease_minutes * 60 {
        return Err(anyhow!(
            "PIPELINE_HEARTBEAT_SECONDS={} harus lebih kecil dari RECORDING_FINALIZE_STALE_MINUTES={lease_minutes} menit (kunci finalize)",
            heartbeat.as_secs()
        ));
    }
    let sweep = minutes("RECORDING_SWEEP_INTERVAL_MINUTES")?;
    if sweep <= 0 {
        return Err(anyhow!("RECORDING_SWEEP_INTERVAL_MINUTES harus > 0"));
    }
    Ok(Some(RecConfig {
        database_url: ENV.required("DATABASE_URL")?,
        db_max_connections: ENV.parse::<u32>("RECORDING_WORKER_DB_MAX_CONNECTIONS")?.max(2),
        minio_endpoint: ENV.required("MINIO_ENDPOINT")?,
        minio_access_key: ENV.required("MINIO_ACCESS_KEY")?,
        minio_secret_key: ENV.required("MINIO_SECRET_KEY")?,
        minio_bucket: ENV.required("MINIO_BUCKET")?,
        minio_secure: ENV.parse_bool("MINIO_SECURE")?,
        limits: StoreLimits {
            max_upload_size_mb: ENV.parse("MAX_UPLOAD_SIZE_MB")?,
            max_audio_duration_hours: ENV.parse("MAX_AUDIO_DURATION_HOURS")?,
            llm_provider: ENV.required("LLM_PROVIDER")?,
            openai_transcribe_max_upload_mb: ENV.parse("OPENAI_TRANSCRIBE_MAX_UPLOAD_MB")?,
        },
        sample_rate: ENV.parse("RECORDING_OUTPUT_SAMPLE_RATE")?,
        bitrate_kbps: ENV.parse("RECORDING_OUTPUT_BITRATE_KBPS")?,
        lease: Duration::from_secs(lease_minutes as u64 * 60),
        heartbeat,
        abandon: chrono::Duration::minutes(minutes("RECORDING_SESSION_ABANDON_MINUTES")?),
        failed_retention: chrono::Duration::hours(ENV.parse("RECORDING_FAILED_RETENTION_HOURS")?),
        sweep_interval: Duration::from_secs(sweep as u64 * 60),
        audio_retention_days: ENV.parse("RECORDING_AUDIO_RETENTION_DAYS")?,
        time_limit: Duration::from_secs(ENV.parse("PIPELINE_SOFT_TIME_LIMIT_SECONDS")?),
        poll_interval: Duration::from_secs(ENV.parse::<u64>("PIPELINE_POLL_INTERVAL_SECONDS")?.max(1)),
    }))
}

// ---- antrean finalize (kunci + fencing) ------------------------------------------------------

/// Sesi yang sedang difinalisasi worker ini. `claim` = `finalize_claim` yang ditulis saat klaim;
/// nilainya tetap selama klaim ini (heartbeat hanya menggeser `finalize_locked_until`), dan setiap
/// tulisan disaring dengannya. Klaim baru = UUID baru, jadi percobaan lama tidak bisa menimpa apa
/// pun, juga kalau heartbeat-nya terputus di tengah query.
#[derive(Clone, Debug)]
pub struct Claimed {
    pub id: Uuid,
    pub meeting_id: Uuid,
    pub mime_type: String,
    pub chunk_count: i32,
    pub claim: Uuid,
}

/// Ambil satu sesi `finalizing` yang belum dikunci (atau kuncinya habis).
pub async fn claim(pool: &PgPool, lease: Duration) -> Result<Option<Claimed>> {
    let token = Uuid::new_v4();
    let row = sqlx::query(
        "UPDATE recording_sessions s SET finalize_locked_until = now() + make_interval(secs => $1), finalize_claim = $2 \
         FROM (SELECT id FROM recording_sessions WHERE status = 'finalizing' \
                 AND (finalize_locked_until IS NULL OR finalize_locked_until < now()) \
               ORDER BY last_activity_at, id LIMIT 1 FOR UPDATE SKIP LOCKED) c \
         WHERE s.id = c.id RETURNING s.id, s.meeting_id, s.mime_type, s.chunk_count",
    )
    .bind(lease.as_secs_f64())
    .bind(token)
    .fetch_optional(pool)
    .await?;
    let Some(r) = row else { return Ok(None) };
    Ok(Some(Claimed {
        id: r.try_get("id")?,
        meeting_id: r.try_get("meeting_id")?,
        mime_type: r.try_get("mime_type")?,
        chunk_count: r.try_get("chunk_count")?,
        claim: token,
    }))
}

/// Perpanjang kunci. `Ok(false)` = klaim sudah bukan milik percobaan ini (atau sesi sudah selesai).
pub async fn extend(pool: &PgPool, c: &Claimed, lease: Duration) -> Result<bool> {
    let done = sqlx::query(
        "UPDATE recording_sessions SET finalize_locked_until = now() + make_interval(secs => $3) \
         WHERE id = $1 AND status = 'finalizing' AND finalize_claim = $2",
    )
    .bind(c.id)
    .bind(c.claim)
    .bind(lease.as_secs_f64())
    .execute(pool)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// Tulisan akhir yang dipagari klaim (selalu melepas kunci dan klaim); `Ok(false)` = klaim hilang,
/// tidak ada yang ditulis. `extra` = kolom tambahan; `$3` di dalamnya = `message`.
async fn fenced(pool: &PgPool, c: &Claimed, extra: &str, message: Option<&str>) -> Result<bool> {
    let sql = format!(
        "UPDATE recording_sessions SET finalize_locked_until = NULL, finalize_claim = NULL{extra} \
         WHERE id = $1 AND status = 'finalizing' AND finalize_claim = $2"
    );
    let mut q = sqlx::query(&sql).bind(c.id).bind(c.claim);
    if let Some(m) = message {
        q = q.bind(m);
    }
    Ok(q.execute(pool).await?.rows_affected() == 1)
}

/// `_mark_failed`: `failed` + pesan; potongan dipertahankan untuk dicoba ulang lewat finish.
/// (Sukses ditulis `store_recording_result` dalam transaksi rekaman, lihat `SessionFinalize`.)
pub async fn mark_failed(pool: &PgPool, c: &Claimed, message: &str) -> Result<bool> {
    fenced(pool, c, ", status = 'failed', error_message = $3, finished_at = now()", Some(message)).await
}

/// Worker berhenti (SIGTERM): kunci dilepas supaya sesi langsung bisa diambil lagi.
pub async fn give_back(pool: &PgPool, c: &Claimed) -> Result<bool> {
    fenced(pool, c, "", None).await
}

// ---- finalize ----------------------------------------------------------------------------------

/// Penyebab gagal: `Message` dicatat apa adanya, `Unexpected` dengan pesan umum (+ log).
#[derive(Debug)]
pub enum FinalizeError {
    Message(String),
    Unexpected(anyhow::Error),
    /// Klaim sudah bukan milik percobaan ini; tidak ada yang ditulis.
    LeaseLost,
}

impl From<StoreError> for FinalizeError {
    fn from(e: StoreError) -> Self {
        match e {
            StoreError::Http { detail, .. } => FinalizeError::Message(detail),
            StoreError::Internal(e) => FinalizeError::Unexpected(e),
            StoreError::LeaseLost => FinalizeError::LeaseLost,
        }
    }
}

impl From<anyhow::Error> for FinalizeError {
    fn from(e: anyhow::Error) -> Self {
        FinalizeError::Unexpected(e)
    }
}

impl From<sqlx::Error> for FinalizeError {
    fn from(e: sqlx::Error) -> Self {
        FinalizeError::Unexpected(e.into())
    }
}

/// Berkas sementara yang selalu dihapus (juga saat dibatalkan/timeout).
struct TempFile(PathBuf);

impl TempFile {
    fn new(suffix: &str) -> Self {
        TempFile(std::env::temp_dir().join(format!("kioku-{}{suffix}", Uuid::new_v4())))
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Pesan `AudioConversionError` Python dari hasil ffmpeg: stderr di-strip, 500 karakter terakhir.
pub fn conversion_error(stderr: &str, code: i32) -> String {
    let detail = py_strip(stderr);
    let chars: Vec<char> = detail.chars().collect();
    let tail: String = chars[chars.len().saturating_sub(500)..].iter().collect();
    if tail.is_empty() {
        format!("Konversi audio gagal: ffmpeg keluar dengan kode {code}")
    } else {
        format!("Konversi audio gagal: {tail}")
    }
}

/// `audio_convert.convert_to_m4a`: argumen persis Python.
async fn convert_to_m4a(src: &std::path::Path, dst: &std::path::Path, rate: i64, kbps: i64) -> Result<(), FinalizeError> {
    let out = tokio::process::Command::new("ffmpeg")
        .arg("-y")
        .args(["-loglevel", "error"])
        .arg("-i")
        .arg(src)
        .arg("-vn")
        .args(["-ac", "1"])
        .args(["-ar", &rate.to_string()])
        .args(["-c:a", "aac"])
        .args(["-b:a", &format!("{kbps}k")])
        .arg(dst)
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true)
        .output()
        .await;
    let out = match out {
        Ok(o) => o,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(FinalizeError::Message("ffmpeg tidak ditemukan di server ini.".into()))
        }
        Err(e) => return Err(FinalizeError::Unexpected(e.into())),
    };
    if out.status.success() {
        return Ok(());
    }
    use std::os::unix::process::ExitStatusExt;
    // subprocess: proses yang mati karena sinyal N punya returncode -N.
    let code = out.status.code().unwrap_or_else(|| -out.status.signal().unwrap_or(0));
    Err(FinalizeError::Message(conversion_error(&String::from_utf8_lossy(&out.stderr), code)))
}

/// Isi `finalize_session` Python di antara klaim dan penandaan hasil.
async fn finalize_work(pool: &PgPool, storage: &RecStorage, cfg: &RecConfig, c: &Claimed) -> Result<(), FinalizeError> {
    let meeting: Option<Uuid> = sqlx::query_scalar("SELECT id FROM meetings WHERE id = $1").bind(c.meeting_id).fetch_optional(pool).await?;
    if meeting.is_none() {
        return Err(FinalizeError::Message("Meeting tidak ditemukan.".into()));
    }
    if let Some(e) = store::pipeline_active_error(store::existing_status(pool, c.meeting_id).await?.as_deref()) {
        return Err(e.into());
    }
    // `EXT_BY_MIME[session.mime_type]`: mime di luar daftar = KeyError → kesalahan tak terduga.
    let ext = ext_for_mime(&c.mime_type).ok_or_else(|| anyhow!("mime_type sesi tidak dikenal: {:?}", c.mime_type))?;
    let src = TempFile::new(&format!(".{ext}"));
    let dst = TempFile::new(".m4a");
    {
        use tokio::io::AsyncWriteExt;
        let mut merged = tokio::fs::File::create(&src.0).await.map_err(anyhow::Error::from)?;
        // Byte demi byte: hanya potongan pertama yang membawa header container.
        for index in 0..c.chunk_count as i64 {
            match storage.get_bytes(&chunk_key(c.id, index)).await? {
                Ok(bytes) => merged.write_all(&bytes).await.map_err(anyhow::Error::from)?,
                Err(_) => {
                    return Err(FinalizeError::Message(format!(
                        "Potongan rekaman ke-{index} tidak ditemukan di penyimpanan. Rekam ulang atau hubungi admin."
                    )))
                }
            }
        }
        merged.flush().await.map_err(anyhow::Error::from)?;
    }
    convert_to_m4a(&src.0, &dst.0, cfg.sample_rate, cfg.bitrate_kbps).await?;
    // Task tersendiri: pembatalan percobaan (SIGTERM, klaim hilang, timeout) tidak memotongnya di
    // antara commit dan pembersihan. Sesi `finalized` ditulis di transaksi rekaman; kalau klaimnya
    // sudah dilepas/diambil alih, tidak ada yang ditulis dan objek barunya dihapus lagi.
    let (pool, storage, limits) = (pool.clone(), storage.clone(), cfg.limits.clone());
    let finalize = SessionFinalize { session_id: c.id, claim: c.claim };
    let (meeting_id, session_id) = (c.meeting_id, c.id);
    let stored = tokio::spawn(async move {
        let r = store::store_recording_result(&pool, &storage, &limits, meeting_id, &dst.0, "m4a", Some(finalize)).await;
        drop(dst);
        if r.is_ok() {
            tracing::info!(session = %session_id, "sesi rekam langsung difinalisasi");
            if let Err(e) = storage.delete_prefix(&chunk_prefix(session_id)).await {
                tracing::warn!(session = %session_id, error = %format!("{e:#}"), "Gagal membersihkan potongan sesi");
            }
        }
        r
    });
    stored.await.map_err(anyhow::Error::from)??;
    Ok(())
}

/// Satu sesi: kerjakan dengan heartbeat + batas waktu, lalu catat hasilnya.
pub async fn finalize_one(pool: &PgPool, storage: &RecStorage, cfg: &RecConfig, c: Claimed, stop: &CancellationToken) {
    let id = c.id;
    tracing::info!(session = %id, chunks = c.chunk_count, "mulai memfinalisasi sesi rekam langsung");
    let lost = CancellationToken::new();
    let heartbeat = {
        let (pool, c, lost, lease) = (pool.clone(), c.clone(), lost.clone(), cfg.lease);
        Heartbeat::spawn(cfg.heartbeat, move || {
            let (pool, c, lost) = (pool.clone(), c.clone(), lost.clone());
            async move {
                match extend(&pool, &c, lease).await {
                    Ok(true) => {}
                    Ok(false) => lost.cancel(),
                    Err(e) => tracing::warn!(session = %c.id, error = %e, "gagal memperpanjang kunci finalize"),
                }
            }
        })
    };
    let work = async {
        match tokio::time::timeout(cfg.time_limit, finalize_work(pool, storage, cfg, &c)).await {
            Ok(r) => r,
            // SoftTimeLimitExceeded Python tertangkap `except Exception` → pesan umum.
            Err(_) => Err(FinalizeError::Unexpected(anyhow!("batas waktu finalize terlampaui (PIPELINE_SOFT_TIME_LIMIT_SECONDS)"))),
        }
    };
    let outcome = tokio::select! {
        r = work => r,
        _ = lost.cancelled() => {
            tracing::warn!(session = %id, "kunci finalize hilang; percobaan dihentikan tanpa menulis hasil");
            return;
        }
        _ = stop.cancelled() => {
            drop(heartbeat);
            tracing::info!(session = %id, "worker berhenti; sesi dikembalikan ke antrean");
            if let Err(e) = give_back(pool, &c).await {
                tracing::error!(session = %id, error = %e, "gagal melepas kunci; sesi diambil ulang setelah kuncinya habis");
            }
            return;
        }
    };
    drop(heartbeat);
    let written = match &outcome {
        // Sukses sudah tercatat (dan potongan dibersihkan) di dalam finalize_work.
        Ok(()) => return,
        Err(FinalizeError::LeaseLost) => {
            tracing::warn!(session = %id, "klaim finalize hilang sebelum hasil dicatat; tidak ada yang ditulis");
            return;
        }
        Err(FinalizeError::Message(m)) => mark_failed(pool, &c, m).await,
        Err(FinalizeError::Unexpected(e)) => {
            tracing::error!(session = %id, error = %format!("{e:#}"), "Finalisasi sesi rekaman gagal tak terduga");
            mark_failed(pool, &c, UNEXPECTED).await
        }
    };
    match (written, &outcome) {
        (Ok(true), Err(FinalizeError::Message(m))) => tracing::warn!(session = %id, pesan = %m, "finalisasi gagal"),
        (Ok(true), _) => {}
        (Ok(false), _) => tracing::warn!(session = %id, "klaim finalize hilang sebelum hasil dicatat"),
        (Err(e), _) => tracing::error!(session = %id, error = %e, "gagal mencatat hasil finalize; sesi diambil ulang setelah kuncinya habis"),
    }
}

// ---- sweep -------------------------------------------------------------------------------------

#[derive(Debug, Default, PartialEq)]
pub struct SweepStats {
    pub finalizing: usize,
    pub abandoned: usize,
    pub failed_cleaned: usize,
    pub audio_deleted: usize,
    /// Baris/bagian yang gagal (storage/DB sesaat); dicoba lagi putaran berikutnya.
    pub errors: usize,
}

async fn ids(pool: &PgPool, sql: &str, cutoff: DateTime<Utc>) -> Result<Vec<Uuid>> {
    Ok(sqlx::query_scalar(sql).bind(cutoff).fetch_all(pool).await?)
}

/// Satu sesi terlantar: deret potongan berurutan → `finalizing`, tidak ada → `abandoned`.
async fn sweep_abandoned_one(pool: &PgPool, storage: &RecStorage, id: Uuid, cutoff: DateTime<Utc>, stats: &mut SweepStats) -> Result<()> {
    let present: BTreeSet<i64> = storage.list_objects(&chunk_prefix(id)).await?.iter().filter_map(|(k, _)| index_of_key(k)).collect();
    let usable = contiguous_prefix_length(&present);
    // Klaim atomik; potongan yang masuk sesaat setelah pemindaian membatalkannya.
    let base = "WHERE id = $1 AND status = 'recording' AND last_activity_at < $2";
    if usable == 0 {
        let done = sqlx::query(&format!(
            "UPDATE recording_sessions SET status = 'abandoned', error_message = $3, finished_at = now() {base}"
        ))
        .bind(id)
        .bind(cutoff)
        .bind(ABANDONED_EMPTY)
        .execute(pool)
        .await?;
        if done.rows_affected() == 1 {
            stats.abandoned += 1;
            storage.delete_prefix(&chunk_prefix(id)).await?;
        }
    } else {
        let done = sqlx::query(&format!(
            "UPDATE recording_sessions SET status = 'finalizing', chunk_count = $3, last_activity_at = now(), \
             finalize_locked_until = NULL, finalize_claim = NULL {base}"
        ))
        .bind(id)
        .bind(cutoff)
        .bind(usable as i32)
        .execute(pool)
        .await?;
        stats.finalizing += done.rows_affected() as usize;
    }
    Ok(())
}

/// Satu sesi `failed` kedaluwarsa → `abandoned` + potongannya dihapus.
async fn cleanup_failed_one(pool: &PgPool, storage: &RecStorage, id: Uuid, stats: &mut SweepStats) -> Result<()> {
    // Klaim dulu, hapus kemudian: organizer yang mencoba ulang sesaat sebelumnya menang.
    let done = sqlx::query("UPDATE recording_sessions SET status = 'abandoned' WHERE id = $1 AND status = 'failed'")
        .bind(id)
        .execute(pool)
        .await?;
    if done.rows_affected() == 1 {
        stats.failed_cleaned += 1;
        storage.delete_prefix(&chunk_prefix(id)).await?;
    }
    Ok(())
}

/// Satu rekaman kedaluwarsa: objek dulu, tanda kemudian (storage putus = dicoba lagi nanti).
async fn delete_audio_one(pool: &PgPool, storage: &RecStorage, id: Uuid, key: &str, stats: &mut SweepStats) -> Result<()> {
    storage.delete_file(key).await?;
    let done = sqlx::query("UPDATE recordings SET audio_deleted_at = now() WHERE id = $1 AND audio_deleted_at IS NULL")
        .bind(id)
        .execute(pool)
        .await?;
    stats.audio_deleted += done.rows_affected() as usize;
    Ok(())
}

/// `sweep_abandoned_sessions` + `cleanup_expired_failed_sessions` + hapus audio otomatis.
/// Tiap bagian dan tiap baris berdiri sendiri: kegagalan satu (storage/DB sesaat) dicatat di log
/// dan dihitung di `errors`, sisanya tetap dikerjakan; yang gagal dicoba lagi di putaran berikutnya.
pub async fn sweep(pool: &PgPool, storage: &RecStorage, cfg: &RecConfig, now: DateTime<Utc>) -> SweepStats {
    let mut stats = SweepStats::default();
    let failed = |stats: &mut SweepStats, what: &str, id: Option<Uuid>, e: anyhow::Error| {
        stats.errors += 1;
        tracing::warn!(id = ?id, error = %format!("{e:#}"), "sweep rekaman: {what} gagal; dicoba lagi putaran berikutnya");
    };

    let cutoff = now - cfg.abandon;
    match ids(pool, "SELECT id FROM recording_sessions WHERE status = 'recording' AND last_activity_at < $1", cutoff).await {
        Ok(list) => {
            for id in list {
                if let Err(e) = sweep_abandoned_one(pool, storage, id, cutoff, &mut stats).await {
                    failed(&mut stats, "sesi terlantar", Some(id), e);
                }
            }
        }
        Err(e) => failed(&mut stats, "daftar sesi terlantar", None, e),
    }

    let cutoff = now - cfg.failed_retention;
    match ids(pool, "SELECT id FROM recording_sessions WHERE status = 'failed' AND finished_at < $1", cutoff).await {
        Ok(list) => {
            for id in list {
                if let Err(e) = cleanup_failed_one(pool, storage, id, &mut stats).await {
                    failed(&mut stats, "sesi gagal kedaluwarsa", Some(id), e);
                }
            }
        }
        Err(e) => failed(&mut stats, "daftar sesi gagal", None, e),
    }

    if cfg.audio_retention_days > 0 {
        let cutoff = now - chrono::Duration::days(cfg.audio_retention_days);
        let due = sqlx::query(
            "SELECT id, file_url FROM recordings WHERE processing_status IN ('completed', 'failed') \
             AND audio_deleted_at IS NULL AND uploaded_at < $1 ORDER BY uploaded_at",
        )
        .bind(cutoff)
        .fetch_all(pool)
        .await;
        match due {
            Ok(rows) => {
                for r in rows {
                    let (id, key): (Uuid, String) = (r.get("id"), r.get("file_url"));
                    if let Err(e) = delete_audio_one(pool, storage, id, &key, &mut stats).await {
                        failed(&mut stats, "hapus audio kedaluwarsa", Some(id), e);
                    }
                }
            }
            Err(e) => failed(&mut stats, "daftar audio kedaluwarsa", None, e.into()),
        }
    }
    stats
}

// ---- loop --------------------------------------------------------------------------------------

pub async fn run(cfg: RecConfig, stop: CancellationToken) -> Result<()> {
    let pool = sqlx::postgres::PgPoolOptions::new().max_connections(cfg.db_max_connections).connect_lazy(&cfg.database_url)?;
    let storage = RecStorage::new(&cfg.minio_endpoint, cfg.minio_secure, &cfg.minio_access_key, &cfg.minio_secret_key, &cfg.minio_bucket);
    tracing::info!(
        sweep_menit = cfg.sweep_interval.as_secs() / 60,
        hapus_audio_hari = cfg.audio_retention_days,
        "pekerjaan rekaman (finalize rekam langsung, sweep, hapus audio) aktif di worker Rust"
    );
    let sweeper = {
        let (pool, storage, cfg, stop) = (pool.clone(), storage.clone(), cfg.clone(), stop.clone());
        tokio::spawn(async move {
            loop {
                let s = sweep(&pool, &storage, &cfg, Utc::now()).await;
                if s != SweepStats::default() {
                    tracing::info!(?s, "sweep rekaman selesai");
                }
                tokio::select! {
                    _ = tokio::time::sleep(cfg.sweep_interval) => {}
                    _ = stop.cancelled() => return,
                }
            }
        })
    };
    // Satu sesi sekaligus = paling banyak satu ffmpeg berjalan.
    loop {
        if stop.is_cancelled() {
            break;
        }
        match claim(&pool, cfg.lease).await {
            Ok(Some(c)) => finalize_one(&pool, &storage, &cfg, c, &stop).await,
            Ok(None) => tokio::select! {
                _ = tokio::time::sleep(cfg.poll_interval) => {}
                _ = stop.cancelled() => break,
            },
            Err(e) => {
                tracing::error!(error = %e, "gagal mengambil antrean finalize");
                tokio::select! {
                    _ = tokio::time::sleep(cfg.poll_interval) => {}
                    _ = stop.cancelled() => break,
                }
            }
        }
    }
    let _ = sweeper.await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switch_reads_gateway_route_list() {
        assert!(recordings_enabled("auth, recordings"));
        assert!(!recordings_enabled("auth,recording"));
        assert!(!recordings_enabled(""));
    }

    #[test]
    fn conversion_error_matches_python() {
        assert_eq!(conversion_error("  \n", 1), "Konversi audio gagal: ffmpeg keluar dengan kode 1");
        assert_eq!(conversion_error("x\n", -9), "Konversi audio gagal: x");
        let long = format!("{}é", "a".repeat(600));
        let msg = conversion_error(&long, 1);
        assert_eq!(msg.chars().count(), "Konversi audio gagal: ".len() + 500);
        assert!(msg.ends_with("aé"));
    }

    /// Database `*_parity` (jaringan compose, lihat CLAUDE.md "Tests").
    async fn test_pool() -> PgPool {
        let url = std::env::var("TEST_DATABASE_URL").expect("TEST_DATABASE_URL belum diset");
        assert!(url.rsplit('/').next().unwrap_or_default().ends_with("_parity"), "hanya boleh database *_parity");
        PgPool::connect(&url).await.unwrap()
    }

    fn test_storage() -> RecStorage {
        let env = |k: &str| std::env::var(k).unwrap_or_else(|_| "minioadmin".into());
        RecStorage::new("minio:9000", false, &env("MINIO_ACCESS_KEY"), &env("MINIO_SECRET_KEY"), "kioku-parity")
    }

    fn test_cfg(retention_days: i64) -> RecConfig {
        RecConfig {
            database_url: String::new(),
            db_max_connections: 2,
            minio_endpoint: String::new(),
            minio_access_key: String::new(),
            minio_secret_key: String::new(),
            minio_bucket: String::new(),
            minio_secure: false,
            limits: StoreLimits { max_upload_size_mb: 200, max_audio_duration_hours: 2, llm_provider: "gemini".into(), openai_transcribe_max_upload_mb: 25 },
            sample_rate: 16000,
            bitrate_kbps: 48,
            lease: Duration::from_secs(60),
            heartbeat: Duration::from_secs(10),
            abandon: chrono::Duration::minutes(10),
            failed_retention: chrono::Duration::hours(24),
            sweep_interval: Duration::from_secs(60),
            audio_retention_days: retention_days,
            time_limit: Duration::from_secs(60),
            poll_interval: Duration::from_secs(1),
        }
    }

    /// Sesi aktif sisa test lain dinetralkan supaya klaim/sweep hanya melihat milik test ini.
    async fn neutralize(pool: &PgPool) {
        sqlx::query("UPDATE recording_sessions SET status = 'abandoned' WHERE status IN ('recording', 'finalizing', 'failed')").execute(pool).await.unwrap();
    }

    /// Meeting + organizer baru.
    async fn meeting(pool: &PgPool) -> (Uuid, Uuid) {
        let (user, meeting) = (Uuid::new_v4(), Uuid::new_v4());
        sqlx::query("INSERT INTO users (id, email, name, auth_provider, role, created_at) VALUES ($1, $2, 'Org', 'local', 'user', now())")
            .bind(user)
            .bind(format!("org-{user}@rec.test"))
            .execute(pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO meetings (id, organizer_id, title, scheduled_at, status, created_at, duration_minutes, attendance_locked) \
             VALUES ($1, $2, 'Rapat Rekaman', now(), 'scheduled', now(), 60, false)",
        )
        .bind(meeting)
        .bind(user)
        .execute(pool)
        .await
        .unwrap();
        (meeting, user)
    }

    async fn session(pool: &PgPool, meeting: Uuid, user: Uuid, status: &str, idle_minutes: i64) -> Uuid {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO recording_sessions (id, meeting_id, user_id, mime_type, status, chunk_count, last_activity_at, created_at, finished_at) \
             VALUES ($1, $2, $3, 'audio/webm', $4, 0, now() - make_interval(mins => $5), now(), now() - make_interval(mins => $5))",
        )
        .bind(id)
        .bind(meeting)
        .bind(user)
        .bind(status)
        .bind(idle_minutes as i32)
        .execute(pool)
        .await
        .unwrap();
        id
    }

    async fn status(pool: &PgPool, id: Uuid) -> (String, i32, Option<String>) {
        let r = sqlx::query("SELECT status, chunk_count, error_message FROM recording_sessions WHERE id = $1").bind(id).fetch_one(pool).await.unwrap();
        (r.get("status"), r.get("chunk_count"), r.get("error_message"))
    }

    #[tokio::test]
    #[ignore = "butuh Postgres (TEST_DATABASE_URL) dan MinIO"]
    async fn claim_is_exclusive_and_fenced() {
        let pool = test_pool().await;
        neutralize(&pool).await;
        let (m, u) = meeting(&pool).await;
        let id = session(&pool, m, u, "finalizing", 0).await;
        let first = claim(&pool, Duration::from_secs(60)).await.unwrap().expect("sesi diambil");
        assert_eq!(first.id, id);
        assert!(claim(&pool, Duration::from_secs(60)).await.unwrap().is_none(), "terkunci");
        assert!(extend(&pool, &first, Duration::from_secs(60)).await.unwrap());
        // kunci habis → percobaan lain mengambil; yang lama tidak boleh menulis lagi
        sqlx::query("UPDATE recording_sessions SET finalize_locked_until = now() - interval '1 second' WHERE id = $1").bind(id).execute(&pool).await.unwrap();
        let second = claim(&pool, Duration::from_secs(60)).await.unwrap().expect("diambil ulang");
        assert_ne!(first.claim, second.claim);
        assert!(!extend(&pool, &first, Duration::from_secs(60)).await.unwrap());
        assert!(!mark_failed(&pool, &first, "basi").await.unwrap());
        // percobaan basi yang sampai ke store: tidak ada rekaman, objeknya dihapus lagi
        let storage = test_storage();
        let audio = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../parity/oracle/audio/cbr_lame.mp3");
        let stale = store::store_recording_result(&pool, &storage, &test_cfg(0).limits, m, &audio, "mp3",
            Some(SessionFinalize { session_id: id, claim: first.claim })).await;
        assert!(matches!(stale, Err(StoreError::LeaseLost)), "{stale:?}");
        let recs: i64 = sqlx::query_scalar("SELECT count(*) FROM recordings WHERE meeting_id = $1").bind(m).fetch_one(&pool).await.unwrap();
        assert_eq!(recs, 0);
        assert!(storage.list_objects(&format!("recordings/{m}/")).await.unwrap().is_empty());
        // give_back melepas kunci dan klaim → langsung bisa diambil lagi dengan klaim baru
        assert!(give_back(&pool, &second).await.unwrap());
        assert!(!mark_failed(&pool, &second, "basi").await.unwrap());
        let third = claim(&pool, Duration::from_secs(60)).await.unwrap().expect("diambil lagi setelah give_back");
        assert!(mark_failed(&pool, &third, "Konversi audio gagal: x").await.unwrap());
        assert_eq!(status(&pool, id).await, ("failed".into(), 0, Some("Konversi audio gagal: x".into())));
        assert!(!extend(&pool, &third, Duration::from_secs(60)).await.unwrap(), "selesai = heartbeat berhenti");

        // sukses: rekaman `queued` dan sesi `finalized` ditulis dalam satu transaksi
        sqlx::query("UPDATE recording_sessions SET status = 'finalizing' WHERE id = $1").bind(id).execute(&pool).await.unwrap();
        let fourth = claim(&pool, Duration::from_secs(60)).await.unwrap().expect("sesi diambil");
        let stored = store::store_recording_result(&pool, &storage, &test_cfg(0).limits, m, &audio, "mp3",
            Some(SessionFinalize { session_id: id, claim: fourth.claim })).await.unwrap();
        assert_eq!(status(&pool, id).await, ("finalized".into(), 0, None));
        assert!(!give_back(&pool, &fourth).await.unwrap(), "sesi selesai tidak dikembalikan ke antrean");
        storage.delete_file(&stored.file_url).await.unwrap();
    }

    #[tokio::test]
    #[ignore = "butuh Postgres (TEST_DATABASE_URL) dan MinIO"]
    async fn sweep_finalizes_contiguous_chunks_and_abandons_empty() {
        let (pool, storage) = (test_pool().await, test_storage());
        neutralize(&pool).await;
        let (m1, u1) = meeting(&pool).await;
        let gap = session(&pool, m1, u1, "recording", 30).await;
        for i in [0, 1, 3] {
            storage.put_bytes(&chunk_key(gap, i), vec![1, 2, 3]).await.unwrap();
        }
        let (m2, u2) = meeting(&pool).await;
        let empty = session(&pool, m2, u2, "recording", 30).await;
        let (m3, u3) = meeting(&pool).await;
        let fresh = session(&pool, m3, u3, "recording", 1).await;
        let old_failed = session(&pool, m3, u3, "failed", 25 * 60).await;
        storage.put_bytes(&chunk_key(old_failed, 0), vec![1]).await.unwrap();
        assert_eq!(sweep(&pool, &storage, &test_cfg(0), Utc::now()).await.errors, 0);
        assert_eq!(status(&pool, gap).await, ("finalizing".into(), 2, None));
        assert_eq!(status(&pool, empty).await, ("abandoned".into(), 0, Some(ABANDONED_EMPTY.into())));
        assert_eq!(status(&pool, fresh).await.0, "recording");
        assert_eq!(status(&pool, old_failed).await.0, "abandoned");
        assert!(storage.list_objects(&chunk_prefix(old_failed)).await.unwrap().is_empty());
        storage.delete_prefix(&chunk_prefix(gap)).await.unwrap();
    }

    #[tokio::test]
    #[ignore = "butuh Postgres (TEST_DATABASE_URL) dan MinIO"]
    async fn audio_deletion_only_touches_finished_old_recordings() {
        let (pool, storage) = (test_pool().await, test_storage());
        let mut cases = vec![];
        for (st, days) in [("completed", 31), ("failed", 31), ("queued", 31), ("extracting", 31), ("completed", 29)] {
            let (m, _) = meeting(&pool).await;
            let key = format!("recordings/{m}/{}.mp3", Uuid::new_v4());
            storage.put_bytes(&key, vec![9]).await.unwrap();
            let id = Uuid::new_v4();
            sqlx::query(
                "INSERT INTO recordings (id, meeting_id, file_url, size, duration, uploaded_at, processing_status) \
                 VALUES ($1, $2, $3, 1, 1.0, now() - make_interval(days => $4), $5::processingstatus)",
            )
            .bind(id)
            .bind(m)
            .bind(&key)
            .bind(days)
            .bind(st)
            .execute(&pool)
            .await
            .unwrap();
            cases.push((id, key, st == "completed" && days == 31 || st == "failed"));
        }
        assert_eq!(sweep(&pool, &storage, &test_cfg(30), Utc::now()).await.errors, 0);
        for (id, key, expect_deleted) in cases {
            let deleted: Option<DateTime<Utc>> =
                sqlx::query_scalar("SELECT audio_deleted_at FROM recordings WHERE id = $1").bind(id).fetch_one(&pool).await.unwrap();
            assert_eq!(deleted.is_some(), expect_deleted, "{key}");
            let present = storage.get_bytes(&key).await.unwrap().is_ok();
            assert_eq!(present, !expect_deleted, "{key}");
        }
    }
}
