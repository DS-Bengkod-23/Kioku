"""Helper test paritas gateway (dipakai test_gateway.py)."""
from datetime import datetime, timedelta, timezone

import httpx

from app.models.meeting import Meeting
from app.models.participant import MeetingParticipant, ParticipantRole
from app.models.user import User

# Header yang memang boleh beda: waktu, nama server, dan header per-sambungan.
IGNORED_HEADERS = {"date", "server", "connection", "keep-alive", "transfer-encoding"}


def make_meeting(db, user: User) -> Meeting:
    meeting = Meeting(
        organizer_id=user.id, title="Rapat Paritas Gateway", scheduled_at=datetime.now(timezone.utc) - timedelta(hours=1)
    )
    db.add(meeting)
    db.flush()
    db.add(MeetingParticipant(meeting_id=meeting.id, user_id=user.id, email=user.email, role=ParticipantRole.organizer))
    db.commit()
    return meeting


def snapshot(resp: httpx.Response) -> dict:
    headers = sorted(
        (k.decode("latin-1").lower(), v.decode("latin-1"))
        for k, v in resp.headers.raw
        if k.decode("latin-1").lower() not in IGNORED_HEADERS
    )
    return {"status": resp.status_code, "headers": headers, "body": resp.content}


def assert_same(reference: httpx.Response, other: httpx.Response) -> None:
    assert snapshot(other) == snapshot(reference)


def send_raw_target(client: httpx.Client, method: str, target: str, **kwargs) -> httpx.Response:
    """Kirim request-target persis (mis. berisi `..`), tanpa dinormalisasi httpx."""
    request = client.build_request(method, "/", **kwargs)
    request.extensions["target"] = target.encode()
    return client.send(request)
