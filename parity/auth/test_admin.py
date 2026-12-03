"""Paritas kelompok `admin`: pengguna, peran, suspend, reset password (email), konten meeting,
soft delete, audit log, daftar meeting."""
import email
import json
import time
import uuid

import httpx
import pytest
from jose import jwt as jose_jwt

from helpers import SEED_TIME, U, Req, assert_parity, next_ip, seed, send, sid, truncate_all

MAILHOG = "http://mailhog:8025"


def actor(role: str, suspended=False) -> U:
    return U("actor", role=role, suspended=suspended)


TARGETS = {
    "user": U("t_user"),
    "user_suspended": U("t_user_s", suspended=True),
    "admin": U("t_admin", role="admin"),
    "superadmin": U("t_super", role="superadmin"),
    "google_user": U("t_google", password=None, auth_provider="google", google_sub="g-9"),
}
ACTIONS = {
    "suspend": lambda t: Req("PATCH", f"/api/v1/admin/users/{t}/suspend"),
    "unsuspend": lambda t: Req("PATCH", f"/api/v1/admin/users/{t}/unsuspend"),
    "role_user": lambda t: Req("PATCH", f"/api/v1/admin/users/{t}/role", json={"role": "user"}),
    "role_admin": lambda t: Req("PATCH", f"/api/v1/admin/users/{t}/role", json={"role": "admin"}),
    "role_superadmin": lambda t: Req("PATCH", f"/api/v1/admin/users/{t}/role", json={"role": "superadmin"}),
    "reset_password": lambda t: Req("POST", f"/api/v1/admin/users/{t}/reset-password"),
}

MATRIX = []
for actor_role in ["user", "admin", "superadmin", "superadmin_suspended", "superadmin_with_peer"]:
    for target in [*TARGETS, "self", "missing"]:
        for action in ACTIONS:
            MATRIX.append((actor_role, target, action))


@pytest.mark.parametrize("actor_role,target,action", MATRIX)
def test_admin_matrix(http, db, actor_role, target, action):
    role = actor_role.split("_")[0]
    seeds = [actor(role, suspended=actor_role.endswith("suspended")), *TARGETS.values()]
    if actor_role == "superadmin_with_peer":
        seeds.append(U("peer_super", role="superadmin"))
    tid = {"self": sid("actor"), "missing": sid("ghost")}.get(target) or TARGETS[target].id
    req = ACTIONS[action](tid)
    req.as_user = "actor"
    assert_parity(http, db, seeds, req)


def test_last_superadmin_cannot_be_demoted_by_peer_when_suspended(http, db):
    """Superadmin yang disuspend tidak dihitung aktif: hanya actor yang aktif → target superadmin
    (disuspend) masih boleh didemote? Python menghitung hanya yang aktif, jadi demote ditolak."""
    seeds = [actor("superadmin"), U("t_super", role="superadmin", suspended=True)]
    assert_parity(http, db, seeds, Req("PATCH", f"/api/v1/admin/users/{sid('t_super')}/role", json={"role": "user"},
                                       as_user="actor"))


def test_suspend_then_token_rejected(http, db):
    seeds = [actor("admin"), U("t_user")]
    reqs = [Req("PATCH", f"/api/v1/admin/users/{sid('t_user')}/suspend", as_user="actor"),
            Req("GET", "/api/v1/auth/me", as_user="t_user")]
    assert_parity(http, db, seeds, reqs)


def test_list_users(http, db):
    seeds = [actor("admin"), *TARGETS.values()]
    assert_parity(http, db, seeds, Req("GET", "/api/v1/admin/users", as_user="actor"))
    assert_parity(http, db, seeds, Req("GET", "/api/v1/admin/users", as_user="t_user"))


# ---------------------------------------------------------------- meeting & rekaman

M1, M2, M3 = sid("m1"), sid("m2"), sid("m3")
R1 = sid("r1")


