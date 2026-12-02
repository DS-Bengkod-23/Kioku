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

#[derive(Debug, Clone)]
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

/// Semua penulisan kunci & hasil percobaan memakai `AND pipeline_attempts = <percobaan ini>`
/// (fencing): kalau kunci sempat habis dan rekaman diambil percobaan lain, percobaan
/// lama yang basi tidak bisa lagi menimpa kunci atau status milik percobaan baru.
const OWNED: &str = "id = $1 AND pipeline_attempts = $2";

/// Perpanjang kunci selama percobaan berjalan. `pipeline_locked_until IS NOT NULL`: UPDATE
/// heartbeat yang terlambat tiba setelah hasil dicatat (kunci sudah dilepas) tidak
/// mengunci ulang rekamannya.
pub async fn extend_lease(pool: &PgPool, job: &Job, lease_seconds: i64) -> Result<(), PipelineError> {
    sqlx::query(&format!(
        "UPDATE recordings SET pipeline_locked_until = now() + make_interval(secs => $3)
          WHERE {OWNED} AND pipeline_locked_until IS NOT NULL"
    ))
        .bind(job.recording_id)
        .bind(job.attempt)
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
pub async fn schedule_retry(pool: &PgPool, job: &Job, delay_secs: u64) -> Result<(), PipelineError> {
    sqlx::query(&format!(
        "UPDATE recordings SET pipeline_next_attempt_at = now() + make_interval(secs => $3),
                               pipeline_locked_until = NULL
          WHERE {OWNED}"
    ))
    .bind(job.recording_id)
    .bind(job.attempt)
    .bind(delay_secs as f64)
    .execute(pool)
    .await
    .map_err(infra)?;
    Ok(())
}

/// `_mark_failed` + lepas kunci.
pub async fn mark_failed(pool: &PgPool, job: &Job, message: &str) -> Result<(), PipelineError> {
    sqlx::query(&format!(
        "UPDATE recordings SET processing_status = 'failed', error_message = $3,
                               pipeline_locked_until = NULL, pipeline_next_attempt_at = NULL
          WHERE {OWNED}"
    ))
    .bind(job.recording_id)
    .bind(job.attempt)
    .bind(message)
    .execute(pool)
    .await
    .map_err(infra)?;
    Ok(())
}

pub async fn release(pool: &PgPool, job: &Job) -> Result<(), PipelineError> {
    sqlx::query(&format!("UPDATE recordings SET pipeline_locked_until = NULL WHERE {OWNED}"))
        .bind(job.recording_id)
        .bind(job.attempt)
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
    // save_ai_results: notulen jadi draft yang belum disunting organizer.
    sqlx::query("UPDATE meetings SET notulen_status = 'draft', notulen_edited_at = NULL WHERE id = $1")
        .bind(meeting_id)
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

/// Test yang butuh Postgres (skema dari Alembic). Dijalankan dengan
/// `cargo test -- --include-ignored` dan TEST_DATABASE_URL ke database `*_parity`.
#[cfg(test)]
mod tests {
    use super::*;
    use chrono::DateTime;

    async fn test_pool() -> PgPool {
        let url = std::env::var("TEST_DATABASE_URL").expect("TEST_DATABASE_URL belum diset");
        assert!(url.rsplit('/').next().unwrap_or_default().ends_with("_parity"), "hanya boleh database *_parity");
        PgPool::connect(&url).await.unwrap()
    }

    /// Rekaman yang sedang dipegang percobaan ke-`attempt` (kuncinya masih berlaku).
    async fn held_recording(pool: &PgPool, attempt: i32) -> Job {
        let (user, meeting, rec) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        sqlx::query("INSERT INTO users (id, email, name, created_at) VALUES ($1, $2, 'Uji Lease', now())")
            .bind(user)
            .bind(format!("lease-{user}@kioku.test"))
            .execute(pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO meetings (id, organizer_id, title, scheduled_at, status, created_at)
             VALUES ($1, $2, 'Uji Lease', now(), 'scheduled', now())",
        )
        .bind(meeting)
        .bind(user)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO recordings (id, meeting_id, file_url, size, uploaded_at, processing_status,
                                     pipeline_attempts, pipeline_locked_until)
             VALUES ($1, $2, 'uji-lease.wav', 1, now(), 'transcribing', $3, now() + interval '300 seconds')",
        )
        .bind(rec)
        .bind(meeting)
        .bind(attempt)
        .execute(pool)
        .await
        .unwrap();
        Job { recording_id: rec, meeting_id: meeting, file_url: "uji-lease.wav".into(), attempt }
    }

    async fn cleanup(pool: &PgPool, job: &Job) {
        sqlx::query("DELETE FROM recordings WHERE id = $1").bind(job.recording_id).execute(pool).await.unwrap();
        let organizer: Uuid = sqlx::query_scalar("DELETE FROM meetings WHERE id = $1 RETURNING organizer_id")
            .bind(job.meeting_id)
            .fetch_one(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM users WHERE id = $1").bind(organizer).execute(pool).await.unwrap();
    }

    type LeaseState = (String, Option<String>, Option<DateTime<Utc>>, Option<DateTime<Utc>>);

    async fn lease_state(pool: &PgPool, job: &Job) -> LeaseState {
        let r = sqlx::query(
            "SELECT processing_status::text AS status, error_message, pipeline_locked_until, pipeline_next_attempt_at
               FROM recordings WHERE id = $1",
        )
        .bind(job.recording_id)
        .fetch_one(pool)
        .await
        .unwrap();
        (r.get("status"), r.get("error_message"), r.get("pipeline_locked_until"), r.get("pipeline_next_attempt_at"))
    }

    #[tokio::test]
    #[ignore = "butuh Postgres: TEST_DATABASE_URL"]
    async fn stale_attempt_cannot_touch_a_newer_claim() {
        let pool = test_pool().await;
        let stale = held_recording(&pool, 1).await;
        // kunci percobaan 1 sempat habis dan percobaan 2 mengambil alih rekamannya
        sqlx::query("UPDATE recordings SET pipeline_attempts = 2 WHERE id = $1")
            .bind(stale.recording_id)
            .execute(&pool)
            .await
            .unwrap();
        let before = lease_state(&pool, &stale).await;

        extend_lease(&pool, &stale, 3600).await.unwrap();
        release(&pool, &stale).await.unwrap();
        schedule_retry(&pool, &stale, 60).await.unwrap();
        mark_failed(&pool, &stale, "percobaan basi").await.unwrap();

        let after = lease_state(&pool, &stale).await;
        cleanup(&pool, &stale).await;
        assert_eq!(after, before);
    }

    #[tokio::test]
    #[ignore = "butuh Postgres: TEST_DATABASE_URL"]
    async fn late_heartbeat_does_not_relock_after_outcome() {
        let pool = test_pool().await;
        let (retry, done, failed) = (held_recording(&pool, 1).await, held_recording(&pool, 1).await, held_recording(&pool, 1).await);
        schedule_retry(&pool, &retry, 60).await.unwrap();
        release(&pool, &done).await.unwrap();
        mark_failed(&pool, &failed, "gagal").await.unwrap();

        // UPDATE heartbeat yang sudah terkirim sebelum di-abort, tiba setelah hasil dicatat
        let mut locked = Vec::new();
        for job in [&retry, &done, &failed] {
            extend_lease(&pool, job, 300).await.unwrap();
            locked.push(lease_state(&pool, job).await.2);
            cleanup(&pool, job).await;
        }
        assert_eq!(locked, vec![None, None, None]);
    }
}
