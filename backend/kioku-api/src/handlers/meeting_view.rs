//! Pemuat + serializer meeting yang dipakai kelompok `meetings`, `checkin`, `action_items`:
//! `MeetingDetail` (+ `_detail_for`: token check-in peserta lain disembunyikan, notulen draft
//! disembunyikan untuk non-organizer), `MeetingListItem`, `NotulenMeta`, `ActionItemResponse`.
//! Sumber: `schemas/meeting.py`, `schemas/action_item.py`, `schemas/notulen.py`,
//! `services/notulen.py` (`is_notulen_visible`, `build_notulen_meta`), `routers/meetings.py`.
//!
//! Urutan peserta & action item: Python tidak menetapkannya (relasi tanpa `order_by`); di sini
//! tetap (peserta: organizer dulu lalu urutan sisip; action item: urutan sisip).

use chrono::{DateTime, NaiveDate, Utc};
use kioku_common::pyjson::PyValue;
use sqlx::postgres::PgRow;
use sqlx::{PgExecutor, Row};
use uuid::Uuid;

use super::common::{dict, int, jsonb, opt_date, opt_s, opt_uuid, s, ts, uuid_s};
use crate::fastapi::ApiError;

#[derive(Clone, Debug)]
pub struct MeetingRow {
    pub id: Uuid,
    pub organizer_id: Uuid,
    pub title: String,
    pub scheduled_at: DateTime<Utc>,
    pub location: Option<String>,
    pub location_building: Option<String>,
    pub location_room: Option<String>,
    pub location_city: Option<String>,
    pub description: Option<String>,
    pub agenda_text: Option<String>,
    pub status: String,
    pub duration_minutes: i32,
    pub attendance_locked: bool,
    pub deleted_at: Option<DateTime<Utc>>,
    pub notulen_status: Option<String>,
    pub notulen_edited_at: Option<DateTime<Utc>>,
}

pub const MEETING_COLUMNS: &str = "m.id, m.organizer_id, m.title, m.scheduled_at, m.location, m.location_building, \
m.location_room, m.location_city, m.description, m.agenda_text, m.status::text AS status, m.duration_minutes, \
m.attendance_locked, m.deleted_at, m.notulen_status::text AS notulen_status, m.notulen_edited_at";

impl MeetingRow {
    pub fn from_row(r: &PgRow) -> Result<Self, sqlx::Error> {
        Ok(MeetingRow {
            id: r.try_get("id")?,
            organizer_id: r.try_get("organizer_id")?,
            title: r.try_get("title")?,
            scheduled_at: r.try_get("scheduled_at")?,
            location: r.try_get("location")?,
            location_building: r.try_get("location_building")?,
            location_room: r.try_get("location_room")?,
            location_city: r.try_get("location_city")?,
            description: r.try_get("description")?,
            agenda_text: r.try_get("agenda_text")?,
            status: r.try_get("status")?,
            duration_minutes: r.try_get("duration_minutes")?,
            attendance_locked: r.try_get("attendance_locked")?,
            deleted_at: r.try_get("deleted_at")?,
            notulen_status: r.try_get("notulen_status")?,
            notulen_edited_at: r.try_get("notulen_edited_at")?,
        })
    }

    /// `is_notulen_visible(meeting, user_id)`.
    pub fn notulen_visible(&self, user_id: Option<Uuid>) -> bool {
        user_id == Some(self.organizer_id) || self.notulen_status.as_deref() == Some("published")
    }

    /// Akhir rapat (`scheduled_at + duration_minutes`), batas jendela check-in.
    pub fn end(&self) -> DateTime<Utc> {
        self.scheduled_at + chrono::Duration::minutes(self.duration_minutes as i64)
    }
}

pub async fn load_meeting<'e>(db: impl PgExecutor<'e>, id: Uuid) -> Result<Option<MeetingRow>, ApiError> {
    let row = sqlx::query(&format!("SELECT {MEETING_COLUMNS} FROM meetings m WHERE m.id = $1")).bind(id).fetch_optional(db).await?;
    Ok(row.map(|r| MeetingRow::from_row(&r)).transpose()?)
}

