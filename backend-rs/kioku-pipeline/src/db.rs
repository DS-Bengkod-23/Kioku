//! Akses database: antrean di tabel `recordings` + penulisan hasil, meniru
//! process_recording.py dan notulen_service.save_ai_results.

use crate::errors::{ErrorKind, PipelineError};
use chrono::{NaiveDate, Utc};
use serde_json::Value;
use sqlx::postgres::PgPool;
use sqlx::Row;
use uuid::Uuid;

fn infra(e: sqlx::Error) -> PipelineError {
    PipelineError::new(ErrorKind::Infra, e.to_string())
}

pub struct Job {
    pub recording_id: Uuid,
    pub meeting_id: Uuid,
    pub file_url: String,
    /// Percobaan ke berapa ini (1 = pertama).
    pub attempt: i32,
}

/// Ambil satu rekaman siap proses dan kunci selama `lease_seconds`.
///
/// Hanya rekaman `queued`, atau rekaman yang sebelumnya sudah dipegang worker Rust
/// (`pipeline_attempts > 0`). Rekaman yang sedang dikerjakan Celery (status aktif,
/// attempts 0) tidak pernah diambil, jadi pindah saklar tidak membuat proses ganda.
pub async fn claim(pool: &PgPool, lease_seconds: i64) -> Result<Option<Job>, PipelineError> {
    let row = sqlx::query(
        "UPDATE recordings SET pipeline_attempts = pipeline_attempts + 1,
                pipeline_locked_until = now() + make_interval(secs => $1),
                pipeline_next_attempt_at = NULL
          WHERE id = (
                SELECT id FROM recordings
                 WHERE (processing_status = 'queued'
                        OR (pipeline_attempts > 0
                            AND processing_status IN ('transcribing', 'diarizing', 'extracting')))
                   AND (pipeline_locked_until IS NULL OR pipeline_locked_until < now())
                   AND (pipeline_next_attempt_at IS NULL OR pipeline_next_attempt_at <= now())
                 ORDER BY uploaded_at
                 FOR UPDATE SKIP LOCKED
                 LIMIT 1)
      RETURNING id, meeting_id, file_url, pipeline_attempts",
    )
    .bind(lease_seconds as f64)
    .fetch_optional(pool)
    .await
    .map_err(infra)?;
    Ok(row.map(|r| Job {
        recording_id: r.get("id"),
        meeting_id: r.get("meeting_id"),
        file_url: r.get("file_url"),
        attempt: r.get("pipeline_attempts"),
    }))
}

pub async fn extend_lease(pool: &PgPool, id: Uuid, lease_seconds: i64) -> Result<(), PipelineError> {
    sqlx::query("UPDATE recordings SET pipeline_locked_until = now() + make_interval(secs => $2) WHERE id = $1")
        .bind(id)
        .bind(lease_seconds as f64)
        .execute(pool)
        .await
        .map_err(infra)?;
    Ok(())
}

/// `_set_step`: tandai langkah selesai lalu pindah status (commit sendiri).
pub async fn set_step(pool: &PgPool, id: Uuid, step: &str, status_after: &str) -> Result<(), PipelineError> {
    sqlx::query(
        "UPDATE recordings
            SET processing_steps = COALESCE(processing_steps, '{}'::jsonb) || jsonb_build_object($2::text, 'completed'),
                processing_status = $3::processingstatus
          WHERE id = $1",
    )
    .bind(id)
    .bind(step)
    .bind(status_after)
    .execute(pool)
    .await
    .map_err(infra)?;
    Ok(())
}

/// Percobaan gagal tapi masih boleh diulang: status dibiarkan di langkah terakhir.
pub async fn schedule_retry(pool: &PgPool, id: Uuid, delay_secs: u64) -> Result<(), PipelineError> {
    sqlx::query(
        "UPDATE recordings SET pipeline_next_attempt_at = now() + make_interval(secs => $2),
                               pipeline_locked_until = NULL
          WHERE id = $1",
    )
    .bind(id)
    .bind(delay_secs as f64)
    .execute(pool)
    .await
    .map_err(infra)?;
    Ok(())
}

/// `_mark_failed` + lepas kunci.
pub async fn mark_failed(pool: &PgPool, id: Uuid, message: &str) -> Result<(), PipelineError> {
    sqlx::query(
        "UPDATE recordings SET processing_status = 'failed', error_message = $2,
                               pipeline_locked_until = NULL, pipeline_next_attempt_at = NULL
          WHERE id = $1",
    )
    .bind(id)
    .bind(message)
    .execute(pool)
    .await
    .map_err(infra)?;
    Ok(())
}

