"""Harness paritas Tahap 4 (meeting, check-in, action item): seed meeting, snapshot DB/Mailhog,
normalisasi. Dipakai bersama `parity/auth/helpers.py` (seed user, kirim request, normalisasi dasar).

Nama modul sengaja bukan `helpers` supaya tidak bentrok dengan `parity/auth/helpers.py` bila kedua
folder dijalankan dalam satu sesi pytest.
"""
import email
import email.header
import io
import json
import re
import time
from datetime import date, datetime, timedelta, timezone

import importlib.util
import sys

import httpx
from sqlalchemy import text

# helpers Tahap 3 dimuat dengan nama lain (lihat docstring).
if "auth_helpers" not in sys.modules:
    _spec = importlib.util.spec_from_file_location("auth_helpers", "/app/parity/auth/helpers.py")
    sys.modules["auth_helpers"] = importlib.util.module_from_spec(_spec)
    _spec.loader.exec_module(sys.modules["auth_helpers"])

from auth_helpers import SEED_TIME, U, Norm as BaseNorm, Req, next_ip, response_snapshot, seed, send, sid, truncate_all  # noqa: E402

MAILHOG = "http://mailhog:8025"
MOCK = "http://mock-gemini:8090"
TOKEN_RE = re.compile(r"^[A-Za-z0-9_-]{43}$")
TOKEN_IN_RE = re.compile(r"(?<=/check-in/)[A-Za-z0-9_-]{43}")
VERIFY_LINK_RE = re.compile(r"(?<=/verify-email/)[A-Za-z0-9_.-]+")
TS_RE = re.compile(r"^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(\.\d{6})?Z$")
# Waktu yang dibuat "sekarang" (oleh seed relatif atau oleh engine) wajar beda antar-run; waktu yang
# jauh dari sekarang (dari request/seed tetap) harus sama persis.
FRESH = timedelta(days=3)
# Jadwal seed default: tetap (bukan relatif), jauh dari sekarang supaya dibandingkan persis.
FIXED_START = datetime(2027, 1, 4, 2, 0, tzinfo=timezone.utc)


def now() -> datetime:
    return datetime.now(timezone.utc)


def ts_norm(v: datetime | None):
    if v is None:
        return None
    if v.tzinfo is None:
        v = v.replace(tzinfo=timezone.utc)
    return "<ts:fresh>" if abs(v - now()) < FRESH else v.isoformat()


class Norm(BaseNorm):
    def __init__(self, seeds):
        super().__init__(seeds)
        self.tokens: dict[str, str] = {}

    def tok(self, v: str) -> str:
        return self.tokens.setdefault(v, f"<tok:{len(self.tokens) + 1}>")

    def value(self, v):
        if isinstance(v, str):
            if TOKEN_RE.match(v):
                return self.tok(v)
            if TS_RE.match(v):
                return ts_norm(datetime.fromisoformat(v.replace("Z", "+00:00")))
            if "/check-in/" in v:
                v = TOKEN_IN_RE.sub(lambda m: self.tok(m.group(0)), v)
            if "/verify-email/" in v:
                # JWT verifikasi: `exp` beda antar-run; isinya dibandingkan lewat respons/DB, bukan teks tautan
                v = VERIFY_LINK_RE.sub("<jwt>", v)
        return super().value(v)


def canon(v):
    """Urutkan daftar yang urutannya tidak ditetapkan Python (relasi tanpa order_by)."""
    if isinstance(v, dict):
        out = {k: canon(x) for k, x in v.items()}
        if isinstance(out.get("participants"), list):
            out["participants"].sort(key=lambda p: (p.get("role") != "organizer", p.get("email", "")))
        for key in ("action_items", "items"):
            if isinstance(out.get(key), list) and all(isinstance(i, dict) and "task" in i for i in out[key]):
                out[key].sort(key=lambda i: (i["task"], str(i.get("due_date"))))
        return out
    if isinstance(v, list):
        return [canon(x) for x in v]
    return v