#[derive(Clone, Debug)]
pub struct ParticipantRow {
    pub id: Uuid,
    pub user_id: Option<Uuid>,
    pub email: String,
    pub role: String,
    pub rsvp_status: String,
    pub rsvp_reason: Option<String>,
    pub user_name: Option<String>,
    pub user_email: Option<String>,
    pub attendance_status: Option<String>,
    pub token: Option<String>,
}

impl ParticipantRow {
    /// Nama tampilan: nama akun, atau bagian depan email (`email.split('@')[0]`).
    pub fn display_name(&self) -> String {
        self.user_name.clone().unwrap_or_else(|| self.email.split('@').next().unwrap_or("").to_string())
    }
}

pub async fn load_participants<'e>(db: impl PgExecutor<'e>, meeting_id: Uuid) -> Result<Vec<ParticipantRow>, ApiError> {
    let rows = sqlx::query(
        "SELECT p.id, p.user_id, p.email, p.role::text AS role, p.rsvp_status::text AS rsvp_status, p.rsvp_reason, \
         u.name AS user_name, u.email AS user_email, a.status::text AS attendance_status, \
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
            Ok(ParticipantRow {
                id: r.try_get("id")?,
                user_id: r.try_get("user_id")?,
                email: r.try_get("email")?,
                role: r.try_get("role")?,
                rsvp_status: r.try_get("rsvp_status")?,
                rsvp_reason: r.try_get("rsvp_reason")?,
                user_name: r.try_get("user_name")?,
                user_email: r.try_get("user_email")?,
                attendance_status: r.try_get("attendance_status")?,
                token: r.try_get("token")?,
            })
        })
        .collect::<Result<_, sqlx::Error>>()
        .map_err(Into::into)
}

#[derive(Clone, Debug)]
pub struct ActionItemRow {
    pub id: Uuid,
    pub meeting_id: Uuid,
    pub task: String,
    pub assignee_participant_id: Option<Uuid>,
    pub due_date: Option<NaiveDate>,
    pub status: String,
    pub ai_assignee_text: Option<String>,
    pub ai_due_date_text: Option<String>,
    /// Akun di balik peserta assignee (kalau ada).
    pub assignee_user: Option<(Uuid, String, String)>,
    pub assignee_user_id: Option<Uuid>,
}

pub const ACTION_ITEM_SELECT: &str = "SELECT ai.id, ai.meeting_id, ai.task, ai.assignee_participant_id, ai.due_date, \
ai.status::text AS status, ai.ai_assignee_text, ai.ai_due_date_text, u.id AS u_id, u.name AS u_name, u.email AS u_email \
FROM action_items ai LEFT JOIN meeting_participants p ON p.id = ai.assignee_participant_id \
LEFT JOIN users u ON u.id = p.user_id";

impl ActionItemRow {
    pub fn from_row(r: &PgRow) -> Result<Self, sqlx::Error> {
        let uid: Option<Uuid> = r.try_get("u_id")?;
        Ok(ActionItemRow {
            id: r.try_get("id")?,
            meeting_id: r.try_get("meeting_id")?,
            task: r.try_get("task")?,
            assignee_participant_id: r.try_get("assignee_participant_id")?,
            due_date: r.try_get("due_date")?,
            status: r.try_get("status")?,
            ai_assignee_text: r.try_get("ai_assignee_text")?,
            ai_due_date_text: r.try_get("ai_due_date_text")?,
            assignee_user: match uid {
                Some(id) => Some((id, r.try_get("u_name")?, r.try_get("u_email")?)),
                None => None,
            },
            assignee_user_id: uid,
        })
    }

    /// `needs_review(item)`.
    pub fn needs_review(&self) -> bool {
        self.ai_assignee_text.is_some() || self.ai_due_date_text.is_some()
    }

    fn assignee_json(&self) -> PyValue {
        match &self.assignee_user {
            Some((id, name, email)) => dict(vec![("id", uuid_s(*id)), ("name", s(name.clone())), ("email", s(email.clone()))]),
            None => PyValue::Null,
        }
    }

