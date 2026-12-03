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


ADMIN = U("actor", role="superadmin")
UUID_FORMS = ["abc", "%7B6f1c2d3e-4a5b-4c6d-8e7f-0123456789ab%7D", "6F1C2D3E-4A5B-4C6D-8E7F-0123456789AB",
              "6f1c2d3e4a5b4c6d8e7f0123456789ab", "urn:uuid:6f1c2d3e-4a5b-4c6d-8e7f-0123456789ab",
              "6f1c2d3e-4a5b-4c6d-8e7f-0123456789ab0", "6f1c2d3ex4a5b-4c6d-8e7f-0123456789ab", "%C3%A9"]


@pytest.mark.parametrize("auth", [True, False])
@pytest.mark.parametrize("raw", UUID_FORMS)
@pytest.mark.parametrize("method,template,body", [
    ("PATCH", "/api/v1/admin/users/{}/suspend", None),
    ("PATCH", "/api/v1/admin/users/{}/role", {"role": "Admin"}),
    ("POST", "/api/v1/admin/meetings/{}/access-requests", {}),
    ("DELETE", "/api/v1/admin/recordings/{}", None),
])
def test_admin_path_and_body_validation(http, db, auth, raw, method, template, body):
    req = Req(method, template.format(raw), json=body, as_user="actor" if auth else None)
    assert_parity(http, db, [ADMIN], req)


@pytest.mark.parametrize("query", ["?limit=0", "?limit=201", "?limit=abc", "?limit=%20%2B5%20", "?limit=5.0", "?limit=1_0",
                                   "?offset=-1&limit=x", "?limit=5&limit=7", "?limit=99999999999999999999999"])
@pytest.mark.parametrize("auth", [True, False])
def test_audit_logs_query_validation(http, db, query, auth):
    assert_parity(http, db, [ADMIN], Req("GET", f"/api/v1/admin/audit-logs{query}", as_user="actor" if auth else None))


@pytest.mark.parametrize("body", [b"", b"{bad", b"[]", b'{"role":null}', b'{"role":"superadmin"}'])
def test_role_body_variants(http, db, body):
    from helpers import sid as _sid

    req = Req("PATCH", f"/api/v1/admin/users/{_sid('actor')}/role", content=body, headers=J, as_user="actor")
    assert_parity(http, db, [ADMIN], req)
