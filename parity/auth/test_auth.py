"""Paritas kelompok `auth`: register, login, login Google, konfirmasi reset password."""
import pytest

from app.services.auth import create_password_reset_token, verify_password
from helpers import U, Req, assert_parity, google_token, hashed, next_ip, send, sid, access_token_for

REGISTER = "/api/v1/auth/register"
LOGIN = "/api/v1/auth/login"
GOOGLE = "/api/v1/auth/google"
RESET = "/api/v1/auth/reset-password/confirm"

ALICE = U("alice", email="alice@example.com", name="Alice")


def reg(email="baru@example.com", name="Baru", password="rahasia123"):
    return Req("POST", REGISTER, json={"name": name, "email": email, "password": password})


def login(email, password="rahasia123"):
    return Req("POST", LOGIN, json={"email": email, "password": password})


CASES = {
    "register_ok": ([], reg()),
    "register_duplicate": ([ALICE], reg(email="alice@example.com")),
    "register_case_differs": ([ALICE], reg(email="Alice@example.com")),
    "register_empty_strings": ([], reg(email="", name="", password="")),
    "register_unicode": ([], reg(email="ñandú@example.com", name="Ñandú 日本", password="pässwörd-日本")),
    "register_nul_password": ([], reg(password="a\x00b")),
    "register_nul_email": ([], reg(email="a\x00b@example.com")),
    "register_long_password": ([], reg(password="a" * 80)),
    "login_ok": ([ALICE], login("alice@example.com")),
    "login_wrong_password": ([ALICE], login("alice@example.com", "salah")),
    "login_unknown_email": ([ALICE], login("nobody@example.com")),
    "login_case_differs": ([ALICE], login("ALICE@example.com")),
    "login_google_account": ([U("gina", password=None, auth_provider="google", google_sub="g-1")], login("gina@example.com")),
    "login_empty_hash": ([U("eve", raw_hash="")], login("eve@example.com")),
    "login_malformed_hash": ([U("eve", raw_hash="x")], login("eve@example.com")),
    "login_nul_password": ([ALICE], login("alice@example.com", "a\x00b")),
    "login_suspended_still_gets_token": ([U("sus", suspended=True)], login("sus@example.com")),
    "login_long_password_truncated": ([U("long", password="a" * 72)], login("long@example.com", "a" * 72 + "beda")),
    "google_new_user": ([], Req("POST", GOOGLE, json={"id_token": google_token()})),
    "google_links_by_email": ([U("gina", email="gina@example.com")], Req("POST", GOOGLE, json={"id_token": google_token()})),
    "google_existing_sub": (
        [U("gina2", email="lain@example.com", password=None, auth_provider="google", google_sub="g-123")],
        Req("POST", GOOGLE, json={"id_token": google_token()}),
    ),
    "google_sub_wins_over_email": (
        [U("bysub", email="x@example.com", google_sub="g-123"), U("byemail", email="gina@example.com")],
        Req("POST", GOOGLE, json={"id_token": google_token()}),
    ),
    "google_unverified": ([], Req("POST", GOOGLE, json={"id_token": google_token(email_verified=False)})),
    "google_verified_string_false": ([], Req("POST", GOOGLE, json={"id_token": google_token(email_verified="false")})),
    "google_verified_missing": ([], Req("POST", GOOGLE, json={"id_token": google_token(email_verified=...)})),
    "google_wrong_audience": ([], Req("POST", GOOGLE, json={"id_token": google_token(aud="other")})),
    "google_expired": ([], Req("POST", GOOGLE, json={"id_token": google_token(exp=1000)})),
    "google_wrong_issuer": ([], Req("POST", GOOGLE, json={"id_token": google_token(iss="evil.example")})),
    "google_garbage_token": ([], Req("POST", GOOGLE, json={"id_token": "a.b.c"})),
    "google_missing_email": ([], Req("POST", GOOGLE, json={"id_token": google_token(email=...)})),
    "google_missing_name_uses_email": ([], Req("POST", GOOGLE, json={"id_token": google_token(name=...)})),
    "google_null_name_conflict": ([], Req("POST", GOOGLE, json={"id_token": google_token(name=None)})),
    "google_suspended_still_gets_token": (
        [U("gs", email="gina@example.com", suspended=True)],
        Req("POST", GOOGLE, json={"id_token": google_token()}),
    ),
    "reset_access_token_rejected": (
        [ALICE],
        Req("POST", RESET, json={"token": access_token_for(sid("alice")), "new_password": "baru12345"}),
    ),
    "reset_garbage_token": ([ALICE], Req("POST", RESET, json={"token": "abc", "new_password": "baru12345"})),
    "reset_unknown_user": (
        [ALICE],
        Req("POST", RESET, json={"token": create_password_reset_token(sid("ghost"), hashed("rahasia123")), "new_password": "baru12345"}),
    ),
}


