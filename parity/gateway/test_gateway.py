"""Paritas HTTP gateway Rust terhadap FastAPI langsung. Acuan selalu `direct`;
kalau test merah, perbaiki Rust, bukan test-nya."""
import io
import uuid
import wave

import pytest

from helpers import assert_same, make_meeting, send_raw_target

ALLOWED = "http://allowed.test"
EVIL = "http://jahat.test"

NATIVE_CASES = []
for _method, _path in [
    ("GET", "/health"),
    ("GET", "/api/v1/config"),
    ("GET", "/api/v1/config?x=1"),
    ("HEAD", "/health"),
    ("POST", "/health"),
    ("POST", "/api/v1/config"),
    ("GET", "/health/"),
    ("GET", "/api/v1/config/"),
]:
    for _origin in [None, ALLOWED, EVIL]:
        NATIVE_CASES.append((_method, _path, {"origin": _origin} if _origin else {}))
for _path in ["/api/v1/config", "/health"]:
    for _origin in [ALLOWED, EVIL]:
        NATIVE_CASES.append(("OPTIONS", _path, {"origin": _origin, "access-control-request-method": "GET"}))
    NATIVE_CASES.append(
        (
            "OPTIONS",
            _path,
            {
                "origin": ALLOWED,
                "access-control-request-method": "GET",
                "access-control-request-headers": "authorization,content-type",
            },
        )
    )
    NATIVE_CASES.append(("OPTIONS", _path, {"origin": ALLOWED, "access-control-request-method": "FOO"}))
    NATIVE_CASES.append(("OPTIONS", _path, {"access-control-request-method": "GET"}))  # tanpa Origin → 405


@pytest.mark.parametrize("method,path,headers", NATIVE_CASES, ids=lambda v: str(v))
def test_native_matches_direct(http, method, path, headers):
    direct = http["direct"].request(method, path, headers=headers)
    assert_same(direct, http["native"].request(method, path, headers=headers))
    assert_same(direct, http["proxy"].request(method, path, headers=headers))


@pytest.mark.parametrize(
    "method,path,headers",
    [
        ("GET", "/tidak-ada", {}),
        ("GET", "/docs", {}),
        ("GET", "/openapi.json", {}),
        ("GET", "/api/v1/auth/me", {}),
        ("GET", "/api/v1/auth/me", {"authorization": "Bearer bukan-token"}),
        ("GET", "/api/v1/check-in/%E2%9C%93", {}),
        ("GET", "/api/v1/meetings?search=%25rapat%25&page=1", {"origin": ALLOWED}),
        ("OPTIONS", "/api/v1/meetings", {"origin": ALLOWED, "access-control-request-method": "POST"}),
        ("OPTIONS", "/api/v1/meetings", {"origin": EVIL, "access-control-request-method": "POST"}),
    ],
    ids=lambda v: str(v),
)
def test_proxy_matches_direct(http, method, path, headers):
    assert_same(http["direct"].request(method, path, headers=headers), http["proxy"].request(method, path, headers=headers))


def test_proxy_authenticated_requests_match_direct(http, organizer):
    _, auth = organizer
    for path in ["/api/v1/auth/me", "/api/v1/meetings", "/api/v1/meetings/"]:
        assert_same(http["direct"].get(path, headers=auth), http["proxy"].get(path, headers=auth))


def test_proxy_keeps_raw_path(http):
    # httpx/reqwest akan menormalisasi `..`; gateway tidak boleh (FastAPI melihat path mentah).
    for target in ["/api/v1/../health", "/api/v1/config/../config"]:
        assert_same(send_raw_target(http["direct"], "GET", target), send_raw_target(http["proxy"], "GET", target))


def silent_wav(megabytes: int) -> bytes:
    rate = 16000
    buf = io.BytesIO()
    with wave.open(buf, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(rate)
        w.writeframes(b"\x00\x00" * (megabytes * 1024 * 1024 // 2))
    return buf.getvalue()


def test_proxy_large_upload_matches_direct(http, db, organizer):
    user, auth = organizer
    data = silent_wav(50)
    results = {}
    for target in ["direct", "proxy"]:
        meeting = make_meeting(db, user)
        resp = http[target].post(
            f"/api/v1/meetings/{meeting.id}/recording",
            headers=auth,
            files={"file": ("rapat.wav", data, "audio/wav")},
        )
        assert resp.status_code == 202, resp.text
        results[target] = (meeting.id, resp.json())

    volatile = {"id", "meeting_id", "file_url", "uploaded_at", "created_at", "updated_at"}
    shape = {t: {k: v for k, v in body.items() if k not in volatile} for t, (_, body) in results.items()}
    assert shape["proxy"] == shape["direct"]

    meeting_id = results["proxy"][0]
    via_proxy = http["proxy"].get(f"/api/v1/meetings/{meeting_id}/recording/audio", headers=auth)
    via_direct = http["direct"].get(f"/api/v1/meetings/{meeting_id}/recording/audio", headers=auth)
    assert via_proxy.status_code == 200
    assert via_proxy.content == data
    assert via_proxy.headers["content-length"] == str(len(data))
    assert_same(via_direct, via_proxy)


def test_proxy_raw_chunk_put(http, db, organizer):
    user, auth = organizer
    chunk = b"\x1a\x45\xdf\xa3" + uuid.uuid4().bytes * 512
    responses = {}
    for target in ["direct", "proxy"]:
        meeting = make_meeting(db, user)
        start = http[target].post(
            f"/api/v1/meetings/{meeting.id}/recording/sessions", headers=auth, json={"mime_type": "audio/webm"}
        )
        assert start.status_code == 201, start.text
        sid = start.json()["session_id"]
        base = f"/api/v1/meetings/{meeting.id}/recording/sessions/{sid}/chunks"
        first = http[target].put(f"{base}/0", headers={**auth, "content-type": "audio/webm"}, content=chunk)
        # Potongan kedua tanpa content-length (transfer chunked).
        second = http[target].put(
            f"{base}/1", headers={**auth, "content-type": "audio/webm"}, content=iter([chunk[:100], chunk[100:]])
        )
        responses[target] = (first.status_code, first.json(), second.status_code, second.json())
    assert responses["direct"] == (200, {"chunk_count": 1}, 200, {"chunk_count": 2})
    assert responses["proxy"] == responses["direct"]


def _login(client, xff=None):
    headers = {"x-forwarded-for": xff} if xff else {}
    return client.post("/api/v1/auth/login", json={"email": "tidak@ada.test", "password": "salah"}, headers=headers)


def test_direct_api_trusts_forwarded_for(http):
    # FastAPI (FORWARDED_ALLOW_IPS=*) menghitung rate limit per IP dari X-Forwarded-For.
    statuses = [_login(http["direct"], "192.0.2.1").status_code for _ in range(11)]
    assert statuses[-1] == 429, statuses
    assert _login(http["direct"], "192.0.2.2").status_code != 429


def test_spoofed_xff_is_ignored_by_gateway(http):
    # Harus test TERAKHIR: menghabiskan kuota login IP container test selama 1 menit.
    # Gateway menimpa X-Forwarded-For buatan klien, jadi IP acak tidak memberi kuota baru.
    statuses = [_login(http["proxy"], f"198.51.100.{i}").status_code for i in range(11)]
    assert statuses[-1] == 429, statuses
