"""Kontrak hapus audio otomatis (Tahap 5): audio yang sudah dihapus job retensi ditandai
`audio_deleted_at` di objek rekaman, dan endpoint audio menjawab 410 berpesan jelas.
Job penghapusnya sendiri ada di worker Rust (kioku-pipeline)."""
from datetime import datetime, timezone

from app.config import settings
from app.models.recording import Recording


def _mark_audio_deleted(db_session, meeting_id):
    recording = db_session.query(Recording).filter_by(meeting_id=meeting_id).one()
    recording.audio_deleted_at = datetime(2026, 1, 31, 8, 0, tzinfo=timezone.utc)
    db_session.commit()


def test_audio_endpoint_answers_410_after_retention_delete(
    client, db_session, make_user, make_meeting, auth_headers
):
    organizer, member = make_user(), make_user()
    meeting = make_meeting(organizer, [member], with_recording=True)
    _mark_audio_deleted(db_session, meeting.id)

    for user in (organizer, member):
        response = client.get(f"/api/v1/meetings/{meeting.id}/recording/audio", headers=auth_headers(user))
        assert response.status_code == 410
        assert response.json() == {
            "detail": f"Audio rekaman dihapus otomatis setelah {settings.RECORDING_AUDIO_RETENTION_DAYS} hari. "
            "Transkrip dan notulen tetap tersedia."
        }


def test_meeting_detail_exposes_audio_deleted_at(client, db_session, make_user, make_meeting, auth_headers):
    organizer = make_user()
    meeting = make_meeting(organizer, with_recording=True)

    before = client.get(f"/api/v1/meetings/{meeting.id}", headers=auth_headers(organizer)).json()
    assert before["recording"]["audio_deleted_at"] is None

    _mark_audio_deleted(db_session, meeting.id)
    after = client.get(f"/api/v1/meetings/{meeting.id}", headers=auth_headers(organizer)).json()
    assert after["recording"]["audio_deleted_at"] == "2026-01-31T08:00:00Z"
    # Rekaman tetap ada (transkrip & notulen tetap tersedia), hanya file audionya yang hilang.
    assert after["recording"] is not None