class CanonResponse:
    """Respons httpx dengan body JSON yang daftar-daftarnya sudah diurutkan (`canon`)."""

    def __init__(self, resp: httpx.Response):
        self._r = resp
        self.status_code = resp.status_code
        self.headers = resp.headers
        self.content = resp.content
        if resp.content and resp.headers.get("content-type", "").startswith("application/json"):
            try:
                self.content = json.dumps(canon(json.loads(resp.content)), ensure_ascii=False, separators=(",", ":")).encode()
            except ValueError:
                pass


# ---- seed -------------------------------------------------------------------------------------


def add_meeting(db, key: str, organizer: U, members=(), *, outsiders=(), title="Rapat Mingguan", start=None,
                duration=60, status="scheduled", locked=False, notulen=None, location="Ruang 1", deleted=False,
                tokens=True):
    """Meeting + peserta (+ undangan bertoken tetap `tok-<meeting>-<peserta>` untuk peserta)."""
    start = start or FIXED_START
    db.execute(text(
        "INSERT INTO meetings (id, organizer_id, title, scheduled_at, location, status, created_at, duration_minutes,"
        " attendance_locked, notulen_status, deleted_at) VALUES (:id, :org, :t, :at, :loc, CAST(:st AS meetingstatus),"
        " :ca, :dur, :lk, CAST(:ns AS notulenstatus), :del)"
    ), dict(id=sid(key), org=organizer.id, t=title, at=start, loc=location, st=status, ca=SEED_TIME, dur=duration,
            lk=locked, ns=notulen, **{"del": SEED_TIME if deleted else None}))
    add_participant(db, key, "organizer", organizer.mail, organizer.id, role="organizer", token=False)
    for m in members:
        add_participant(db, key, m.key, m.mail, m.id, token=tokens)
    for mail in outsiders:
        add_participant(db, key, mail, mail, None, token=tokens)


def add_participant(db, meeting_key, pkey, mail, user_id, *, role="peserta", token=True, rsvp="pending"):
    pid = sid(f"{meeting_key}:{pkey}")
    db.execute(text(
        "INSERT INTO meeting_participants (id, meeting_id, user_id, email, role, rsvp_status) VALUES"
        " (:id, :m, :u, :e, CAST(:r AS participantrole), CAST(:rs AS rsvpstatus))"
    ), dict(id=pid, m=sid(meeting_key), u=user_id, e=mail, r=role, rs=rsvp))
    if token:
        db.execute(text(
            "INSERT INTO invitations (id, participant_id, token, expires_at) VALUES (:id, :p, :t, :x)"
        ), dict(id=sid(f"inv:{meeting_key}:{pkey}"), p=pid, t=f"tok-{meeting_key}-{pkey}", x=SEED_TIME))
    return pid


def pid(meeting_key: str, pkey: str):
    return sid(f"{meeting_key}:{pkey}")


def add_attendance(db, meeting_key, pkey, status="hadir", method="link"):
    db.execute(text(
        "INSERT INTO attendances (id, participant_id, status, method, checked_in_at) VALUES"
        " (:id, :p, CAST(:s AS attendancestatus), CAST(:m AS attendancemethod), :c)"
    ), dict(id=sid(f"att:{meeting_key}:{pkey}"), p=pid(meeting_key, pkey), s=status, m=method,
            c=SEED_TIME if status == "hadir" else None))


def add_item(db, meeting_key, task, assignee=None, *, due=None, status="open", source="ai", ai_assignee=None,
             ai_due=None, reminded=False):
    db.execute(text(
        "INSERT INTO action_items (id, meeting_id, task, assignee_participant_id, due_date, status, source,"
        " ai_assignee_text, ai_due_date_text, reminder_sent_at) VALUES (:id, :m, :t, :a, :d,"
        " CAST(:s AS actionitemstatus), CAST(:src AS actionitemsource), :aa, :ad, :r)"
    ), dict(id=sid(f"item:{meeting_key}:{task}"), m=sid(meeting_key), t=task,
            a=pid(meeting_key, assignee) if assignee else None, d=due, s=status, src=source, aa=ai_assignee,
            ad=ai_due, r=SEED_TIME if reminded else None))
    return sid(f"item:{meeting_key}:{task}")


