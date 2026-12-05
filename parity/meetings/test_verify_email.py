"""Paritas verifikasi email (register, ganti email, kirim ulang, login Google, penautan undangan).

Langkah yang butuh token dari email ditulis sebagai `lambda: Req(...)`: dipanggil saat gilirannya, jadi
tiap engine memakai tautan dari email yang ia kirim sendiri (Mailhog)."""
from datetime import datetime, timedelta, timezone

import pytest
from jose import jwt as jose_jwt

from app.config import settings
from sqlalchemy import text

from app.services.auth import create_email_verification_token, create_password_reset_token
from auth_helpers import access_token_for, google_token, hashed
from mhelpers import U, Req, add_meeting, check, sid, verify_token_from_mail

ORG, BUDI = U("org", name="Ola"), U("budi", name="Budi")
BELUM = U("belum", name="Belum", verified=False)
USERS = [ORG, BUDI, BELUM]
REGISTER, LOGIN, CONFIRM, RESEND = (f"/api/v1/auth/{p}" for p in
                                    ("register", "login", "verify-email/confirm", "verify-email/resend"))
ME = "/api/v1/auth/me"
BARU = "baru@example.com"


def reg(email=BARU, password="rahasia123", name="Baru"):
    return Req("POST", REGISTER, json={"name": name, "email": email, "password": password})


def login(email=BARU, password="rahasia123"):
    return Req("POST", LOGIN, json={"email": email, "password": password})


def confirm_from_mail(address, back=0, password="rahasia123"):
    return lambda: Req("POST", CONFIRM, json={"token": verify_token_from_mail(address, back), "password": password})


def confirm(token, password="rahasia123"):
    return Req("POST", CONFIRM, json={"token": token, "password": password})


def expired_token() -> str:
    claims = {"sub": str(BELUM.id), "purpose": "email_verify", "email": BELUM.mail, "pwd": "",
              "exp": datetime.now(timezone.utc) - timedelta(minutes=1)}
    return jose_jwt.encode(claims, settings.JWT_SECRET_KEY, algorithm="HS256")


def belum_token(user: U = BELUM, email: str | None = None) -> str:
    return create_email_verification_token(user.id, email or user.mail, hashed("rahasia123"))


