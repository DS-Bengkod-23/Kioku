"""Verifikasi email: register & ganti email wajib dikonfirmasi lewat tautan sebelum email itu dipakai
untuk login, undangan rapat, atau penautan Google (spec 2026-12-04-email-verification-design)."""
from unittest.mock import patch

import pytest

from app.models.participant import MeetingParticipant
from app.models.user import User
from app.rate_limit import limiter
from app.services.auth import create_email_verification_token

REGISTER = "/api/v1/auth/register"
LOGIN = "/api/v1/auth/login"
CONFIRM = "/api/v1/auth/verify-email/confirm"
RESEND = "/api/v1/auth/verify-email/resend"
ME = "/api/v1/auth/me"

INVALID = {"detail": "Tautan verifikasi tidak valid atau sudah kedaluwarsa"}
VERIFIED = {"detail": "Email berhasil diverifikasi"}


@pytest.fixture(autouse=True)
def _fresh_rate_limit():
    limiter.reset()
    yield
    limiter.reset()


@pytest.fixture
def outbox():
    """Email verifikasi yang 'terkirim': (to, token, kind). Tidak pernah menyentuh SMTP sungguhan."""
    sent: list[tuple[str, str, str]] = []

    def fake(recipient_email, recipient_name, token, kind):
        sent.append((recipient_email, token, kind))

    with patch("app.services.email.send_email_verification_email", side_effect=fake):
        yield sent


def _register(client, email="baru@example.com", password="rahasia123", name="Baru"):
    return client.post(REGISTER, json={"name": name, "email": email, "password": password})


def _login(client, email="baru@example.com", password="rahasia123"):
    return client.post(LOGIN, json={"email": email, "password": password})


def _confirm(client, token, password="rahasia123"):
    return client.post(CONFIRM, json={"token": token, "password": password})


def test_register_then_login_403_then_confirm_then_login_200(client, outbox):
    r = _register(client)
    assert r.status_code == 201
    assert [(to, kind) for to, _, kind in outbox] == [("baru@example.com", "register")]

    r = _login(client)
    assert r.status_code == 403
    assert r.json() == {"detail": "Email belum diverifikasi"}

    r = _confirm(client, outbox[0][1])
    assert (r.status_code, r.json()) == (200, VERIFIED)
    assert _login(client).status_code == 200


def test_wrong_password_on_unverified_account_is_still_401(client, outbox):
    _register(client)
    assert _login(client, password="salah").status_code == 401


def test_reregister_unverified_overwrites_and_old_link_dies(client, outbox):
    first = _register(client, password="pertama123")
    second = _register(client, password="kedua12345", name="Pemilik Asli")
    assert first.status_code == second.status_code == 201
    assert first.json()["id"] == second.json()["id"]
    assert second.json()["name"] == "Pemilik Asli"

    old_token, new_token = outbox[0][1], outbox[1][1]
    assert (_confirm(client, old_token).status_code, _confirm(client, old_token).json()) == (400, INVALID)
    assert _login(client, password="kedua12345").status_code == 403  # tautan lama tidak memverifikasi

    assert _confirm(client, new_token, "kedua12345").status_code == 200
    assert _login(client, password="kedua12345").status_code == 200
    assert _login(client, password="pertama123").status_code == 401


def test_register_on_verified_email_400(client, outbox, make_user):
    make_user(email="ada@example.com")
    r = _register(client, email="ada@example.com")
    assert (r.status_code, r.json()) == (400, {"detail": "Email sudah terdaftar"})
    assert outbox == []


def test_confirm_twice_is_200(client, outbox):
    _register(client)
    token = outbox[0][1]
    assert _confirm(client, token).status_code == 200
    r = _confirm(client, token)
    assert (r.status_code, r.json()) == (200, VERIFIED)


def test_bad_tokens_400(client, make_user):
    from app.services.auth import create_access_token, create_password_reset_token

    user = make_user(verified=False)
    for token in ["sampah", create_access_token({"sub": str(user.id)}),
                  create_password_reset_token(user.id, user.password_hash)]:
        r = _confirm(client, token)
        assert (r.status_code, r.json()) == (400, INVALID), token


def test_change_email_pending_then_confirm(client, outbox, make_user, auth_headers):
    user = make_user(email="lama@example.com")
    r = client.patch(ME, json={"email": "baru@example.com"}, headers=auth_headers(user))
    assert r.status_code == 200
    body = r.json()
    assert (body["email"], body["pending_email"]) == ("lama@example.com", "baru@example.com")
    assert list(body)[:4] == ["id", "name", "email", "pending_email"]
    assert [(to, kind) for to, _, kind in outbox] == [("baru@example.com", "change")]

    assert _confirm(client, outbox[0][1], "password123").status_code == 200
    me = client.get(ME, headers=auth_headers(user)).json()
    assert (me["email"], me["pending_email"]) == ("baru@example.com", None)