    /// Dict action item di `MeetingDetail.action_items` (`Optional[List[Any]]`).
    fn detail_json(&self) -> PyValue {
        dict(vec![
            ("id", uuid_s(self.id)),
            ("task", s(self.task.clone())),
            ("assignee_participant_id", opt_uuid(self.assignee_participant_id)),
            ("assignee", self.assignee_json()),
            ("due_date", opt_date(self.due_date)),
            ("status", s(self.status.clone())),
            ("ai_assignee_text", opt_s(self.ai_assignee_text.clone())),
            ("ai_due_date_text", opt_s(self.ai_due_date_text.clone())),
            ("needs_review", PyValue::Bool(self.needs_review())),
        ])
    }

    /// `ActionItemResponse` (urutan field skema; field-nya sama dengan dict detail).
    pub fn response_json(&self) -> PyValue {
        self.detail_json()
    }
}

pub async fn load_action_items<'e>(db: impl PgExecutor<'e>, meeting_id: Uuid) -> Result<Vec<ActionItemRow>, ApiError> {
    let rows = sqlx::query(&format!("{ACTION_ITEM_SELECT} WHERE ai.meeting_id = $1 ORDER BY ai.ctid")).bind(meeting_id).fetch_all(db).await?;
    rows.iter().map(ActionItemRow::from_row).collect::<Result<_, _>>().map_err(Into::into)
}

pub async fn load_action_item<'e>(db: impl PgExecutor<'e>, id: Uuid) -> Result<Option<ActionItemRow>, ApiError> {
    let row = sqlx::query(&format!("{ACTION_ITEM_SELECT} WHERE ai.id = $1")).bind(id).fetch_optional(db).await?;
    Ok(row.map(|r| ActionItemRow::from_row(&r)).transpose()?)
}

/// Versi published terakhir: (nomor versi, waktu dibuat).
pub async fn latest_published<'e>(db: impl PgExecutor<'e>, meeting_id: Uuid) -> Result<Option<(i32, DateTime<Utc>)>, ApiError> {
    let row = sqlx::query(
        "SELECT version, created_at FROM notulen_versions WHERE meeting_id = $1 AND kind = 'published' \
         AND version IS NOT NULL ORDER BY version DESC LIMIT 1",
    )
    .bind(meeting_id)
    .fetch_optional(db)
    .await?;
    Ok(match row {
        Some(r) => Some((r.try_get("version")?, r.try_get("created_at")?)),
        None => None,
    })
}

/// `NotulenMeta` (`build_notulen_meta`). `hide_review` = versi yang disamarkan untuk peserta saat draft.
pub fn notulen_meta(m: &MeetingRow, latest: Option<(i32, DateTime<Utc>)>, items: &[ActionItemRow], hide_review: bool) -> PyValue {
    let unsent = m.notulen_status.as_deref() == Some("published")
        && matches!((latest, m.notulen_edited_at), (Some((_, created)), Some(edited)) if edited > created);
    let review = if hide_review { 0 } else { items.iter().filter(|i| i.needs_review()).count() as i64 };
    dict(vec![
        ("status", opt_s(m.notulen_status.clone())),
        ("current_version", latest.map(|(v, _)| int(v as i64)).unwrap_or(PyValue::Null)),
        ("last_published_at", ts(latest.map(|(_, c)| c))),
        ("edited_at", ts(m.notulen_edited_at)),
        ("has_unsent_changes", PyValue::Bool(unsent)),
        ("needs_review_count", int(review)),
    ])
}

/// Semua yang dibutuhkan `MeetingDetail`.
pub struct MeetingFull {
    pub meeting: MeetingRow,
    pub organizer: (Uuid, String, String),
    pub participants: Vec<ParticipantRow>,
    pub recording: Option<PgRow>,
    pub transcript: Option<PgRow>,
    pub summary: Option<PgRow>,
    pub action_items: Vec<ActionItemRow>,
    pub latest: Option<(i32, DateTime<Utc>)>,
}

