"""Callback OAuth Google Calendar diikat ke sesi browser (cookie `access_token`).

Tanpa ikatan ini, URL consent milik akun A yang dibuka orang lain akan menyambungkan kalender
Google orang itu ke akun Kioku A (OAuth login-CSRF)."""
from cryptography.fernet import Fernet

from app.config import settings
from app.models.calendar_credential import GoogleCalendarCredential
from app.services import calendar as calendar_service
from app.services.auth import create_access_token, create_calendar_state_token

CALLBACK = "/api/v1/auth/google/calendar/callback"


class _TokenResponse:
    def raise_for_status(self):
        return None

    def json(self):
        return {"access_token": "acc-1", "refresh_token": "ref-1", "expires_in": 3600}


def _setup(monkeypatch):
    monkeypatch.setattr(settings, "GOOGLE_TOKEN_ENCRYPTION_KEY", Fernet.generate_key().decode())
    calls = []
    monkeypatch.setattr(calendar_service.requests, "post", lambda *a, **kw: calls.append(kw) or _TokenResponse())
    return calls


def _callback(client, state, cookie_user=None):
    if cookie_user is not None:
        client.cookies.set("access_token", create_access_token({"sub": str(cookie_user.id)}))
    else:
        client.cookies.clear()
    return client.get(CALLBACK, params={"code": "c", "state": state}, follow_redirects=False)


def _creds(db_session):
    db_session.expire_all()
    return db_session.query(GoogleCalendarCredential).all()


def test_callback_with_matching_cookie_connects(client, db_session, make_user, monkeypatch):
    calls = _setup(monkeypatch)
    user = make_user()
    resp = _callback(client, create_calendar_state_token(user.id), cookie_user=user)
    assert resp.status_code == 307
    assert resp.headers["location"].endswith("/profile?calendar=connected")
    assert len(calls) == 1
    assert [c.user_id for c in _creds(db_session)] == [user.id]


def test_callback_for_other_accounts_state_is_rejected(client, db_session, make_user, monkeypatch):
    calls = _setup(monkeypatch)
    owner, victim = make_user(), make_user()
    resp = _callback(client, create_calendar_state_token(owner.id), cookie_user=victim)
    assert resp.status_code == 307
    assert resp.headers["location"].endswith("/profile?calendar=error")
    assert calls == []  # kode tidak ditukar
    assert _creds(db_session) == []


def test_callback_without_session_cookie_is_rejected(client, db_session, make_user, monkeypatch):
    calls = _setup(monkeypatch)
    user = make_user()
    resp = _callback(client, create_calendar_state_token(user.id))
    assert resp.headers["location"].endswith("/profile?calendar=error")
    assert calls == []
    assert _creds(db_session) == []


def test_connect_with_sync_disabled_is_404_before_cookie_check(client, monkeypatch):
    monkeypatch.setattr(settings, "GOOGLE_CALENDAR_SYNC_ENABLED", False)
    client.cookies.clear()
    resp = client.get("/api/v1/auth/google/calendar/connect", follow_redirects=False)
    assert resp.status_code == 404
    assert resp.json() == {"detail": "Not Found"}
    assert "www-authenticate" not in resp.headers


def test_callback_with_state_token_as_cookie_is_rejected(client, db_session, make_user, monkeypatch):
    calls = _setup(monkeypatch)
    user = make_user()
    state = create_calendar_state_token(user.id)
    client.cookies.set("access_token", state)
    resp = client.get(CALLBACK, params={"code": "c", "state": state}, follow_redirects=False)
    assert resp.headers["location"].endswith("/profile?calendar=error")
    assert calls == []
    assert _creds(db_session) == []
