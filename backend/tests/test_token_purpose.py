"""Token yang dibuat untuk satu keperluan (reset password, state OAuth Calendar)
tidak boleh bisa dipakai sebagai access token. Dulu `_decode_user_token` tidak
mengecek klaim `purpose`, jadi link reset password di email bisa dipakai untuk
login penuh selama 30 menit."""

from app.services.auth import (
    create_access_token,
    create_calendar_state_token,
    create_password_reset_token,
)


def _get_me(client, token):
    return client.get("/api/v1/auth/me", headers={"Authorization": f"Bearer {token}"})


def _assert_rejected(response):
    assert response.status_code == 401
    assert response.json() == {"detail": "Token tidak valid atau sudah expired"}
    assert response.headers["www-authenticate"] == "Bearer"


def test_password_reset_token_rejected_as_access_token(client, make_user):
    user = make_user()
    _assert_rejected(_get_me(client, create_password_reset_token(user.id, user.password_hash)))


def test_calendar_state_token_rejected_as_access_token(client, make_user):
    user = make_user()
    _assert_rejected(_get_me(client, create_calendar_state_token(user.id)))


def test_email_verification_token_rejected_as_access_token(client, make_user):
    from app.services.auth import create_email_verification_token

    user = make_user()
    _assert_rejected(_get_me(client, create_email_verification_token(user.id, user.email, user.password_hash)))


def test_access_token_still_accepted(client, make_user):
    user = make_user()
    response = _get_me(client, create_access_token({"sub": str(user.id)}))
    assert response.status_code == 200
    assert response.json()["id"] == str(user.id)
