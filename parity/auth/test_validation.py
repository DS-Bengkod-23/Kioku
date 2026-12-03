"""Paritas request berbentuk salah (422/400/500) untuk endpoint yang dijawab Rust.
Respons FastAPI asli adalah acuan; tidak ada perubahan DB yang diharapkan kecuali kasus sah."""
import pytest

from helpers import U, Req, assert_parity

ALICE = U("alice", email="alice@example.com")
J = {"content-type": "application/json"}

AUTH_PATHS = {
    "register": "/api/v1/auth/register",
    "login": "/api/v1/auth/login",
    "google": "/api/v1/auth/google",
    "reset": "/api/v1/auth/reset-password/confirm",
}

BODIES = [
    ("empty", b"", J),
    ("empty_no_ct", b"", {}),
    ("whitespace", b"   ", J),
    ("trailing_comma", b'{"email": "a@b.c",}', J),
    ("extra_data", b'{"email":"a"} x', J),
    ("array", b"[]", J),
    ("string", b'"s"', J),
    ("number", b"1", J),
    ("null", b"null", J),
    ("object_empty", b"{}", J),
    ("wrong_types", b'{"email":1,"password":null,"name":[],"id_token":{},"token":2.5,"new_password":true}', J),
    ("nan_echo", b'{"email":NaN}', J),
    ("inf_echo", b'{"email":1e400}', J),
    ("surrogate_echo", b'{"email":"\\ud800"}', J),
    ("dup_keys", b'{"email":"a","email":2}', J),
    ("big_int", b'{"email":123456789012345678901234567890}', J),
    ("bom", b'\xef\xbb\xbf{}', J),
    ("utf16", '{"email":"é"}'.encode("utf-16"), J),
    ("bad_utf8", b"\xff", J),
    ("deep", b"[" * 2000, J),
    ("text_plain", b'{"email":"a","password":"b"}', {"content-type": "text/plain"}),
    ("text_plain_bad_utf8", b"\xff\xfe", {"content-type": "text/plain"}),
    ("vnd_json", b'{"email":"nobody@example.com","password":"b","name":"n","id_token":"x","token":"x","new_password":"y"}',
     {"content-type": "application/vnd.api+json"}),
    ("form", b"email=a&password=b", {"content-type": "application/x-www-form-urlencoded"}),
    ("control_char", b'{"email":"a\x01b"}', J),
    ("bad_escape", b'{"email":"a\\qb"}', J),
    ("unterminated", b'{"email":"abc', J),
    ("missing_colon", b'{"email" "a"}', J),
    ("single_quotes", b"{'email':'a'}", J),
    ("unicode_echo", '{"email":"日本 😀","x":" "}'.encode(), J),
]


@pytest.mark.parametrize("endpoint", list(AUTH_PATHS))
@pytest.mark.parametrize("label,body,headers", BODIES, ids=[b[0] for b in BODIES])
def test_auth_malformed_bodies(http, db, endpoint, label, body, headers):
    assert_parity(http, db, [ALICE], Req("POST", AUTH_PATHS[endpoint], content=body, headers=headers))
