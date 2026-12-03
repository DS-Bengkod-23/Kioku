"""Paritas kelompok `profile`: GET/PATCH /auth/me, POST/DELETE /auth/me/avatar."""
import base64
import json
from pathlib import Path

import pytest

from helpers import U, Req, assert_parity, next_ip, put_object, send, sid, truncate_all

ME = "/api/v1/auth/me"
AVATAR = "/api/v1/auth/me/avatar"
ALICE = U("alice", email="alice@example.com", name="Alice", job_title="Dosen", bio="Halo")
BOB = U("bob", email="bob@example.com")
OLD_KEY = f"avatars/{sid('alice')}/lama.png"
WITH_AVATAR = U("alice", email="alice@example.com", name="Alice", avatar_object_key=OLD_KEY)

PIL = json.loads(Path("/app/parity/oracle/oracle.json").read_text())["pil"]
IMG = {name: base64.b64decode(c["data"]) for name, c in PIL.items()}


def natural_ext(name: str) -> str:
    return "jpg" if name.startswith("jpeg") else "webp" if name.startswith("webp") else "png"


def put_old_avatar(_db):
    put_object(OLD_KEY, IMG["png_rgb"])


ME_CASES = {
    "get_ok": ([ALICE], Req("GET", ME, as_user="alice")),
    "get_no_auth": ([ALICE], Req("GET", ME)),
    "get_bad_scheme": ([ALICE], Req("GET", ME, headers={"authorization": "Basic abc"})),
    "get_garbage_token": ([ALICE], Req("GET", ME, headers={"authorization": "Bearer abc"})),
    "get_suspended": ([U("alice", suspended=True)], Req("GET", ME, as_user="alice")),
    "get_unknown_user": ([ALICE], Req("GET", ME, as_user="ghost")),
    "get_with_avatar": ([WITH_AVATAR], Req("GET", ME, as_user="alice")),
    "get_admin_role": ([U("alice", role="superadmin")], Req("GET", ME, as_user="alice")),
    "patch_partial": ([ALICE], Req("PATCH", ME, json={"department": "TI", "bio": None}, as_user="alice")),
    "patch_all": ([ALICE], Req("PATCH", ME, json={"name": "A2", "email": "a2@example.com", "job_title": "",
                                                    "department": "X", "bio": "日本"}, as_user="alice")),
    "patch_empty": ([ALICE], Req("PATCH", ME, json={}, as_user="alice")),
    "patch_name_null": ([ALICE], Req("PATCH", ME, json={"name": None}, as_user="alice")),
    "patch_email_null": ([ALICE], Req("PATCH", ME, json={"email": None}, as_user="alice")),
    "patch_email_taken": ([ALICE, BOB], Req("PATCH", ME, json={"email": "bob@example.com"}, as_user="alice")),
    "patch_email_same": ([ALICE], Req("PATCH", ME, json={"email": "alice@example.com"}, as_user="alice")),
    "patch_email_case": ([ALICE, BOB], Req("PATCH", ME, json={"email": "BOB@example.com"}, as_user="alice")),
    "patch_role_ignored": ([ALICE], Req("PATCH", ME, json={"role": "superadmin"}, as_user="alice")),
    "patch_wrong_types": ([ALICE], Req("PATCH", ME, json={"name": 1, "bio": []}, as_user="alice")),
    "patch_bad_json_before_auth": ([ALICE], Req("PATCH", ME, content=b"{bad", headers={"content-type": "application/json"})),
    "patch_bad_body_after_auth": ([ALICE], Req("PATCH", ME, json={"name": 1})),
    "patch_array_body": ([ALICE], Req("PATCH", ME, json=[1], as_user="alice")),
    "patch_nul_name": ([ALICE], Req("PATCH", ME, json={"name": "a\x00b"}, as_user="alice")),
    "delete_avatar_none": ([ALICE], Req("DELETE", AVATAR, as_user="alice")),
    "delete_avatar_no_auth": ([ALICE], Req("DELETE", AVATAR)),
}


