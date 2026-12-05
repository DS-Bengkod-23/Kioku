//! Isi PDF notulen dari DB (`generate_notulen_pdf` + `version_label`) dan pengiriman email notulen
//! di latar (pengganti `send_notulen_task` Celery, keputusan Tahap 6: tanpa antrean; kiriman yang
//! sedang berjalan hilang kalau gateway restart, sama seperti task Celery yang tidak di-retry).

use std::sync::Arc;

use chrono::{DateTime, Utc};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use super::meeting_view::{latest_published, load_action_items, load_meeting, MeetingRow};
use crate::fastapi::ApiError;
use crate::infra::mail::Mailer;
use crate::pdf::notulen::{render, NotulenPdfInput, PdfActionItem, PdfParticipant};
use crate::pdf::PdfAssets;
use crate::state::ApiState;

/// Peserta untuk tabel PDF dan daftar penerima email.
struct Participant {
    id: Uuid,
    email: String,
    pdf: PdfParticipant,
    token: Option<String>,
}

/// Urutan sama dengan `load_participants` (organizer dulu, lalu urutan sisip).
async fn participants(db: &PgPool, meeting_id: Uuid) -> Result<Vec<Participant>, ApiError> {
    let rows = sqlx::query(
        "SELECT p.id, p.email, COALESCE(u.name, p.email) AS name, u.job_title, u.department, \
         a.status::text AS attendance, \
         (SELECT i.token FROM invitations i WHERE i.participant_id = p.id LIMIT 1) AS token \
         FROM meeting_participants p LEFT JOIN users u ON u.id = p.user_id \
         LEFT JOIN attendances a ON a.participant_id = p.id \
         WHERE p.meeting_id = $1 ORDER BY (p.role = 'organizer') DESC, p.ctid",
    )
    .bind(meeting_id)
    .fetch_all(db)
    .await?;
    rows.iter()
        .map(|r| {
            Ok(Participant {
                id: r.try_get("id")?,
                email: r.try_get("email")?,
                token: r.try_get("token")?,
                pdf: PdfParticipant {
                    name: r.try_get("name")?,
                    job_title: r.try_get("job_title")?,
                    department: r.try_get("department")?,
                    attendance: r.try_get("attendance")?,
                },
            })
        })
        .collect::<Result<_, sqlx::Error>>()
        .map_err(Into::into)
}

/// `notulen_service.version_label(meeting)`.
pub(crate) fn version_label(m: &MeetingRow, latest: Option<(i32, DateTime<Utc>)>) -> String {
    match (m.notulen_status.as_deref(), latest) {
        (Some("draft"), _) => "DRAFT — belum dipublikasikan".to_string(),
        (Some("published"), Some((v, created))) => {
            let mut label = format!("Versi {v}");
            if let Some(edited) = m.notulen_edited_at.filter(|e| *e > created) {
                label.push_str(&format!(" · diperbarui {}", kioku_common::mail::to_wib(edited).format("%d/%m/%Y")));
            }
            label
        }
        _ => String::new(),
    }
}

fn str_list(raw: Option<String>) -> Result<Vec<String>, ApiError> {
    let v: serde_json::Value = serde_json::from_str(raw.as_deref().unwrap_or("[]")).map_err(|e| ApiError::internal(format!("jsonb: {e}")))?;
    Ok(v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default())
}