def meeting_sql(meeting_id, organizer_key, title, scheduled, deleted=False):
    return ("INSERT INTO meetings (id, organizer_id, title, scheduled_at, status, created_at, attendance_locked,"
            " duration_minutes, deleted_at) VALUES (:id, :org, :title, :sch, 'scheduled', :ca, false, 60, :del)",
            {"id": meeting_id, "org": sid(organizer_key), "title": title, "sch": scheduled, "ca": SEED_TIME,
             "del": SEED_TIME if deleted else None})


def participant_sql(key, meeting_id, user_key, email_addr, role="peserta", attendance=None):
    rows = [("INSERT INTO meeting_participants (id, meeting_id, user_id, email, role, rsvp_status)"
             " VALUES (:id, :m, :u, :e, CAST(:r AS participantrole), 'pending')",
             {"id": sid(key), "m": meeting_id, "u": sid(user_key) if user_key else None, "e": email_addr, "r": role})]
    if attendance:
        rows.append(("INSERT INTO attendances (id, participant_id, status) VALUES (:id, :p, CAST(:s AS attendancestatus))",
                     {"id": sid(key + "-att"), "p": sid(key), "s": attendance}))
    return rows


def action_item_sql(key, meeting_id, status):
    return ("INSERT INTO action_items (id, meeting_id, task, status, source) VALUES (:id, :m, 'Tugas',"
            " CAST(:s AS actionitemstatus), 'manual')", {"id": sid(key), "m": meeting_id, "s": status})


SEGMENTS = [{"speaker": "SPEAKER_00", "text": "Halo — rapat 日本 \"kutip\"", "start": 0.0, "end": 1.5},
            {"speaker": "Budi", "text": "{kurung} \\ garis", "start": 2.0, "end": 0.1}]
CONTENT_SQL = [
    meeting_sql(M1, "org", "Rapat Satu", SEED_TIME),
    ("INSERT INTO transcripts (id, meeting_id, segments) VALUES (:id, :m, CAST(:s AS jsonb))",
     {"id": sid("tr1"), "m": M1, "s": json.dumps(SEGMENTS)}),
    ("INSERT INTO summaries (id, meeting_id, tldr, decisions, topics) VALUES (:id, :m, 'Ringkas', CAST(:d AS jsonb),"
     " CAST(:t AS jsonb))", {"id": sid("sm1"), "m": M1, "d": json.dumps(["A", "B ✓"]), "t": json.dumps([])}),
    meeting_sql(M2, "org", "Rapat Kosong", SEED_TIME),
    meeting_sql(M3, "org", "Rapat Terhapus", SEED_TIME, deleted=True),
    ("INSERT INTO recordings (id, meeting_id, file_url, size, uploaded_at, processing_status, pipeline_attempts)"
     " VALUES (:id, :m, 'recordings/x.m4a', 10, :t, 'completed', 0)", {"id": R1, "m": M1, "t": SEED_TIME}),
]
ORG = U("org", role="user")


@pytest.mark.parametrize("meeting,reason,who", [
    (M1, "Investigasi laporan", "admin"), (M2, "", "admin"), (M3, "x", "admin"), (sid("ghost"), "x", "admin"),
    (M1, "x", "user"), (M1, "日本", "superadmin"),
])
def test_meeting_content_access(http, db, meeting, reason, who):
    seeds = [actor(who), ORG]
    req = Req("POST", f"/api/v1/admin/meetings/{meeting}/access-requests", json={"reason": reason}, as_user="actor")
    assert_parity(http, db, seeds, req, extra_sql=CONTENT_SQL)


@pytest.mark.parametrize("path", [f"/api/v1/admin/meetings/{M1}", f"/api/v1/admin/meetings/{M3}",
                                  f"/api/v1/admin/meetings/{sid('ghost')}", f"/api/v1/admin/recordings/{R1}",
                                  f"/api/v1/admin/recordings/{sid('ghost')}"])