def add_notulen(db, meeting_key, tldr="Ringkasan rapat", published_versions=0):
    db.execute(text(
        "INSERT INTO summaries (id, meeting_id, tldr, decisions, topics) VALUES (:id, :m, :t, :d, :tp)"
    ), dict(id=sid(f"sum:{meeting_key}"), m=sid(meeting_key), t=tldr, d=json.dumps(["Keputusan A"]),
            tp=json.dumps(["Topik A"])))
    db.execute(text(
        "INSERT INTO transcripts (id, meeting_id, segments) VALUES (:id, :m, :s)"
    ), dict(id=sid(f"tr:{meeting_key}"), m=sid(meeting_key), s=json.dumps(
        [{"speaker": "SPEAKER_00", "start": 0.0, "end": 1.5, "text": "Halo semua"},
         {"speaker": "Budi", "start": 1.5, "end": 2.1, "text": "Lanjut ✓"}])))
    for v in range(1, published_versions + 1):
        db.execute(text(
            "INSERT INTO notulen_versions (id, meeting_id, kind, version, content, created_at) VALUES"
            " (:id, :m, 'published', :v, '{}', :c)"
        ), dict(id=sid(f"nv:{meeting_key}:{v}"), m=sid(meeting_key), v=v, c=SEED_TIME))


def add_recording(db, meeting_key, status="completed", deleted=False):
    db.execute(text(
        "INSERT INTO recordings (id, meeting_id, file_url, duration, size, uploaded_at, processing_status, deleted_at)"
        " VALUES (:id, :m, 'meetings/x.m4a', 12.5, 2048, :u, CAST(:s AS processingstatus), :d)"
    ), dict(id=sid(f"rec:{meeting_key}"), m=sid(meeting_key), u=SEED_TIME, s=status, d=SEED_TIME if deleted else None))


# ---- snapshot ---------------------------------------------------------------------------------


def _rows(db, sql):
    return [dict(r) for r in db.execute(text(sql)).mappings()]


def db_snapshot(db, norm: Norm) -> dict:
    db.rollback()

    def n(v):
        if v is None:
            return None
        if isinstance(v, datetime):
            return ts_norm(v)
        if isinstance(v, date):
            return v.isoformat()
        if hasattr(v, "hex") and len(str(v)) == 36:
            return norm.uuid(str(v))
        return norm.value(v)

    tables = {
        "meetings": "SELECT title, organizer_id, scheduled_at, location, location_building, location_room,"
                    " location_city, description, agenda_text, status::text, created_at, deleted_at,"
                    " deleted_by_admin_id, attendance_locked, duration_minutes, notulen_status::text,"
                    " notulen_edited_at FROM meetings ORDER BY title, scheduled_at",
        "participants": "SELECT m.title, p.email, p.user_id, p.role::text, p.rsvp_status::text, p.rsvp_reason"
                        " FROM meeting_participants p JOIN meetings m ON m.id = p.meeting_id ORDER BY m.title, p.email",
        "invitations": "SELECT p.email, m.title, i.token, i.expires_at, i.used_at FROM invitations i"
                       " JOIN meeting_participants p ON p.id = i.participant_id JOIN meetings m ON m.id = p.meeting_id"
                       " ORDER BY m.title, p.email",
        "attendances": "SELECT p.email, m.title, a.status::text, a.method::text, a.checked_in_at FROM attendances a"
                       " JOIN meeting_participants p ON p.id = a.participant_id JOIN meetings m ON m.id = p.meeting_id"
                       " ORDER BY m.title, p.email",
        "action_items": "SELECT m.title, ai.task, p.email AS assignee, ai.due_date, ai.status::text, ai.source::text,"
                        " ai.ai_assignee_text, ai.ai_due_date_text, ai.reminder_sent_at FROM action_items ai"
                        " JOIN meetings m ON m.id = ai.meeting_id"
                        " LEFT JOIN meeting_participants p ON p.id = ai.assignee_participant_id ORDER BY m.title, ai.task",
        "users": "SELECT email, name, pending_email, email_verified_at, password_hash IS NOT NULL AS has_pw,"
                 " google_sub FROM users ORDER BY email",
        "email_logs": "SELECT recipient, type::text, status::text, sent_at FROM email_logs ORDER BY recipient, type",
        "calendar_sync_events": "SELECT p.email, e.google_event_id FROM calendar_sync_events e"
                                " JOIN meeting_participants p ON p.id = e.meeting_participant_id ORDER BY p.email",
    }
    out = {name: [[n(v) for v in r.values()] for r in _rows(db, sql)] for name, sql in tables.items()}
    db.rollback()
    return out