pub async fn load_full(db: &sqlx::PgPool, meeting: MeetingRow) -> Result<MeetingFull, ApiError> {
    let id = meeting.id;
    let org = sqlx::query("SELECT id, name, email FROM users WHERE id = $1").bind(meeting.organizer_id).fetch_one(db).await?;
    let recording = sqlx::query(
        "SELECT id, file_url, duration, size, uploaded_at, processing_status::text AS processing_status, deleted_at, audio_deleted_at \
         FROM recordings WHERE meeting_id = $1",
    )
    .bind(id)
    .fetch_optional(db)
    .await?;
    let transcript = sqlx::query("SELECT id, segments::text AS segments FROM transcripts WHERE meeting_id = $1").bind(id).fetch_optional(db).await?;
    let summary = sqlx::query("SELECT id, tldr, decisions::text AS decisions, topics::text AS topics FROM summaries WHERE meeting_id = $1")
        .bind(id)
        .fetch_optional(db)
        .await?;
    Ok(MeetingFull {
        organizer: (org.try_get("id")?, org.try_get("name")?, org.try_get("email")?),
        participants: load_participants(db, id).await?,
        recording,
        transcript,
        summary,
        action_items: load_action_items(db, id).await?,
        latest: latest_published(db, id).await?,
        meeting,
    })
}

fn participant_json(p: &ParticipantRow, show_token: bool) -> PyValue {
    dict(vec![
        ("id", uuid_s(p.id)),
        ("email", s(p.email.clone())),
        ("name", opt_s(p.user_name.clone())),
        ("role", s(p.role.clone())),
        ("attendance_status", s(p.attendance_status.clone().unwrap_or_else(|| "pending".into()))),
        ("rsvp_status", s(p.rsvp_status.clone())),
        ("rsvp_reason", opt_s(p.rsvp_reason.clone())),
        ("checkin_token", if show_token { opt_s(p.token.clone()) } else { PyValue::Null }),
    ])
}

/// Rekaman yang tidak di-soft-delete: (`RecordingResponse`, processing_status).
fn live_recording(r: &Option<PgRow>) -> Result<Option<(PyValue, String)>, ApiError> {
    let Some(r) = r else { return Ok(None) };
    if r.try_get::<Option<DateTime<Utc>>, _>("deleted_at")?.is_some() {
        return Ok(None);
    }
    let status: String = r.try_get("processing_status")?;
    let duration: Option<f64> = r.try_get("duration")?;
    let json = dict(vec![
        ("id", uuid_s(r.try_get("id")?)),
        ("file_url", s(r.try_get::<String, _>("file_url")?)),
        ("duration", duration.map(PyValue::Float).unwrap_or(PyValue::Null)),
        ("size", int(r.try_get::<i64, _>("size")?)),
        ("uploaded_at", ts(Some(r.try_get("uploaded_at")?))),
        ("processing_status", s(status.clone())),
        ("audio_deleted_at", ts(r.try_get("audio_deleted_at")?)),
    ]);
    Ok(Some((json, status)))
}

