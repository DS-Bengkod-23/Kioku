"""Job pengingat action item: sekali kirim per item, `reminder_sent_at` sebagai penjaga,
gagal kirim dicoba lagi besok, dan saklar REMINDER_ENGINE (rewrite Rust Tahap 4)."""
from datetime import datetime, timedelta, timezone

import pytest

from app.config import settings
from app.models.action_item import ActionItem, ActionItemSource, ActionItemStatus
from app.models.meeting import NotulenStatus
from app.models.participant import MeetingParticipant, ParticipantRole
from app.tasks import action_item_reminders


@pytest.fixture
def scenario(db_session, make_user, make_meeting):
    organizer, member = make_user(), make_user()
    meeting = make_meeting(organizer, [member], notulen_status=NotulenStatus.published)
    member_p = next(p for p in meeting.participants if p.user_id == member.id)

    outsider = MeetingParticipant(
        meeting_id=meeting.id, user_id=None, email="tamu@luar.test", role=ParticipantRole.peserta
    )
    db_session.add(outsider)
    db_session.flush()

    today = datetime.now(timezone.utc).date()
    tomorrow = today + timedelta(days=1)

    def item(task, assignee, due=tomorrow, status=ActionItemStatus.open, sent=None):
        db_session.add(
            ActionItem(
                meeting_id=meeting.id,
                task=task,
                assignee_participant_id=assignee.id if assignee else None,
                due_date=due,
                status=status,
                source=ActionItemSource.manual,
                reminder_sent_at=sent,
            )
        )

    item("kirim-member", member_p)
    item("kirim-tamu", outsider)
    item("lusa", member_p, due=tomorrow + timedelta(days=1))
    item("sudah-selesai", member_p, status=ActionItemStatus.done)
    item("sudah-diingatkan", member_p, sent=datetime.now(timezone.utc) - timedelta(hours=1))
    item("tanpa-assignee", None)
    db_session.commit()
    return member, member_p


def _capture(monkeypatch, fail=False):
    sent = []

    def fake(**kw):
        if fail:
            raise OSError("SMTP mati")
        sent.append(kw)

    monkeypatch.setattr(action_item_reminders, "send_action_item_reminder_email", fake)
    return sent


def _reminded(db_session):
    db_session.expire_all()
    return {
        i.task for i in db_session.query(ActionItem).all() if i.reminder_sent_at is not None
    }


def test_sends_once_per_due_item(db_session, scenario, monkeypatch):
    member, member_p = scenario
    sent = _capture(monkeypatch)

    action_item_reminders.send_action_item_reminders_task()

    by_task = {kw["task"]: kw for kw in sent}
    assert set(by_task) == {"kirim-member", "kirim-tamu"}
    assert by_task["kirim-member"]["recipient_email"] == member.email
    assert by_task["kirim-member"]["recipient_name"] == member.name
    assert by_task["kirim-member"]["action_url"] == (
        f"{settings.APP_BASE_URL}/check-in/{member_p.invitation.token}"
    )
    # Peserta tanpa akun dan tanpa undangan: nama = email, tautan ke halaman action item.
    assert by_task["kirim-tamu"]["recipient_name"] == "tamu@luar.test"
    assert by_task["kirim-tamu"]["action_url"] == f"{settings.APP_BASE_URL}/action-items"
    assert _reminded(db_session) == {"kirim-member", "kirim-tamu", "sudah-diingatkan"}

    sent.clear()
    action_item_reminders.send_action_item_reminders_task()
    assert sent == []


def test_failed_send_is_retried_next_run(db_session, scenario, monkeypatch):
    _capture(monkeypatch, fail=True)

    action_item_reminders.send_action_item_reminders_task()

    assert _reminded(db_session) == {"sudah-diingatkan"}


def test_noop_when_rust_engine_owns_reminders(db_session, scenario, monkeypatch):
    monkeypatch.setattr(settings, "REMINDER_ENGINE", "rust")
    sent = _capture(monkeypatch)

    action_item_reminders.send_action_item_reminders_task()

    assert sent == []
    assert _reminded(db_session) == {"sudah-diingatkan"}
