//! Titik sambung sync Google Calendar untuk kelompok `meetings`: pengganti
//! `sync_meeting_calendar_task.delay` / `delete_meeting_calendar_events_task.delay` di
//! `services/meeting.py`. Semuanya no-op bila sync dimatikan (`ApiState.calendar` kosong),
//! sama dengan task Celery Python. Sync berjalan di latar setelah commit dan tidak pernah
//! menggagalkan request.

use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use crate::fastapi::ApiError;
use crate::state::ApiState;

/// Event Google milik peserta yang akan dihapus: (user_id, google_event_id).
pub type EventRef = (Uuid, String);

/// Ambil event Calendar peserta-peserta ini SEBELUM barisnya dihapus (cascade ikut menghapus
/// `calendar_sync_events`, lalu google_event_id tidak bisa diambil lagi).
pub async fn snapshot_events(
    tx: &mut Transaction<'_, Postgres>,
    participant_ids: &[Uuid],
    st: &ApiState,
) -> Result<Vec<EventRef>, ApiError> {
    if st.calendar.is_none() || participant_ids.is_empty() {
        return Ok(vec![]);
    }
    let rows = sqlx::query(
        "SELECT p.user_id, e.google_event_id FROM calendar_sync_events e \
         JOIN meeting_participants p ON p.id = e.meeting_participant_id \
         WHERE p.id = ANY($1) AND p.user_id IS NOT NULL ORDER BY p.ctid",
    )
    .bind(participant_ids)
    .fetch_all(&mut **tx)
    .await?;
    rows.iter().map(|r| Ok((r.try_get("user_id")?, r.try_get("google_event_id")?))).collect()
}

/// Sync event semua peserta yang terhubung (dipanggil setelah create/update commit).
pub fn after_upsert(st: &ApiState, meeting_id: Uuid) {
    if let Some(cal) = st.calendar.clone() {
        tokio::spawn(async move { cal.sync_meeting(meeting_id).await });
    }
}

/// Hapus event yang di-snapshot sebelum peserta/meeting dihapus.
pub fn after_delete(st: &ApiState, meeting_id: Uuid, events: Vec<EventRef>) {
    if events.is_empty() {
        return;
    }
    if let Some(cal) = st.calendar.clone() {
        tokio::spawn(async move { cal.delete_events(meeting_id, events).await });
    }
}