/// `_detail_for(meeting, viewer)`: `MeetingDetail` dengan aturan sembunyi token & draft.
pub fn detail_json(f: &MeetingFull, viewer: Uuid) -> Result<PyValue, ApiError> {
    let m = &f.meeting;
    let is_organizer = m.organizer_id == viewer;
    let visible = m.notulen_visible(Some(viewer));
    let participants =
        f.participants.iter().map(|p| participant_json(p, is_organizer || p.user_id == Some(viewer))).collect::<Vec<_>>();
    let recording = live_recording(&f.recording)?;
    let transcript = match (&f.transcript, visible) {
        (Some(t), true) => dict(vec![("id", uuid_s(t.try_get("id")?)), ("segments", jsonb(t.try_get("segments")?)?)]),
        _ => PyValue::Null,
    };
    let summary = match (&f.summary, visible) {
        (Some(sm), true) => dict(vec![
            ("id", uuid_s(sm.try_get("id")?)),
            ("tldr", s(sm.try_get::<String, _>("tldr")?)),
            ("decisions", jsonb(sm.try_get("decisions")?)?),
            ("topics", jsonb(sm.try_get("topics")?)?),
        ]),
        _ => PyValue::Null,
    };
    let items = if visible { f.action_items.iter().map(ActionItemRow::detail_json).collect() } else { vec![] };
    let (org_id, org_name, org_email) = &f.organizer;
    Ok(dict(vec![
        ("id", uuid_s(m.id)),
        ("title", s(m.title.clone())),
        ("scheduled_at", ts(Some(m.scheduled_at))),
        ("location", opt_s(m.location.clone())),
        ("location_building", opt_s(m.location_building.clone())),
        ("location_room", opt_s(m.location_room.clone())),
        ("location_city", opt_s(m.location_city.clone())),
        ("description", opt_s(m.description.clone())),
        ("agenda_text", opt_s(m.agenda_text.clone())),
        ("status", s(m.status.clone())),
        ("duration_minutes", int(m.duration_minutes as i64)),
        ("attendance_locked", PyValue::Bool(m.attendance_locked)),
        ("organizer", dict(vec![("id", uuid_s(*org_id)), ("name", s(org_name.clone())), ("email", s(org_email.clone()))])),
        ("participants", PyValue::List(participants)),
        ("recording", recording.as_ref().map(|(j, _)| j.clone()).unwrap_or(PyValue::Null)),
        ("processing_status", recording.map(|(_, st)| s(st)).unwrap_or(PyValue::Null)),
        ("transcript", transcript),
        ("summary", summary),
        ("action_items", PyValue::List(items)),
        ("notulen", notulen_meta(m, f.latest, &f.action_items, !visible)),
    ]))
}

/// `MeetingDeletedNotice`.
pub fn deleted_notice(id: Uuid) -> PyValue {
    dict(vec![("id", uuid_s(id)), ("deleted", PyValue::Bool(true)), ("message", s("Meeting ini telah dihapus oleh admin."))])
}

/// `MeetingListItem` untuk sekumpulan meeting (satu query agregat untuk hitungan & rekaman).
pub async fn list_items(db: &sqlx::PgPool, meetings: &[MeetingRow]) -> Result<Vec<PyValue>, ApiError> {
    let ids: Vec<Uuid> = meetings.iter().map(|m| m.id).collect();
    let rows = sqlx::query(
        "SELECT m.id, \
           (SELECT count(*) FROM meeting_participants p WHERE p.meeting_id = m.id) AS participant_count, \
           (SELECT count(*) FROM meeting_participants p JOIN attendances a ON a.participant_id = p.id \
              WHERE p.meeting_id = m.id AND a.status = 'hadir') AS attendance_count, \
           r.processing_status::text AS processing_status, (r.id IS NOT NULL AND r.deleted_at IS NULL) AS has_recording \
         FROM meetings m LEFT JOIN recordings r ON r.meeting_id = m.id WHERE m.id = ANY($1)",
    )
    .bind(&ids)
    .fetch_all(db)
    .await?;
    let mut extra = std::collections::HashMap::new();
    for r in &rows {
        let id: Uuid = r.try_get("id")?;
        let has: bool = r.try_get("has_recording")?;
        let ps: Option<String> = r.try_get("processing_status")?;
        extra.insert(id, (r.try_get::<i64, _>("participant_count")?, r.try_get::<i64, _>("attendance_count")?, has, if has { ps } else { None }));
    }
    meetings
        .iter()
        .map(|m| {
            let (pc, ac, has, ps) = extra.get(&m.id).cloned().ok_or_else(|| ApiError::internal("meeting hilang saat list"))?;
            Ok(dict(vec![
                ("id", uuid_s(m.id)),
                ("title", s(m.title.clone())),
                ("scheduled_at", ts(Some(m.scheduled_at))),
                ("location", opt_s(m.location.clone())),
                ("status", s(m.status.clone())),
                ("participant_count", int(pc)),
                ("attendance_count", int(ac)),
                ("has_recording", PyValue::Bool(has)),
                ("processing_status", opt_s(ps)),
                ("deleted_at", ts(m.deleted_at)),
                ("notulen_status", opt_s(m.notulen_status.clone())),
            ]))
        })
        .collect()
}