@pytest.mark.parametrize("who", ["admin", "user"])
def test_soft_delete(http, db, path, who):
    reqs = [Req("DELETE", path, as_user="actor"), Req("DELETE", path, as_user="actor")]  # kedua kalinya no-op
    assert_parity(http, db, [actor(who), ORG], reqs, extra_sql=CONTENT_SQL)


def _sorted_participants(body: bytes):
    data = json.loads(body)
    for m in data:
        m["participants"] = sorted(m["participants"], key=lambda p: json.dumps(p, sort_keys=True))
    return sorted(data, key=lambda m: (m["scheduled_at"], m["id"]))


def test_list_meetings(http, db):
    from datetime import timedelta

    extra = [meeting_sql(M1, "org", "Satu", SEED_TIME), meeting_sql(M2, "org", "Dua", SEED_TIME + timedelta(days=1)),
             meeting_sql(M3, "org", "Terhapus", SEED_TIME - timedelta(days=1), deleted=True),
             *participant_sql("p1", M1, "org", "org@example.com", "organizer", "hadir"),
             *participant_sql("p2", M1, None, "tamu@example.com", "peserta", None),
             *participant_sql("p3", M1, "actor", "actor@example.com", "peserta", "tidak_hadir"),
             action_item_sql("a1", M1, "open"), action_item_sql("a2", M1, "open"), action_item_sql("a3", M1, "done")]
    bodies = {}
    for target in ("direct", "native"):
        truncate_all()
        seed(db, [actor("admin"), ORG], extra)
        r = send(http[target], Req("GET", "/api/v1/admin/meetings", as_user="actor"), next_ip())
        assert r.status_code == 200, r.text
        bodies[target] = (r.headers["content-type"], _sorted_participants(r.content))
    assert bodies["native"] == bodies["direct"]


@pytest.mark.parametrize("who", ["admin", "superadmin", "user"])
@pytest.mark.parametrize("query", ["", "?limit=2", "?limit=2&offset=1", "?offset=50", "?limit=200", "?limit=0",
                                   "?limit=abc&offset=-1"])
def test_audit_logs(http, db, who, query):
    from datetime import timedelta

    logs = []
    for i, (actor_key, action) in enumerate([("actor", "suspend_user"), ("other", "promote_user"), (None, "promote_user"),
                                             ("actor", "delete_meeting")]):
        logs.append(("INSERT INTO audit_logs (id, actor_id, action, target_type, target_id, reason, created_at)"
                     " VALUES (:id, :a, CAST(:act AS auditaction), 'user', :t, :r, :c)",
                     {"id": sid(f"log{i}"), "a": sid(actor_key) if actor_key else None, "act": action, "t": sid("t_user"),
                      "r": None if i % 2 else f"alasan {i}", "c": SEED_TIME + timedelta(minutes=i)}))
    seeds = [actor(who), U("other", role="admin"), U("t_user")]
    assert_parity(http, db, seeds, Req("GET", f"/api/v1/admin/audit-logs{query}", as_user="actor"), extra_sql=logs)


# ---------------------------------------------------------------- email reset password

def _mail_for(address: str, timeout=10.0) -> email.message.Message:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        r = httpx.get(f"{MAILHOG}/api/v2/search", params={"kind": "to", "query": address})
        items = r.json().get("items", [])
        if items:
            return email.message_from_string(items[0]["Raw"]["Data"])
        time.sleep(0.3)
    raise AssertionError(f"email ke {address} tidak sampai")


def _mail_summary(msg: email.message.Message, target_id: uuid.UUID) -> dict:
    part = msg.get_payload()[0]
    html = part.get_payload(decode=True).decode("utf-8")
    token = html.split("/reset-password/")[1].split('"')[0]
    claims = jose_jwt.get_unverified_claims(token)
    assert claims["sub"] == str(target_id)
    html = html.replace(token, "<token>")
    return {
        "subject": msg["Subject"], "from": email.utils.parseaddr(msg["From"])[1], "to": email.utils.parseaddr(msg["To"])[1],
        "content_type": msg.get_content_type(), "parts": len(msg.get_payload()), "part_type": part.get_content_type(),
        "charset": part.get_content_charset(), "cte": part["Content-Transfer-Encoding"].lower(), "html": html,
        "claims": sorted(claims), "purpose": claims["purpose"], "ttl_min": round((claims["exp"] - time.time()) / 60),
    }


