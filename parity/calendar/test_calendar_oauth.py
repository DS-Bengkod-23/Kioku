"""Kelompok `calendar`: connect (cookie → redirect consent Google), callback (cookie + state →
tukar kode → kredensial terenkripsi), status, putus. Callback diikat ke sesi browser (Ruling 2)."""
import json

import pytest
from jose import jwt as jose_jwt

from app.config import settings
from app.services.auth import create_calendar_state_token
from chelpers import (
    CALLBACK,
    CONNECT,
    DISCONNECT,
    STATE_PARAM_RE,
    STATUS,
    U,
    Req,
    _norm_location,
    access_token_for,
    add_cred,
    check,
    cookie,
    mh,
    sid,
)

ALICE, BOB, SUSP = U("alice", name="Alice"), U("bob", name="Bob"), U("susp", suspended=True)
USERS = [ALICE, BOB, SUSP]


def connect(**headers):
    return Req("GET", CONNECT, headers=headers)


def callback(query: str, **headers):
    return Req("GET", f"{CALLBACK}?{query}", headers=headers)


def state(user_key: str) -> str:
    return create_calendar_state_token(sid(user_key))


def alice_cred(**kw):
    return lambda db: add_cred(db, ALICE, **kw)


CASES = {
    # connect
    "connect_ok": ([connect(**cookie("alice"))], None),
    "connect_quoted_cookie": ([connect(**cookie(raw=f'x=1; access_token="{access_token_for(sid("alice"))}" ;b'))], None),
    "connect_no_cookie_401": ([connect(), connect(**cookie(raw="access_token=")), connect(**cookie(raw="other=1"))], None),
    "connect_bad_cookie_401": ([connect(**cookie(raw="access_token=abc.def.ghi")),
                                connect(**cookie(raw=f"access_token={state('alice')}"))], None),
    "connect_suspended_401": ([connect(**cookie("susp"))], None),
    # callback
    "callback_new_ok": ([lambda: callback(f"code=c1&state={state('alice')}", **cookie("alice"))], None),
    "callback_update_keeps_refresh": ([lambda: callback(f"code=norefresh1&state={state('alice')}", **cookie("alice"))],
                                      alice_cred(connected=False)),
    "callback_error_param": ([lambda: callback(f"error=access_denied&code=c1&state={state('alice')}", **cookie("alice")),
                              callback("code=&state=x", **cookie("alice")), callback("", **cookie("alice"))], None),
    "callback_bad_state": ([callback("code=c1&state=bukan.jwt.valid", **cookie("alice")),
                            lambda: callback(f"code=c1&state={access_token_for(sid('alice'))}", **cookie("alice"))], None),
    "callback_google_400": ([lambda: callback(f"code=bad1&state={state('alice')}", **cookie("alice"))], None),
    "callback_other_user_cookie": ([lambda: callback(f"code=c1&state={state('alice')}", **cookie("bob")),
                                    lambda: callback(f"code=c1&state={state('alice')}")], None),
    "callback_state_as_cookie": ([lambda: callback(f"code=c1&state={state('alice')}",
                                                   **cookie(raw=f"access_token={state('alice')}"))], None),
    "callback_suspended_cookie": ([lambda: callback(f"code=c1&state={state('susp')}", **cookie("susp"))], None),
    # status / putus
    "status_none_and_connected": ([Req("GET", STATUS, as_user="alice"), Req("GET", STATUS, as_user="bob")],
                                  alice_cred()),
    "status_disconnected_flag": ([Req("GET", STATUS, as_user="alice")], alice_cred(connected=False)),
    "status_auth_errors": ([Req("GET", STATUS),
                            lambda: Req("GET", STATUS, headers={"authorization": f"Bearer {state('alice')}"}),
                            Req("GET", STATUS, as_user="susp")], None),
    "disconnect": ([Req("DELETE", DISCONNECT, as_user="alice"), Req("GET", STATUS, as_user="alice"),
                    Req("DELETE", DISCONNECT, as_user="alice")], alice_cred()),
}


@pytest.mark.parametrize("name", list(CASES))
def test_calendar_oauth(http, db, name):
    reqs, setup = CASES[name]
    check(http, db, USERS, reqs, setup)


def test_connect_to_callback_roundtrip(http, db):
    """Alur nyata: ambil `state` dari Location `/connect` lalu kirim ke `/callback` dengan cookie yang sama."""
    def run_engine(client, direct: bool) -> dict:
        mh.truncate_all()
        mh.seed(db, [ALICE])
        db.commit()
        mh.gcal("/_gcal/reset", method="POST", json={})
        mh.purge_python_tasks()
        norm = mh.Norm([ALICE])
        ip = mh.next_ip()
        marker = mh.mail_marker()

        r1 = mh.send(client, connect(**cookie("alice")), ip)
        m = STATE_PARAM_RE.search(r1.headers.get("location", ""))
        assert m is not None, f"state tidak ada di Location: {r1.headers.get('location')!r}"
        tok = m.group(0)
        claims = jose_jwt.decode(tok, settings.JWT_SECRET_KEY, algorithms=["HS256"])
        assert claims["sub"] == str(ALICE.id) and claims["purpose"] == "calendar_connect"

        r2 = mh.send(client, callback(f"code=c1&state={tok}", **cookie("alice")), ip)
        mh.drain_python_tasks() if direct else mh.settle_rust_sync()
        return {
            "responses": [
                _norm_location(mh.response_snapshot(mh.CanonResponse(r1), norm), norm),
                _norm_location(mh.response_snapshot(mh.CanonResponse(r2), norm), norm),
            ],
            "db": mh.db_snapshot(db, norm),
            "mail": mh.mail_snapshot(mh.new_mails(marker), norm),
            "google": sorted(json.dumps(c, sort_keys=True) for c in mh.gcal("/_gcal/requests").json()),
            "credentials": mh.creds_snapshot(db, norm),
        }

    want = run_engine(http["direct"], direct=True)
    got = run_engine(http["native"], direct=False)
    assert got == want, "native ≠ FastAPI:\n" + "\n".join(mh.diff(want, got)[:15])