def mail_marker() -> str | None:
    items = httpx.get(f"{MAILHOG}/api/v2/messages?start=0&limit=1", timeout=10).json()["items"]
    return items[0]["ID"] if items else None


def new_mails(marker: str | None) -> list[str]:
    """Email mentah yang masuk Mailhog setelah `marker` (terbaru dulu di API → dibalik)."""
    out = []
    start = 0
    while True:
        items = httpx.get(f"{MAILHOG}/api/v2/messages?start={start}&limit=50", timeout=10).json()["items"]
        for it in items:
            if it["ID"] == marker:
                return out[::-1]
            out.append(it["Raw"]["Data"])
        if len(items) < 50:
            return out[::-1]
        start += 50


def verify_token_from_mail(address: str, back: int = 0) -> str:
    """Token di tautan verifikasi email ke `address` (`back`=0 terbaru, 1 sebelumnya, ...)."""
    items = httpx.get(f"{MAILHOG}/api/v2/search", params={"kind": "to", "query": address}, timeout=10).json()["items"]
    tokens = []
    for it in items:  # terbaru dulu
        msg = email.message_from_string(it["Raw"]["Data"])
        for part in msg.walk():
            if part.get_content_type() == "text/html":
                found = VERIFY_LINK_RE.search(part.get_payload(decode=True).decode(part.get_content_charset()))
                if found:
                    tokens.append(found.group(0))
    assert len(tokens) > back, f"tautan verifikasi ke {address} tidak ditemukan ({len(tokens)} email)"
    return tokens[back]


def mail_snapshot(raws: list[str], norm: Norm) -> list:
    from PIL import Image

    def header(v):
        return str(email.header.make_header(email.header.decode_header(v))) if v else None

    out = []
    for raw in raws:
        msg = email.message_from_string(raw)
        parts = []
        for part in msg.get_payload() if msg.is_multipart() else [msg]:
            payload = part.get_payload(decode=True)
            entry = [part.get_content_type(), part.get_content_charset(), part["Content-Transfer-Encoding"],
                     part["Content-Disposition"]]
            if part.get_content_maintype() == "text":
                entry.append(norm.value(payload.decode(part.get_content_charset()).replace("\r\n", "\n")))
            else:
                img = Image.open(io.BytesIO(payload))
                entry.append([img.format, img.mode, img.size])
            parts.append(entry)
        out.append([header(msg["To"]), header(msg["Subject"]), header(msg["From"]), msg.get_content_type(), parts])
    return sorted(out, key=lambda m: (m[0] or "", m[1] or ""))


# ---- run --------------------------------------------------------------------------------------


def gcal(path: str, **kw):
    return httpx.request(kw.pop("method", "GET"), f"{MOCK}{path}", timeout=10, **kw)


def purge_python_tasks() -> None:
    from app.worker import celery_app

    celery_app.control.purge()


def drain_python_tasks() -> None:
    """Jalankan task Celery yang diantrekan FastAPI (`.delay`), seperti worker Celery."""
    import app.tasks.calendar_sync  # noqa: F401 — mendaftarkan task
    from app.worker import celery_app

    with celery_app.connection_for_read() as conn:
        queue = conn.SimpleQueue("celery")
        try:
            while True:
                try:
                    msg = queue.get(block=True, timeout=0.3)
                except queue.Empty:
                    return
                args, kwargs, _embed = msg.decode()
                msg.ack()
                celery_app.tasks[msg.headers["task"]].run(*args, **kwargs)
        finally:
            queue.close()