CASES = {
    "verify_register_flow": ([reg(), login(), confirm_from_mail(BARU), login()], None),
    "verify_reregister_old_link_dies": ([
        reg(password="pertama123"), reg(password="kedua12345", name="Pemilik Asli"),
        confirm_from_mail(BARU, back=1), login(password="kedua12345"),
        confirm_from_mail(BARU, back=0, password="kedua12345"), login(password="kedua12345"),
        login(password="pertama123")], None),
    "verify_register_on_verified_400": ([reg(email=BUDI.mail)], None),
    "verify_confirm_twice": ([reg(), confirm_from_mail(BARU), confirm_from_mail(BARU)], None),
    "verify_bad_tokens": ([
        confirm("sampah"), confirm(access_token_for(BELUM.id)), confirm(expired_token()),
        confirm(create_email_verification_token(sid("ghost"), "ghost@example.com", None)),
        confirm(belum_token(email="lain@example.com")), Req("POST", CONFIRM, json={})], None),
    "verify_unverified_seed_confirms": ([login(BELUM.mail), confirm(belum_token()), login(BELUM.mail)], None),
    "verify_resend_known_and_unknown": ([
        Req("POST", RESEND, json={"email": BELUM.mail}), Req("POST", RESEND, json={"email": BUDI.mail}),
        Req("POST", RESEND, json={"email": "tidakada@example.com"})], None),
    "verify_change_email_flow": ([
        Req("PATCH", ME, as_user="budi", json={"email": "budi.baru@example.com", "job_title": "Analis"}),
        confirm_from_mail("budi.baru@example.com"), Req("GET", ME, as_user="budi"),
        Req("GET", "/api/v1/meetings/", as_user="budi")],
        lambda db: add_meeting(db, "m1", ORG, outsiders=["budi.baru@example.com"])),
    "verify_change_email_taken_400": ([Req("PATCH", ME, as_user="budi", json={"email": ORG.mail})], None),
    "verify_change_cancel": ([
        Req("PATCH", ME, as_user="budi", json={"email": "budi.baru@example.com"}),
        Req("PATCH", ME, as_user="budi", json={"email": BUDI.mail}),
        confirm_from_mail("budi.baru@example.com")], None),
    "verify_google_takeover": ([
        Req("POST", "/api/v1/auth/google", json={"id_token": google_token()}), login("gina@example.com")],
        lambda db: add_meeting(db, "m1", ORG, outsiders=["gina@example.com"])),
    "verify_invite_skips_unverified_then_links": ([
        Req("POST", "/api/v1/meetings/", as_user="org", json={
            "title": "Rapat", "scheduled_at": "2027-01-04T02:00:00Z", "participant_emails": [BELUM.mail]}),
        confirm(belum_token()), Req("GET", "/api/v1/meetings/", as_user="belum")], None),
    "verify_link_skips_meeting_already_joined": ([
        Req("PATCH", ME, as_user="org", json={"email": "org.baru@luar.test"}),
        confirm_from_mail("org.baru@luar.test")],
        lambda db: add_meeting(db, "m1", ORG, [BUDI], outsiders=["org.baru@luar.test"])),
    "verify_token_as_bearer_401": ([Req("GET", ME, headers={"authorization": f"Bearer {belum_token()}"})], None),
    # perbaikan review: nama di-escape di HTML email; penyerobot belum-terverifikasi tidak memblokir ganti
    # email (barisnya dihapus saat dikonfirmasi); tautan ganti email gugur setelah password diganti;
    # undangan tidak memberi satu user dua baris di satu rapat.
    "verify_name_is_escaped_in_email": ([reg(name='</p><a href="https://evil.example/login">Login ulang</a>')], None),
    "verify_change_over_unverified_squatter": ([
        Req("PATCH", ME, as_user="budi", json={"email": BELUM.mail}), confirm_from_mail(BELUM.mail)], None),
    "verify_change_link_dies_after_password_reset": ([
        Req("PATCH", ME, as_user="budi", json={"email": "budi.baru@example.com"}),
        Req("POST", "/api/v1/auth/reset-password/confirm", json={
            "token": create_password_reset_token(BUDI.id, hashed("rahasia123")), "new_password": "password-baru"}),
        confirm_from_mail("budi.baru@example.com")], None),
    "verify_invite_no_second_row_for_same_user": ([
        Req("PATCH", f"/api/v1/meetings/{sid('m1')}", as_user="org",
            json={"participant_emails": [BUDI.mail, "budi.baru@example.com"]})],
        lambda db: (add_meeting(db, "m1", ORG, [BUDI]),
                    db.execute(text("UPDATE users SET email = 'budi.baru@example.com' WHERE id = :i"), {"i": BUDI.id}))),
    # perbaikan review (pre-account hijacking): konfirmasi butuh password akun, jadi korban yang mengklik
    # tautan dari pendaftaran penyerang tidak mengaktifkan akun berpassword penyerang.
    "verify_victim_cannot_activate_attackers_account": ([
        reg(password="penyerang1"), confirm_from_mail(BARU, password="milikku123"), login(password="penyerang1"),
        reg(password="milikku123"), confirm_from_mail(BARU, password="milikku123"), login(password="milikku123")],
        None),
    "verify_change_wrong_password_400": ([
        Req("PATCH", ME, as_user="budi", json={"email": "korban@example.com"}),
        confirm_from_mail("korban@example.com", password="bukan-password"), Req("GET", ME, as_user="budi")], None),
    "verify_confirm_password_validation_422": ([
        Req("POST", CONFIRM, json={"token": "x"}), Req("POST", CONFIRM, json={"token": "x", "password": 12}),
        Req("POST", CONFIRM, json={"password": None})], None),
    "verify_stale_link_wins_over_wrong_password": ([confirm(belum_token(), password="salah"),
                                                   confirm(belum_token(email="lain@example.com"), password="salah")],
                                                  None),
    "verify_google_only_cannot_change_email": ([
        Req("PATCH", ME, as_user="gugel", json={"email": "gugel.baru@example.com"}),
        Req("PATCH", ME, as_user="gugel", json={"email": "gugel@example.com", "job_title": "Desainer"})], None),
}

GINA = U("gina", email="gina@example.com", name="Gina Penyerobot", verified=False)
GUGEL = U("gugel", email="gugel@example.com", name="Gugel", password=None)
EXTRA_USERS = {"verify_google_takeover": [GINA], "verify_google_only_cannot_change_email": [GUGEL]}


@pytest.mark.parametrize("name", list(CASES))
def test_verify_email(http, db, name):
    reqs, setup = CASES[name]
    users = USERS + EXTRA_USERS.get(name, [])
    check(http, db, users, reqs, setup)
