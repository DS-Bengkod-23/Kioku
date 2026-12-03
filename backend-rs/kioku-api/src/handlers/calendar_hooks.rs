//! Titik sambung sync Google Calendar untuk kelompok `meetings` (diisi Task 6). Semua fungsi
//! menjadi no-op bila sync dimatikan (`ApiState.calendar` kosong), sama dengan task Celery Python.

use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::fastapi::ApiError;
use crate::state::ApiState;

/// Event Google milik peserta yang akan dihapus: (user_id, google_event_id).
pub type EventRef = (Uuid, String);

/// Ambil event Calendar peserta-peserta ini SEBELUM barisnya dihapus (cascade menghapus
/// `calendar_sync_events`), seperti `delete_meeting`/`update_meeting` di Python.
pub async fn snapshot_events(
    _tx: &mut Transaction<'_, Postgres>,
    _participant_ids: &[Uuid],
    _st: &ApiState,
) -> Result<Vec<EventRef>, ApiError> {
    Ok(vec![])
}

/// `sync_meeting_calendar_task.delay(meeting_id)` setelah commit.
pub fn after_upsert(_st: &ApiState, _meeting_id: Uuid) {}

/// `delete_meeting_calendar_events_task.delay(events)` setelah commit.
pub fn after_delete(_st: &ApiState, _events: Vec<EventRef>) {}