def test_change_email_back_to_current_cancels_pending(client, outbox, make_user, auth_headers):
    user = make_user(email="lama@example.com")
    client.patch(ME, json={"email": "baru@example.com"}, headers=auth_headers(user))
    r = client.patch(ME, json={"email": "lama@example.com"}, headers=auth_headers(user))
    assert (r.json()["email"], r.json()["pending_email"]) == ("lama@example.com", None)
    assert len(outbox) == 1
    assert (_confirm(client, outbox[0][1]).status_code, _confirm(client, outbox[0][1]).json()) == (400, INVALID)


def test_change_email_to_taken_address_400(client, outbox, make_user, auth_headers):
    user = make_user(email="lama@example.com")
    make_user(email="dipakai@example.com")
    r = client.patch(ME, json={"email": "dipakai@example.com"}, headers=auth_headers(user))
    assert (r.status_code, r.json()) == (400, {"detail": "Email sudah terdaftar"})
    assert outbox == []


def test_change_confirm_after_target_taken_400(client, outbox, make_user, auth_headers, db_session):
    user = make_user(email="lama@example.com")
    client.patch(ME, json={"email": "baru@example.com"}, headers=auth_headers(user))
    make_user(email="baru@example.com")
    r = _confirm(client, outbox[0][1], "password123")
    assert (r.status_code, r.json()) == (400, {"detail": "Email sudah terdaftar"})
    db_session.expire_all()
    assert db_session.get(User, user.id).email == "lama@example.com"


def test_invite_skips_unverified_then_verify_links(client, make_user, auth_headers, db_session):
    organizer = make_user()
    invitee = make_user(email="u@example.com", verified=False)
    with patch("app.services.meeting.send_invitation_email"), \
            patch("app.services.meeting.sync_meeting_calendar_task"):
        r = client.post("/api/v1/meetings/", headers=auth_headers(organizer), json={
            "title": "Rapat", "scheduled_at": "2027-01-04T02:00:00Z", "participant_emails": ["u@example.com"],
        })
    assert r.status_code == 201, r.text
    row = db_session.query(MeetingParticipant).filter(MeetingParticipant.email == "u@example.com").one()
    assert row.user_id is None

    assert _confirm(client, create_email_verification_token(invitee.id, invitee.email, invitee.password_hash), "password123").status_code == 200
    db_session.expire_all()
    assert db_session.get(MeetingParticipant, row.id).user_id == invitee.id


def test_google_takes_over_unverified_account(client, make_user, db_session):
    squatter = make_user(email="korban@example.com", verified=False)
    payload = {"iss": "accounts.google.com", "sub": "g-korban", "email": "korban@example.com",
               "email_verified": True, "name": "Korban"}
    with patch("app.services.auth.google_id_token.verify_token", return_value=payload):
        r = client.post("/api/v1/auth/google", json={"id_token": "x"})
    assert r.status_code == 200
    db_session.expire_all()
    user = db_session.get(User, squatter.id)
    assert user.password_hash is None
    assert user.email_verified_at is not None
    assert user.google_sub == "g-korban"


def test_resend_always_202(client, outbox, make_user):
    make_user(email="belum@example.com", verified=False)
    make_user(email="sudah@example.com")
    for email in ["belum@example.com", "sudah@example.com", "tidakada@example.com"]:
        r = client.post(RESEND, json={"email": email})
        assert (r.status_code, r.json()) == (
            202, {"detail": "Kalau email terdaftar dan belum diverifikasi, tautan verifikasi baru sudah dikirim"})
    assert [(to, kind) for to, _, kind in outbox] == [("belum@example.com", "register")]


def test_unverified_squatter_does_not_block_email_change(client, outbox, make_user, auth_headers, db_session):
    user = make_user(email="lama@example.com")
    squatter_id = make_user(email="baru@example.com", verified=False).id
    r = client.patch(ME, json={"email": "baru@example.com"}, headers=auth_headers(user))
    assert (r.status_code, r.json()["pending_email"]) == (200, "baru@example.com")
    assert _confirm(client, outbox[0][1], "password123").status_code == 200
    db_session.expire_all()
    assert db_session.get(User, user.id).email == "baru@example.com"
    # pemilik inbox terbukti: baris penyerobot dihapus
    assert db_session.query(User.id).filter(User.id == squatter_id).first() is None