def test_reset_password_email_matches(http, db):
    summaries = {}
    for target in ("direct", "native"):
        truncate_all()
        address = f"reset-{uuid.uuid4().hex[:10]}@example.com"
        seed(db, [actor("superadmin"), U("t_user", email=address, name="Budi <Santoso> & co")])
        r = send(http[target], Req("POST", f"/api/v1/admin/users/{sid('t_user')}/reset-password", as_user="actor"), next_ip())
        assert (r.status_code, r.json()) == (202, {"detail": "Email reset password telah dikirim"})
        summary = _mail_summary(_mail_for(address), sid("t_user"))
        assert summary.pop("to") == address
        summaries[target] = summary
    assert summaries["native"] == summaries["direct"]
    assert summaries["direct"]["ttl_min"] == 30 and summaries["direct"]["purpose"] == "password_reset"


def test_reset_link_token_resets_password_on_other_engine(http, db):
    """Token dari email Rust dipakai di konfirmasi Python (dan sebaliknya)."""
    for make, use in (("native", "direct"), ("direct", "native")):
        truncate_all()
        address = f"cross-{uuid.uuid4().hex[:10]}@example.com"
        seed(db, [actor("superadmin"), U("t_user", email=address)])
        assert send(http[make], Req("POST", f"/api/v1/admin/users/{sid('t_user')}/reset-password", as_user="actor"),
                    next_ip()).status_code == 202
        html = _mail_for(address).get_payload()[0].get_payload(decode=True).decode()
        token = html.split("/reset-password/")[1].split('"')[0]
        r = send(http[use], Req("POST", "/api/v1/auth/reset-password/confirm", json={"token": token, "new_password": "baru-123"}),
                 next_ip())
        assert r.status_code == 200, r.text
        r = send(http[use], Req("POST", "/api/v1/auth/login", json={"email": address, "password": "baru-123"}), next_ip())
        assert r.status_code == 200, r.text


@pytest.mark.parametrize("target", ["direct", "native"])
@pytest.mark.parametrize("action", ["role", "suspend"])
def test_last_superadmin_race(http, db, target, action):
    """Dua superadmin saling demote/suspend bersamaan: penjagaan "superadmin aktif terakhir" harus
    tetap berlaku (dulu cek-lalu-tulis tanpa kunci → keduanya lolos, sistem tanpa superadmin)."""
    from concurrent.futures import ThreadPoolExecutor

    from helpers import access_token_for

    def req(actor_key, target_key):
        tid = sid(target_key)
        headers = {"authorization": f"Bearer {access_token_for(sid(actor_key))}", "x-forwarded-for": next_ip()}
        if action == "role":
            return http[target].patch(f"/api/v1/admin/users/{tid}/role", json={"role": "user"}, headers=headers)
        return http[target].patch(f"/api/v1/admin/users/{tid}/suspend", headers=headers)

    for _ in range(25):
        truncate_all()
        seed(db, [U("s1", role="superadmin"), U("s2", role="superadmin")])
        with ThreadPoolExecutor(2) as pool:
            a, b = pool.submit(req, "s1", "s2"), pool.submit(req, "s2", "s1")
            codes = sorted([a.result().status_code, b.result().status_code])
        active = db.execute(__import__("sqlalchemy").text(
            "SELECT count(*) FROM users WHERE role = 'superadmin' AND suspended_at IS NULL")).scalar()
        db.rollback()
        assert active >= 1, f"tidak ada superadmin aktif tersisa (status {codes})"