@pytest.mark.parametrize("name", list(ME_CASES))
def test_me_parity(http, db, name):
    seeds, req = ME_CASES[name]
    assert_parity(http, db, seeds, req)


def test_delete_avatar_existing(http, db):
    assert_parity(http, db, [WITH_AVATAR], Req("DELETE", AVATAR, as_user="alice"), setup=put_old_avatar)


AVATAR_CASES = []
for img in IMG:
    AVATAR_CASES.append((img, f"foto.{natural_ext(img)}"))
for img in ["png_rgb", "jpeg_baseline", "webp_lossy", "gif", "jpeg_mpo"]:
    AVATAR_CASES += [(img, "foto.png"), (img, "foto.JPEG")]
AVATAR_CASES += [("png_rgb", n) for n in ["IMG.PNG", "noext", "", "a.tar.png", "C:\\x\\a.png", ".png", "foto.gif",
                                            "foto.png.exe", "fötö.png"]]


@pytest.mark.parametrize("img,filename", AVATAR_CASES)
def test_avatar_corpus_matches(http, db, img, filename):
    req = Req("POST", AVATAR, files={"file": (filename, IMG[img], "image/png")}, as_user="alice")
    assert_parity(http, db, [WITH_AVATAR], req, setup=put_old_avatar)


def multipart(parts: list[tuple[str, bytes]], boundary="xYz") -> bytes:
    body = b""
    for headers, data in parts:
        body += f"--{boundary}\r\n{headers}\r\n\r\n".encode("latin-1") + data + b"\r\n"
    return body + f"--{boundary}--\r\n".encode()


MP = "multipart/form-data; boundary=xYz"
FILE_HDR = 'Content-Disposition: form-data; name="file"; filename="a.png"\r\nContent-Type: image/png'
FORM_CASES = {
    "no_file_field": ([("Content-Disposition: form-data; name=\"x\"", b"1")], MP),
    "file_as_text": ([("Content-Disposition: form-data; name=\"file\"", b"abc")], MP),
    "file_empty_text": ([("Content-Disposition: form-data; name=\"file\"", b"")], MP),
    "two_files_last_wins": ([(FILE_HDR, b"bukan gambar"), (FILE_HDR, IMG["png_rgb"])], MP),
    "text_after_file": ([(FILE_HDR, IMG["png_rgb"]), ("Content-Disposition: form-data; name=\"file\"", b"x")], MP),
    "no_name": ([("Content-Disposition: form-data; filename=\"a.png\"", IMG["png_rgb"])], MP),
    "no_disposition": ([("Content-Type: image/png", IMG["png_rgb"])], MP),
    "filename_star": ([("Content-Disposition: form-data; name=\"file\"; filename*=UTF-8''f%C3%B6.png", IMG["png_rgb"])], MP),
    "empty_filename": ([("Content-Disposition: form-data; name=\"file\"; filename=\"\"", IMG["png_rgb"])], MP),
    "big_text_field": ([("Content-Disposition: form-data; name=\"note\"", b"a" * (1024 * 1024 + 1)), (FILE_HDR, IMG["png_rgb"])], MP),
    "missing_boundary": ([(FILE_HDR, IMG["png_rgb"])], "multipart/form-data"),
    "quoted_boundary": ([(FILE_HDR, IMG["png_rgb"])], 'multipart/form-data; boundary="xYz"'),
    "mixed_case_type": ([(FILE_HDR, IMG["png_rgb"])], "Multipart/Form-Data; boundary=xYz"),
    "mixed_case_type_no_params": ([(FILE_HDR, IMG["png_rgb"])], "Multipart/Form-Data"),
    "boundary_param_case": ([(FILE_HDR, IMG["png_rgb"])], "multipart/form-data; Boundary=xYz"),
    "json_type": ([(FILE_HDR, IMG["png_rgb"])], "application/json"),
    "urlencoded": (None, "application/x-www-form-urlencoded"),
    "no_content_type": ([(FILE_HDR, IMG["png_rgb"])], None),
}