/// Input PDF untuk meeting ini; `None` kalau meeting atau ringkasannya tidak ada. `viewer` = id
/// peserta portal check-in: action item disaring ke milik peserta itu saja.
pub(crate) async fn build_input(
    db: &PgPool,
    org_name: &str,
    meeting_id: Uuid,
    viewer: Option<Uuid>,
) -> Result<Option<(NotulenPdfInput, MeetingRow)>, ApiError> {
    let Some(m) = load_meeting(db, meeting_id).await? else { return Ok(None) };
    let Some(sum) = sqlx::query("SELECT tldr, decisions::text AS decisions, topics::text AS topics FROM summaries WHERE meeting_id = $1")
        .bind(meeting_id)
        .fetch_optional(db)
        .await?
    else {
        return Ok(None);
    };
    let organizer_name: Option<String> =
        sqlx::query_scalar("SELECT name FROM users WHERE id = $1").bind(m.organizer_id).fetch_optional(db).await?;
    let latest = latest_published(db, meeting_id).await?;
    let items = load_action_items(db, meeting_id).await?;
    let input = NotulenPdfInput {
        title: m.title.clone(),
        scheduled_at: m.scheduled_at,
        duration_minutes: m.duration_minutes as i64,
        location: m.location.clone(),
        location_building: m.location_building.clone(),
        location_room: m.location_room.clone(),
        location_city: m.location_city.clone(),
        org_name: org_name.to_string(),
        organizer_name: organizer_name.unwrap_or_else(|| "Organizer".to_string()),
        participants: participants(db, meeting_id).await?.into_iter().map(|p| p.pdf).collect(),
        tldr: sum.try_get("tldr")?,
        topics: str_list(sum.try_get("topics")?)?,
        decisions: str_list(sum.try_get("decisions")?)?,
        action_items: items
            .into_iter()
            .filter(|i| viewer.is_none() || i.assignee_participant_id == viewer)
            .map(|i| PdfActionItem { task: i.task, assignee_name: i.assignee_user.map(|(_, name, _)| name), due_date: i.due_date })
            .collect(),
        version_label: version_label(&m, latest),
    };
    Ok(Some((input, m)))
}

/// PDF di thread blocking (render = CPU murni).
pub(crate) async fn render_pdf(assets: Arc<PdfAssets>, input: NotulenPdfInput) -> Result<Vec<u8>, ApiError> {
    tokio::task::spawn_blocking(move || render(&assets, &input))
        .await
        .map_err(|e| ApiError::internal(format!("render PDF: {e}")))?
        .map_err(|e| ApiError::internal(format!("render PDF: {e:#}")))
}

/// `send_notulen_task.delay(meeting_id, version)`: jalan di latar setelah commit publish/kirim ulang.
pub(crate) fn spawn_send(st: &ApiState, meeting_id: Uuid, version: i32) {
    let (Some(mailer), Some(assets)) = (st.mailer.clone(), st.pdf.clone()) else {
        tracing::error!("kirim notulen {meeting_id}: mailer/aset PDF tidak tersedia");
        return;
    };
    let (db, org_name) = (st.db.clone(), st.cfg.org_name.clone());
    tokio::spawn(async move {
        if let Err(e) = send(&db, &mailer, assets, &org_name, meeting_id, version).await {
            tracing::error!("kirim notulen {meeting_id} v{version} gagal: {e:?}");
        }
    });
}

async fn send(db: &PgPool, mailer: &Mailer, assets: Arc<PdfAssets>, org_name: &str, meeting_id: Uuid, version: i32) -> Result<(), ApiError> {
    let Some((input, m)) = build_input(db, org_name, meeting_id, None).await? else {
        tracing::error!("send_notulen: meeting {meeting_id} atau notulennya tidak ditemukan");
        return Ok(());
    };
    let pdf = render_pdf(assets, input).await?;
    let mut logs = Vec::new();
    for p in participants(db, meeting_id).await? {
        let Some(token) = p.token.as_deref().filter(|t| !t.is_empty()) else { continue };
        let name = p.pdf.name.clone();
        let res = mailer.send_notulen(&p.email, &name, &m.title, m.scheduled_at, token, pdf.clone(), meeting_id, p.id, version).await;
        if let Err(e) = &res {
            tracing::error!("Failed to send notulen email to {}: {e:#}", p.email);
        }
        logs.push((p.email, if res.is_ok() { "sent" } else { "failed" }, Utc::now()));
    }
    // Semua log dalam satu commit di akhir, seperti `db.commit()` setelah loop di Python.
    let mut tx = db.begin().await?;
    for (recipient, status, at) in logs {
        sqlx::query(
            "INSERT INTO email_logs (id, recipient, type, meeting_id, sent_at, status) \
             VALUES ($1, $2, 'distribution', $3, $4, $5::emailstatus)",
        )
        .bind(Uuid::new_v4())
        .bind(recipient)
        .bind(meeting_id)
        .bind(at)
        .bind(status)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}
