"""Harness paritas Tahap 7 (Calendar OAuth), di atas `parity/meetings/mhelpers.py`.

`mh.run_on(..., calendar={})` sudah membandingkan request ke server Google tiruan dan kredensial
(token didekripsi). Tambahan di sini: header `location` connect berisi state JWT yang dibuat saat itu
→ JWT diganti klaimnya yang dinormalisasi (`sub` seed, `purpose`, `exp` = now+10m)."""
import sys
from urllib.parse import parse_qsl, urlsplit

from sqlalchemy import text

if "mhelpers" not in sys.modules:
    sys.path.insert(0, "/app/parity/meetings")
import mhelpers as mh  # noqa: E402
from mhelpers import SEED_TIME, U, Req, now, sid  # noqa: E402,F401
from auth_helpers import access_token_for  # noqa: E402,F401

CONNECT = "/api/v1/auth/google/calendar/connect"
CALLBACK = "/api/v1/auth/google/calendar/callback"
STATUS = "/api/v1/me/calendar-status"
DISCONNECT = "/api/v1/auth/google/calendar"


def cookie(user_key: str | None = None, raw: str | None = None) -> dict:
    """Header Cookie berisi access token user seed (atau nilai mentah)."""
    return {"cookie": raw if raw is not None else f"access_token={access_token_for(sid(user_key))}"}


def add_cred(db, user: U, *, connected=True, refresh=True):
    from cryptography.fernet import Fernet

    from app.config import settings

    f = Fernet(settings.GOOGLE_TOKEN_ENCRYPTION_KEY.encode())
    db.execute(text(
        "INSERT INTO google_calendar_credentials (id, user_id, access_token, refresh_token, token_expiry, connected,"
        " created_at, updated_at) VALUES (:id, :u, :a, :r, :x, :c, :t, :t)"
    ), dict(id=sid(f"cred:{user.key}"), u=user.id, a=f.encrypt(f"acc-lama-{user.key}".encode()).decode(),
            r=f.encrypt(f"ref-lama-{user.key}".encode()).decode() if refresh else None,
            x=SEED_TIME, c=connected, t=SEED_TIME))


def _norm_location(snap: dict, norm) -> dict:
    out = []
    for k, v in snap["headers"]:
        if k == "location" and "state=" in v:
            parts = urlsplit(v)
            q = [[a, norm.token(b) if a == "state" else b] for a, b in parse_qsl(parts.query, keep_blank_values=True)]
            v = [parts.scheme, parts.netloc, parts.path, q]
        out.append((k, v))
    snap["headers"] = out
    return snap


def run_on(client, db, users, reqs, setup=None, direct=False) -> dict:
    out = mh.run_on(client, db, users, reqs, setup, calendar={}, direct=direct)
    norm = mh.Norm(users)
    out["responses"] = [_norm_location(r, norm) for r in out["responses"]]
    return out


def check(http, db, users, reqs, setup=None) -> dict:
    reqs = reqs if isinstance(reqs, list) else [reqs]
    want = run_on(http["direct"], db, users, reqs, setup, direct=True)
    got = run_on(http["native"], db, users, reqs, setup)
    if got != want:
        raise AssertionError("native ≠ FastAPI:\n" + "\n".join(mh.diff(want, got)[:15]))
    return want