@pytest.mark.parametrize("name", list(CASES))
def test_auth_parity(http, db, name):
    seeds, req = CASES[name]
    assert_parity(http, db, seeds, req)


def test_reset_confirm_ok_then_single_use(http, db):
    """Token reset hanya sekali pakai: percobaan kedua 400 (password sudah berganti)."""
    tok = create_password_reset_token(sid("alice"), hashed("rahasia123"))
    reqs = [Req("POST", RESET, json={"token": tok, "new_password": "baru12345"}),
            Req("POST", RESET, json={"token": tok, "new_password": "lagi67890"})]
    assert_parity(http, db, [ALICE], reqs)


def test_reset_token_expired(http, db):
    from datetime import datetime, timedelta, timezone

    from jose import jwt

    from app.config import settings

    tok = jwt.encode({"sub": str(sid("alice")), "purpose": "password_reset", "pwd": "0" * 16,
                      "exp": datetime.now(timezone.utc) - timedelta(minutes=1)}, settings.JWT_SECRET_KEY, algorithm="HS256")
    assert_parity(http, db, [ALICE], Req("POST", RESET, json={"token": tok, "new_password": "x"}))


def test_tokens_cross_engine(http, db):
    """Token dari login Rust dipakai ke endpoint Python (meeting, profil) dan sebaliknya."""
    from helpers import seed, truncate_all

    truncate_all()
    seed(db, [ALICE])
    ip = next_ip()
    rust_token = send(http["native"], login("alice@example.com"), ip).json()["access_token"]
    for path in ("/api/v1/auth/me", "/api/v1/meetings/"):
        r = http["direct"].get(path, headers={"authorization": f"Bearer {rust_token}"})
        assert r.status_code == 200, (path, r.text)
    py_token = send(http["direct"], login("alice@example.com"), next_ip()).json()["access_token"]
    r = http["native"].get("/api/v1/meetings/", headers={"authorization": f"Bearer {py_token}"})
    assert r.status_code == 200, r.text


@pytest.mark.parametrize("make,use", [("native", "direct"), ("direct", "native")])
def test_register_on_one_engine_login_on_other(http, db, make, use):
    from helpers import truncate_all

    truncate_all()
    for pw in ["pässwörd-日本", "a" * 80]:
        email = f"x{len(pw)}@example.com"
        r = send(http[make], reg(email=email, password=pw), next_ip())
        assert r.status_code == 201, r.text
        r = send(http[use], login(email, pw), next_ip())
        assert r.status_code == 403, r.text  # belum klik tautan verifikasi
        db.execute(__import__("sqlalchemy").text("UPDATE users SET email_verified_at = now() WHERE email=:e"), {"e": email})
        db.commit()
        r = send(http[use], login(email, pw), next_ip())
        assert r.status_code == 200, r.text
        stored = db.execute(__import__("sqlalchemy").text("SELECT password_hash FROM users WHERE email=:e"), {"e": email}).scalar()
        db.rollback()
        assert verify_password(pw, stored)


def test_purpose_tokens_rejected_everywhere(http, db):
    from app.services.auth import create_calendar_state_token
    from helpers import seed, truncate_all

    truncate_all()
    seed(db, [ALICE])
    for tok in (create_password_reset_token(sid("alice"), hashed("rahasia123")), create_calendar_state_token(sid("alice"))):
        for target in ("direct", "native"):
            r = http[target].get("/api/v1/auth/me", headers={"authorization": f"Bearer {tok}"})
            assert (r.status_code, r.json()) == (401, {"detail": "Token tidak valid atau sudah expired"}), target


def test_rate_limit_sequence_matches(http, db):
    """10 per menit per IP per endpoint; 422 tidak dihitung; register punya kantong sendiri."""
    from helpers import seed, truncate_all

    results = {}
    for target in ("direct", "native"):
        truncate_all()
        seed(db, [ALICE])
        ip = next_ip()
        seq = [send(http[target], Req("POST", LOGIN, json={"email": "x"}), ip) for _ in range(3)]
        seq += [send(http[target], login("alice@example.com", "salah"), ip) for _ in range(11)]
        seq.append(send(http[target], reg(email="rl@example.com"), ip))
        results[target] = ([r.status_code for r in seq], seq[13].content, seq[13].headers.get("content-type"))
    assert results["direct"][0] == [422] * 3 + [401] * 10 + [429] + [201]
    assert results["native"] == results["direct"]


def test_harness_detects_difference(http, db):
    """Pembanding harus peka: dua request yang hasilnya beda tidak boleh dianggap sama."""
    from helpers import run_on

    ok = run_on(http["direct"], db, [ALICE], [login("alice@example.com")])
    bad = run_on(http["direct"], db, [ALICE], [login("alice@example.com", "salah")])
    assert ok != bad
    assert run_on(http["direct"], db, [ALICE], [login("alice@example.com")]) == ok
