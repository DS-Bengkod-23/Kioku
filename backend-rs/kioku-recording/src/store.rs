//! `store_recording_result` di `backend/app/services/recording.py`: jalur penyimpanan hasil yang
//! dipakai bersama upload manual (gateway) dan finalize rekam langsung (worker). Tidak mengantre
//! apa pun: worker Rust mengambil baris `queued` langsung dari tabel `recordings`.

use std::path::Path;

use chrono::{DateTime, Utc};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::probe::{self, Check, FileSrc};
use crate::storage::RecStorage;

/// Setting yang dipakai jalur ini (nilai dari `.env`, default di config.py).
#[derive(Clone, Debug)]
pub struct StoreLimits {
    pub max_upload_size_mb: i64,
    pub max_audio_duration_hours: i64,
    pub llm_provider: String,
    pub openai_transcribe_max_upload_mb: i64,
}

/// Baris rekaman baru (`RecordingResponse`).
#[derive(Clone, Debug)]
pub struct Stored {
    pub id: Uuid,
    pub file_url: String,
    pub duration: f64,
    pub size: i64,
    pub uploaded_at: DateTime<Utc>,
}

#[derive(Debug)]
pub enum StoreError {
    /// `HTTPException(status, detail)`.
    Http { status: u16, detail: String },
    Internal(anyhow::Error),
    /// Finalize rekam langsung: klaim sesi sudah bukan milik percobaan ini; tidak ada yang ditulis.
    LeaseLost,
}

/// Sesi rekam langsung yang ditandai `finalized` dalam transaksi yang sama dengan baris rekaman,
/// dipagari `finalize_claim` (lihat `kioku-pipeline` recordings.rs).
#[derive(Clone, Copy, Debug)]
pub struct SessionFinalize {
    pub session_id: Uuid,
    pub claim: Uuid,
}

impl StoreError {
    fn http(status: u16, detail: impl Into<String>) -> Self {
        StoreError::Http { status, detail: detail.into() }
    }
    /// `str(exc.detail)` / pesan untuk `error_message` sesi rekam langsung.
    pub fn detail(&self) -> Option<&str> {
        match self {
            StoreError::Http { detail, .. } => Some(detail),
            StoreError::Internal(_) | StoreError::LeaseLost => None,
        }
    }
}

impl From<anyhow::Error> for StoreError {
    fn from(e: anyhow::Error) -> Self {
        StoreError::Internal(e)
    }
}

impl From<sqlx::Error> for StoreError {
    fn from(e: sqlx::Error) -> Self {
        StoreError::Internal(e.into())
    }
}

/// Status saat pipeline masih memproses rekaman (`_PIPELINE_ACTIVE_STATUSES`).
pub const PIPELINE_ACTIVE: &[&str] = &["queued", "transcribing", "diarizing", "extracting", "sending_email"];

/// `_reject_if_pipeline_active` untuk status rekaman yang ada (kalau ada).
pub fn pipeline_active_error(status: Option<&str>) -> Option<StoreError> {
    let s = status.filter(|s| PIPELINE_ACTIVE.contains(s))?;
    Some(StoreError::http(
        409,
        format!(
            "Rekaman sebelumnya masih diproses AI (status: {s}). Tunggu sampai selesai atau gagal sebelum mengganti/menghapus rekaman ini."
        ),
    ))
}

/// `processing_status` rekaman meeting (tanpa memandang soft-delete, seperti Python).
pub async fn existing_status(db: &PgPool, meeting_id: Uuid) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT processing_status::text FROM recordings WHERE meeting_id = $1")
        .bind(meeting_id)
        .fetch_optional(db)
        .await
}

fn is_integrity(e: &sqlx::Error) -> bool {
    matches!(e, sqlx::Error::Database(db) if db.code().is_some_and(|c| c.starts_with("23")))
}

/// Python `f"{x:.1f}"`.
fn fmt_1f(x: f64) -> String {
    format!("{x:.1}")
}