def settle_rust_sync(timeout=6.0, quiet=0.7) -> None:
    """Sync Calendar Rust berjalan di latar: tunggu sampai log server tiruan berhenti bertambah."""
    deadline, last, since = time.monotonic() + timeout, -1, time.monotonic()
    while time.monotonic() < deadline:
        n = len(gcal("/_gcal/requests").json())
        if n != last:
            last, since = n, time.monotonic()
        elif time.monotonic() - since >= quiet:
            return
        time.sleep(0.1)


def creds_snapshot(db, norm) -> list:
    from cryptography.fernet import Fernet

    from app.config import settings

    f = Fernet(settings.GOOGLE_TOKEN_ENCRYPTION_KEY.encode())
    out = []
    for r in _rows(db, "SELECT u.email, c.access_token, c.refresh_token, c.token_expiry, c.connected, c.updated_at"
                       " FROM google_calendar_credentials c JOIN users u ON u.id = c.user_id ORDER BY u.email"):
        out.append([r["email"], f.decrypt(r["access_token"].encode()).decode() if r["access_token"] else None,
                    f.decrypt(r["refresh_token"].encode()).decode() if r["refresh_token"] else None,
                    ts_norm(r["token_expiry"]), r["connected"], ts_norm(r["updated_at"])])
    db.rollback()
    return out


def run_on(client, db, users, reqs, setup=None, calendar=None, direct=False) -> dict:
    truncate_all()
    seed(db, users)
    if setup:
        setup(db)
        db.commit()
    if calendar is not None:
        gcal("/_gcal/reset", method="POST", json=calendar)
        purge_python_tasks()
    norm = Norm(users)
    ip = next_ip()
    marker = mail_marker()
    responses = []
    for r in reqs:
        r = r() if callable(r) else r  # langkah yang butuh hasil langkah sebelumnya (mis. token dari email)
        responses.append(response_snapshot(CanonResponse(send(client, r, ip)), norm))
        if calendar is not None:
            drain_python_tasks() if direct else settle_rust_sync()
    time.sleep(0.2)  # email dikirim sinkron di request; jeda kecil untuk Mailhog menyimpan
    out = {"responses": responses, "db": db_snapshot(db, norm), "mail": mail_snapshot(new_mails(marker), norm)}
    if calendar is not None:
        calls = gcal("/_gcal/requests").json()
        out["google"] = sorted(json.dumps(c, sort_keys=True) for c in calls)
        out["credentials"] = creds_snapshot(db, norm)
    return out


def check(http, db, users, reqs, setup=None, calendar=None) -> dict:
    """Jalankan kasus di FastAPI (acuan) lalu di gateway native dari keadaan yang sama; harus identik.
    `calendar` = skenario server Google tiruan (aktifkan perbandingan sync Calendar)."""
    reqs = reqs if isinstance(reqs, list) else [reqs]
    want = run_on(http["direct"], db, users, reqs, setup, calendar, direct=True)
    got = run_on(http["native"], db, users, reqs, setup, calendar)
    if got != want:
        raise AssertionError("native ≠ FastAPI:\n" + "\n".join(diff(want, got)[:15]))
    return want


def diff(a, b, path="") -> list[str]:
    """Daftar perbedaan yang terbaca: `path: acuan != native`."""
    if type(a) is not type(b):
        return [f"{path}: {a!r:.300} != {b!r:.300}"]
    if isinstance(a, dict):
        out = []
        for k in list(a) + [k for k in b if k not in a]:
            out += diff(a.get(k, "<tidak ada>"), b.get(k, "<tidak ada>"), f"{path}.{k}")
        return out
    if isinstance(a, list):
        if len(a) != len(b):
            return [f"{path}: panjang {len(a)} != {len(b)}: {a!r:.400} != {b!r:.400}"]
        return [d for i, (x, y) in enumerate(zip(a, b)) for d in diff(x, y, f"{path}[{i}]")]
    return [] if a == b else [f"{path}: {a!r:.300} != {b!r:.300}"]


__all__ = ["U", "Req", "sid", "check", "run_on", "add_meeting", "add_participant", "add_attendance", "add_item",
           "add_notulen", "add_recording", "pid", "now", "SEED_TIME"]