@pytest.mark.parametrize("name", list(FORM_CASES))
def test_avatar_form_edge_cases(http, db, name):
    parts, ctype = FORM_CASES[name]
    body = b"file=abc&x=1" if parts is None else multipart(parts)
    headers = {} if ctype is None else {"content-type": ctype}
    assert_parity(http, db, [ALICE], Req("POST", AVATAR, content=body, headers=headers, as_user="alice"))


RAW_FULL = multipart([(FILE_HDR, IMG["png_rgb"])])
RAW_CASES = {
    "preamble": b"junk\r\n" + RAW_FULL,
    "lf_only": RAW_FULL.replace(b"\r\n", b"\n"),
    "bad_header_line": RAW_FULL.replace(b"Content-Type: image/png", b"NoColonHeader"),
    "no_closing_dash": RAW_FULL.replace(b"--xYz--", b"--xYz"),
    "no_final_crlf": RAW_FULL[:-2],
    "cut_in_data": RAW_FULL[:-40],
    "cut_in_headers": RAW_FULL[:30],
    "only_boundary": b"--xYz\r\n",
    "garbage": b"hello world",
    "only_closing": b"--xYz--\r\n",
    "boundary_then_space": b"--xYz \r\n" + RAW_FULL[7:],
    "empty": b"",
}


@pytest.mark.parametrize("name", list(RAW_CASES))
def test_avatar_raw_multipart(http, db, name):
    assert_parity(http, db, [ALICE], Req("POST", AVATAR, content=RAW_CASES[name], headers={"content-type": MP}, as_user="alice"))


def test_avatar_form_parse_error_before_auth(http, db):
    body = multipart([(FILE_HDR, IMG["png_rgb"])])[:-10]  # tanpa boundary penutup
    assert_parity(http, db, [ALICE], Req("POST", AVATAR, content=body, headers={"content-type": MP}))


def test_avatar_truncated_multipart_with_auth(http, db):
    body = multipart([(FILE_HDR, IMG["png_rgb"])])[:-10]
    assert_parity(http, db, [ALICE], Req("POST", AVATAR, content=body, headers={"content-type": MP}, as_user="alice"))


def test_avatar_oversize(http, db):
    big = IMG["png_rgb"] + b"\x00" * (5 * 1024 * 1024 + 1 - len(IMG["png_rgb"]))
    assert_parity(http, db, [WITH_AVATAR], Req("POST", AVATAR, files={"file": ("a.png", big, "image/png")}, as_user="alice"),
                  setup=put_old_avatar)
    exact = IMG["png_rgb"] + b"\x00" * (5 * 1024 * 1024 - len(IMG["png_rgb"]))
    assert_parity(http, db, [ALICE], Req("POST", AVATAR, files={"file": ("a.png", exact, "image/png")}, as_user="alice"))


def test_avatar_large_streamed_upload_rejected(http, db):
    """200 MB lewat stream tanpa content-length: harus 400 yang sama, gateway tidak memuatnya ke RAM."""
    from helpers import seed

    def gen():
        yield b"--xYz\r\n" + FILE_HDR.encode() + b"\r\n\r\n" + IMG["png_rgb"]
        chunk = b"\x00" * (1024 * 1024)
        for _ in range(200):
            yield chunk
        yield b"\r\n--xYz--\r\n"

    results = {}
    for target in ("direct", "native"):
        truncate_all()
        seed(db, [ALICE])
        r = send(http[target], Req("POST", AVATAR, content=gen(), headers={"content-type": MP}, as_user="alice"), next_ip())
        results[target] = (r.status_code, r.content)
    assert results["native"] == results["direct"] == (400, b'{"detail":"Ukuran file melebihi 5MB"}')


def test_python_token_on_rust_profile(http, db):
    from helpers import seed

    truncate_all()
    seed(db, [ALICE])
    tok = send(http["direct"], Req("POST", "/api/v1/auth/login", json={"email": "alice@example.com", "password": "rahasia123"}),
               next_ip()).json()["access_token"]
    r = http["native"].get(ME, headers={"authorization": f"Bearer {tok}"})
    assert r.status_code == 200 and r.json()["email"] == "alice@example.com"