/// Validasi, simpan ke storage, ganti hasil proses lama, kunci absensi, buat baris `queued`.
pub async fn store_recording_result(
    db: &PgPool,
    storage: &RecStorage,
    limits: &StoreLimits,
    meeting_id: Uuid,
    file: &Path,
    ext: &str,
    finalize: Option<SessionFinalize>,
) -> Result<Stored, StoreError> {
    let size = tokio::fs::metadata(file).await.map_err(anyhow::Error::from)?.len() as i64;
    if size > limits.max_upload_size_mb * 1024 * 1024 {
        return Err(StoreError::http(413, format!("File exceeds maximum size of {}MB", limits.max_upload_size_mb)));
    }
    if limits.llm_provider == "openai" && size > limits.openai_transcribe_max_upload_mb * 1024 * 1024 {
        return Err(StoreError::http(
            413,
            format!(
                "File terlalu besar untuk provider OpenAI (maks. {}MB). Gunakan file yang lebih kecil, atau hubungi admin untuk beralih ke provider Gemini.",
                limits.openai_transcribe_max_upload_mb
            ),
        ));
    }

    let check = {
        let (path, ext) = (file.to_path_buf(), ext.to_string());
        tokio::task::spawn_blocking(move || match FileSrc::open(&path) {
            Ok(src) => probe::check(&src, &ext),
            Err(_) => Check::Unreadable,
        })
        .await
        .map_err(anyhow::Error::from)?
    };
    let duration = match check {
        Check::Unreadable => return Err(StoreError::http(400, "File tidak dapat dibaca sebagai audio yang valid.")),
        Check::Mismatch => return Err(StoreError::http(400, "Isi file tidak sesuai dengan ekstensi yang diklaim.")),
        Check::Ok(d) => d,
    };
    if duration > (limits.max_audio_duration_hours * 3600) as f64 {
        return Err(StoreError::http(
            400,
            format!(
                "Durasi audio ({} jam) melebihi batas maksimum {} jam.",
                fmt_1f(duration / 3600.0),
                limits.max_audio_duration_hours
            ),
        ));
    }

    let object_key = storage.upload_recording(meeting_id, ext, file).await?;

    // Re-cek: upload bisa lama, status rekaman lama bisa berubah sejak pemeriksaan pemanggil.
    let existing = sqlx::query("SELECT id, file_url, processing_status::text AS status FROM recordings WHERE meeting_id = $1")
        .bind(meeting_id)
        .fetch_optional(db)
        .await?;
    let existing_status: Option<String> = existing.as_ref().map(|r| r.try_get("status")).transpose()?;
    if let Some(err) = pipeline_active_error(existing_status.as_deref()) {
        storage.delete_file(&object_key).await?;
        return Err(err);
    }

    let result = async {
        let mut tx = db.begin().await?;
        if let Some(f) = finalize {
            // Pertama, supaya baris sesi terkunci sampai commit: rekaman + sesi `finalized` jadi satu
            // langkah, dan percobaan yang klaimnya sudah diambil alih tidak menulis apa pun.
            let done = sqlx::query(
                "UPDATE recording_sessions SET status = 'finalized', error_message = NULL, finished_at = now(), \
                 finalize_locked_until = NULL, finalize_claim = NULL \
                 WHERE id = $1 AND status = 'finalizing' AND finalize_claim = $2",
            )
            .bind(f.session_id)
            .bind(f.claim)
            .execute(&mut *tx)
            .await?;
            if done.rows_affected() != 1 {
                return Ok(None);
            }
        }
        let mut old_file_url: Option<String> = None;
        if let Some(old) = &existing {
            let old_id: Uuid = old.try_get("id")?;
            old_file_url = Some(old.try_get("file_url")?);
            // _clear_previous_processing: action item manual dipertahankan.
            sqlx::query("DELETE FROM action_items WHERE meeting_id = $1 AND source = 'ai'").bind(meeting_id).execute(&mut *tx).await?;
            sqlx::query("DELETE FROM summaries WHERE meeting_id = $1").bind(meeting_id).execute(&mut *tx).await?;
            sqlx::query("DELETE FROM transcripts WHERE meeting_id = $1").bind(meeting_id).execute(&mut *tx).await?;
            sqlx::query("DELETE FROM recordings WHERE id = $1").bind(old_id).execute(&mut *tx).await?;
        }
        let id = Uuid::new_v4();
        let row = sqlx::query(
            "INSERT INTO recordings (id, meeting_id, file_url, size, duration, uploaded_at, processing_status) \
             VALUES ($1, $2, $3, $4, $5, now(), 'queued') RETURNING uploaded_at",
        )
        .bind(id)
        .bind(meeting_id)
        .bind(&object_key)
        .bind(size)
        .bind(duration)
        .fetch_one(&mut *tx)
        .await?;
        let uploaded_at: DateTime<Utc> = row.try_get("uploaded_at")?;
        if existing.is_some() {
            sqlx::query("UPDATE meetings SET notulen_status = NULL, notulen_edited_at = NULL, attendance_locked = true WHERE id = $1")
                .bind(meeting_id)
                .execute(&mut *tx)
                .await?;
        } else {
            sqlx::query("UPDATE meetings SET attendance_locked = true WHERE id = $1").bind(meeting_id).execute(&mut *tx).await?;
        }
        tx.commit().await?;
        Ok::<_, sqlx::Error>(Some((id, uploaded_at, old_file_url)))
    }
    .await;

    let (id, uploaded_at, old_file_url) = match result {
        Ok(Some(v)) => v,
        Ok(None) => {
            // Transaksi di-rollback (drop); objek yang baru diupload tidak boleh yatim.
            storage.delete_file(&object_key).await?;
            return Err(StoreError::LeaseLost);
        }
        Err(e) if is_integrity(&e) => {
            // Dua upload serentak: yang kalah tidak boleh meninggalkan objek yatim.
            storage.delete_file(&object_key).await?;
            return Err(StoreError::http(409, "Rekaman lain untuk meeting ini baru saja diupload secara bersamaan. Coba lagi."));
        }
        Err(e) => return Err(e.into()),
    };
    if let Some(old) = old_file_url {
        storage.delete_file(&old).await?;
    }
    Ok(Stored { id, file_url: object_key, duration, size, uploaded_at })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duration_message_uses_one_decimal() {
        assert_eq!(fmt_1f(7300.0 / 3600.0), "2.0");
        assert_eq!(fmt_1f(9000.0 / 3600.0), "2.5");
    }

    #[test]
    fn active_statuses_block_replacement() {
        assert!(pipeline_active_error(Some("transcribing")).is_some());
        assert!(pipeline_active_error(Some("completed")).is_none());
        assert!(pipeline_active_error(None).is_none());
    }
}
