"""Lintas engine: publish di satu engine, kirim ulang di engine lain → versi 2 tetap membalas
thread email versi 1 (Message-ID v1 deterministik, tidak disimpan di DB)."""
import email

import pytest
from sqlalchemy import text

import mhelpers as mh
from auth_helpers import access_token_for
from nhelpers import dist_count, drain_python_send, settle_rust_send, sid
from test_notulen import SEND_USERS, ORG, ready


def h():
    return {"authorization": f"Bearer {access_token_for(ORG.id)}"}


def settle(engine, db, before: int):
    drain_python_send() if engine == "direct" else settle_rust_send(db, before=before)


@pytest.mark.parametrize("first,second", [("direct", "native"), ("native", "direct")])
def test_resend_on_other_engine_continues_thread(http, db, first, second):
    mh.truncate_all()
    mh.seed(db, SEND_USERS)
    ready()(db)
    db.commit()
    mh.purge_python_tasks()
    marker = mh.mail_marker()
    base = f"/api/v1/meetings/{sid('m1')}"
    before = dist_count(db)
    assert http[first].post(f"{base}/notulen/publish", headers=h()).status_code == 200
    settle(first, db, before)
    assert http[second].patch(f"{base}/summary", json={"tldr": "Ringkasan revisi"}, headers=h()).status_code == 200
    before = dist_count(db)
    r = http[second].post(f"{base}/notulen/resend", headers=h())
    assert r.status_code == 200 and r.json()["current_version"] == 2
    settle(second, db, before)
    msgs = [email.message_from_string(raw) for raw in mh.new_mails(marker)]
    v1 = {m["To"]: m["Message-ID"] for m in msgs if m["In-Reply-To"] is None}
    v2 = {m["To"]: (m["In-Reply-To"], m["References"]) for m in msgs if m["In-Reply-To"] is not None}
    assert sorted(v1) == sorted(v2) == sorted([u.mail for u in SEND_USERS if u is not ORG])
    assert len(v1) == 2
    for to, root in v1.items():
        assert v2[to] == (root, root)
    versions = db.execute(text("SELECT version FROM notulen_versions WHERE kind = 'published' ORDER BY version")).scalars().all()
    db.rollback()
    assert versions == [1, 2]