pub async fn release(pool: &PgPool, id: Uuid) -> Result<(), PipelineError> {
    sqlx::query("UPDATE recordings SET pipeline_locked_until = NULL WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await
        .map_err(infra)?;
    Ok(())
}

pub struct Participant {
    pub id: Uuid,
    /// `p.user.name if p.user else p.email`
    pub display_name: String,
}

pub async fn participants(pool: &PgPool, meeting_id: Uuid) -> Result<Vec<Participant>, PipelineError> {
    // Python tidak menetapkan urutan (relasi tanpa order_by), jadi praktisnya ia mendapat
    // urutan fisik baris di tabel. ORDER BY ctid meniru urutan itu secara deterministik
    // (menentukan "nama dobel → yang terakhir menang" dan urutan nama di prompt).
    let rows = sqlx::query(
        "SELECT mp.id, COALESCE(u.name, mp.email) AS display_name
           FROM meeting_participants mp LEFT JOIN users u ON u.id = mp.user_id
          WHERE mp.meeting_id = $1
          ORDER BY mp.ctid",
    )
    .bind(meeting_id)
    .fetch_all(pool)
    .await
    .map_err(infra)?;
    Ok(rows.into_iter().map(|r| Participant { id: r.get("id"), display_name: r.get("display_name") }).collect())
}

pub struct ActionItemRow {
    pub task: String,
    pub assignee_participant_id: Option<Uuid>,
    pub due_date: Option<NaiveDate>,
    pub ai_assignee_text: Option<String>,
    pub ai_due_date_text: Option<String>,
}

pub struct Results {
    pub segments: Value,
    pub tldr: String,
    pub decisions: Value,
    pub topics: Value,
    pub action_items: Vec<ActionItemRow>,
    /// isi NotulenVersion kind=ai (output ML mentah)
    pub ai_version_content: Value,
}

/// Langkah 8 process_recording.py dalam SATU transaksi: Transcript baru, lalu
/// save_ai_results (hapus Summary & action item AI lama; item manual dipertahankan).
pub async fn save_results(pool: &PgPool, meeting_id: Uuid, r: &Results) -> Result<(), PipelineError> {
    let mut tx = pool.begin().await.map_err(infra)?;
    sqlx::query("DELETE FROM transcripts WHERE meeting_id = $1").bind(meeting_id).execute(&mut *tx).await.map_err(infra)?;
    sqlx::query("INSERT INTO transcripts (id, meeting_id, segments) VALUES ($1, $2, $3)")
        .bind(Uuid::new_v4())
        .bind(meeting_id)
        .bind(&r.segments)
        .execute(&mut *tx)
        .await
        .map_err(infra)?;
    sqlx::query("DELETE FROM action_items WHERE meeting_id = $1 AND source = 'ai'")
        .bind(meeting_id)
        .execute(&mut *tx)
        .await
        .map_err(infra)?;
    sqlx::query("DELETE FROM summaries WHERE meeting_id = $1").bind(meeting_id).execute(&mut *tx).await.map_err(infra)?;
    sqlx::query("INSERT INTO summaries (id, meeting_id, tldr, decisions, topics) VALUES ($1, $2, $3, $4, $5)")
        .bind(Uuid::new_v4())
        .bind(meeting_id)
        .bind(&r.tldr)
        .bind(&r.decisions)
        .bind(&r.topics)
        .execute(&mut *tx)
        .await
        .map_err(infra)?;
    for item in &r.action_items {
        sqlx::query(
            "INSERT INTO action_items (id, meeting_id, task, assignee_participant_id, due_date, status, source,
                                       ai_assignee_text, ai_due_date_text)
             VALUES ($1, $2, $3, $4, $5, 'open', 'ai', $6, $7)",
        )
        .bind(Uuid::new_v4())
        .bind(meeting_id)
        .bind(&item.task)
        .bind(item.assignee_participant_id)
        .bind(item.due_date)
        .bind(&item.ai_assignee_text)
        .bind(&item.ai_due_date_text)
        .execute(&mut *tx)
        .await
        .map_err(infra)?;
    }
    sqlx::query(
        "INSERT INTO notulen_versions (id, meeting_id, kind, version, content, created_by, created_at)
         VALUES ($1, $2, 'ai', NULL, $3, NULL, $4)",
    )
    .bind(Uuid::new_v4())
    .bind(meeting_id)
    .bind(&r.ai_version_content)
    .bind(Utc::now())
    .execute(&mut *tx)
    .await
    .map_err(infra)?;
    tx.commit().await.map_err(infra)
}

/// Langkah 9: kunci absensi + rapat selesai (commit sendiri, seperti Python).
pub async fn complete_meeting(pool: &PgPool, meeting_id: Uuid) -> Result<(), PipelineError> {
    sqlx::query("UPDATE meetings SET attendance_locked = true, status = 'completed' WHERE id = $1")
        .bind(meeting_id)
        .execute(pool)
        .await
        .map_err(infra)?;
    Ok(())
}