def test_change_link_dies_after_password_change(client, outbox, make_user, auth_headers, db_session):
    from app.services.auth import hash_password

    user = make_user(email="lama@example.com")
    client.patch(ME, json={"email": "penyerang@example.com"}, headers=auth_headers(user))
    db_session.get(User, user.id).password_hash = hash_password("password-baru")  # mis. lewat reset password
    db_session.commit()
    assert (_confirm(client, outbox[0][1]).status_code, _confirm(client, outbox[0][1]).json()) == (400, INVALID)
    db_session.expire_all()
    assert db_session.get(User, user.id).email == "lama@example.com"


def test_verification_email_escapes_name():
    import email as email_lib

    from app.services import email as email_service

    sent = {}

    class FakeSMTP:
        def __enter__(self):
            return self

        def __exit__(self, *a):
            return False

        def sendmail(self, from_addr, to_addrs, msg):
            sent["raw"] = msg

    name = '</p><a href="https://evil.example/login">Login ulang</a><p>'
    with patch.object(email_service, "_smtp_connection", lambda: FakeSMTP()):
        email_service.send_email_verification_email("korban@example.com", name, "tok", "register")
    html = email_lib.message_from_string(sent["raw"]).get_payload()[0].get_payload(decode=True).decode()
    assert 'href="https://evil' not in html
    assert "&lt;/p&gt;&lt;a href=&quot;https://evil.example/login&quot;&gt;" in html


def test_invite_does_not_give_a_user_two_rows_in_one_meeting(client, make_user, auth_headers, db_session):
    organizer = make_user()
    member = make_user(email="lama@example.com")
    with patch("app.services.meeting.send_invitation_email"), \
            patch("app.services.meeting.sync_meeting_calendar_task"):
        mid = client.post("/api/v1/meetings/", headers=auth_headers(organizer), json={
            "title": "Rapat", "scheduled_at": "2027-01-04T02:00:00Z", "participant_emails": ["lama@example.com"],
        }).json()["id"]
        db_session.get(User, member.id).email = "baru@example.com"  # ganti email setelah diundang
        db_session.commit()
        r = client.patch(f"/api/v1/meetings/{mid}", headers=auth_headers(organizer),
                         json={"participant_emails": ["lama@example.com", "baru@example.com"]})
    assert r.status_code == 200, r.text
    rows = db_session.query(MeetingParticipant).filter(MeetingParticipant.meeting_id == mid).all()
    assert sorted((p.email, p.user_id == member.id) for p in rows if p.role.value == "peserta") == [
        ("baru@example.com", False), ("lama@example.com", True)]


WRONG_PASSWORD = {"detail": "Password salah"}


def test_victim_clicking_attackers_link_does_not_activate_it(client, outbox, db_session):
    # Penyerang mendaftar dengan email korban; korban mengklik tautan di inbox-nya dengan password
    # miliknya sendiri. Akun tidak boleh aktif dengan password penyerang.
    assert _register(client, password="penyerang1").status_code == 201
    r = _confirm(client, outbox[0][1], "milikku123")
    assert (r.status_code, r.json()) == (400, WRONG_PASSWORD)
    assert _login(client, password="penyerang1").status_code == 403
    # korban daftar ulang (menimpa password penyerang) lalu mengonfirmasi tautan barunya
    _register(client, password="milikku123")
    assert _confirm(client, outbox[1][1], "milikku123").status_code == 200
    assert _login(client, password="milikku123").status_code == 200
    assert _login(client, password="penyerang1").status_code == 401


def test_change_link_needs_the_account_password(client, outbox, make_user, auth_headers, db_session):
    user = make_user(email="lama@example.com")
    client.patch(ME, json={"email": "korban@example.com"}, headers=auth_headers(user))
    r = _confirm(client, outbox[0][1], "bukan-password-akun")
    assert (r.status_code, r.json()) == (400, WRONG_PASSWORD)
    db_session.expire_all()
    assert db_session.get(User, user.id).email == "lama@example.com"


def test_confirm_requires_password_field(client, outbox):
    _register(client)
    r = client.post(CONFIRM, json={"token": outbox[0][1]})
    assert r.status_code == 422
    assert [e["loc"] for e in r.json()["detail"]] == [["body", "password"]]


def test_account_without_password_cannot_request_email_change(client, outbox, make_user, auth_headers, db_session):
    user = make_user(email="google@example.com")
    db_session.get(User, user.id).password_hash = None  # akun yang hanya masuk lewat Google
    db_session.commit()
    r = client.patch(ME, json={"email": "lain@example.com"}, headers=auth_headers(user))
    assert r.status_code == 400
    assert r.json()["detail"].startswith("Akun ini belum punya password")
    assert outbox == []
    # kembali ke email sekarang (batal) tetap boleh
    assert client.patch(ME, json={"email": "google@example.com"}, headers=auth_headers(user)).status_code == 200
