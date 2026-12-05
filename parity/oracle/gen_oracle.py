"""Hasilkan oracle.json: perilaku Python 3.11 asli yang harus ditiru worker Rust persis.

Jalankan di image celery-worker (Python yang sama dengan production):
    docker compose run --rm --no-deps -v ./parity:/app/parity celery-worker \
        python /app/parity/oracle/gen_oracle.py
Hasilnya di-commit; test Rust (pycompat) membacanya.
"""
import base64
import json
import random
import tempfile
from datetime import date
from pathlib import Path

OUT = Path(__file__).with_name("oracle.json")


def round2_cases() -> list:
    xs = [0.0, 0.5, 0.125, 0.375, 0.625, 2.675, 1.005, 1.015, 1.025, 0.045, 123.455, 1e-9, 0.004999999,
          0.005, 0.015, 0.025, 0.035, 2.0257731958762886, 0.6391752577319587, 1.5257731958762886,
          7199.995, 3599.125, 0.1 + 0.2, 1 / 3, 2 / 3, 10.0 / 6]
    rng = random.Random(20261202)
    xs += [rng.uniform(0, 7200) for _ in range(400)]
    xs += [round(rng.uniform(0, 100), 3) for _ in range(200)]  # banyak kasus tepat-setengah di desimal ke-3
    xs += [k / 1000 for k in range(0, 2000, 5)]
    return [[repr(x), repr(round(x, 2))] for x in xs]


def fromisoformat_cases() -> list:
    strings = [
        "2026-12-10", "20261211", "2026-W50", "2026W50", "2026-W50-3", "2026W503", "2026-W53-1", "2020-W53-7",
        "2026-02-29", "2024-02-29", "2026-13-01", "2026-00-10", "2026-12-32", "0000-01-01", "0001-01-01",
        "9999-12-31", "2026-1-1", "2026-12-1", "2026/12/10", "2026-12-10T10:00", "10-12-2026", "minggu depan",
        "", "2026", "202612", "2026-12", "2026-1210", "202612-10", "2026-W5-1", "2026-W00-1", "2026-W01-0",
        "2026-W01-8", "2026W01-1", "2026-W011", "２０２６-12-10", "2026-12-1a", "+026-12-10", " 026-12-10",
        "2026-12-10 ", "2_26-12-10", "2026-ab-10", "2026-W1a-1", "2026-12-10Z", "1999-W52-7",
    ]
    out = []
    for s in strings:
        try:
            out.append([s, date.fromisoformat(s).isoformat()])
        except ValueError:
            out.append([s, None])
    return out


def strip_cases() -> list:
    chars = ["\t", "\n", "\x0b", "\x0c", "\r", "\x1c", "\x1d", "\x1e", "\x1f", " ", "\x85", "\xa0", " ",
             " ", " ", " ", "​", " ", " ", " ", " ", "　", "﻿", "\x00"]
    out = [[f"{c}x{c}", f"{c}x{c}".strip()] for c in chars]
    out += [["  a b  ", "  a b  ".strip()], ["", ""], ["   ", ""], ["é—ok", "é—ok"]]
    return out


def format_cases() -> list:
    templates = ["{a}", "{{a}}", "x{a}y{b}z", "{a}{{", "}}{a}", "{{{a}}}", "no fields", "{a}{a}",
                 "{ a}", "{c}", "{", "}", "a{b", "{a}}", "{{}}", "{}"]
    kwargs = {"a": "A{b}", "b": "B}}"}
    out = []
    for t in templates:
        try:
            out.append([t, t.format(**kwargs)])
        except (KeyError, IndexError, ValueError) as e:
            out.append([t, {"error": type(e).__name__}])
    return out


def newline_cases() -> list:
    raw = ["a\r\nb", "a\rb", "a\nb", "a\r\n\r\nb\r", "\r\n", "x\n\ry"]
    out = []
    with tempfile.TemporaryDirectory() as d:
        for i, r in enumerate(raw):
            p = Path(d) / f"{i}.txt"
            p.write_bytes(r.encode())
            out.append([r, p.read_text(encoding="utf-8")])
    return out


def _canon(v):
    """Bentuk netral nilai hasil json.loads, supaya Rust bisa membandingkan tipe Python persis
    (int vs float, urutan & duplikat key). Lone surrogate diganti U+FFFD + tanda `sur`,
    karena oracle.json (dibaca serde_json) tidak boleh berisi surrogate tunggal."""
    if v is None or isinstance(v, bool):
        return v
    if isinstance(v, int):
        return {"int": str(v)}
    if isinstance(v, float):
        return {"float": repr(v)}
    if isinstance(v, str):
        sur = any(0xD800 <= ord(c) <= 0xDFFF for c in v)
        return {"str": "".join("�" if 0xD800 <= ord(c) <= 0xDFFF else c for c in v), "sur": sur}
    if isinstance(v, list):
        return [_canon(x) for x in v]
    return {"dict": [[_canon(k), _canon(x)] for k, x in v.items()]}


def json_loads_cases() -> list:
    """json.loads(bytes) seperti Starlette `request.json()`, lalu json.dumps seperti JSONResponse."""
    docs = [
        b'{"email":"a@b.c","password":"x"}', b'{"email": "a@b.c",}', b"", b"   ", b"[]", b"{}", b'"s"',
        b"NaN", b"[NaN, Infinity, -Infinity]", b"-Infinit", b"Infinit", b"Na", b"1e400", b"-1e400", b"-0",
        b"-0.0", b"1.0", b"1E5", b"1e5", b"1e", b"1e+", b"1.", b".5", b"01", b"-", b"-a", b"+1", b"9" * 4300,
        b"9" * 4301, b"-" + b"9" * 4301, b'{"a":1,"a":2,"b":3}', b'\xef\xbb\xbf{"a":1}', b'\xef\xbb\xbf\xef\xbb\xbf{}',
        '{"a":"é"}'.encode("utf-16-le"), '{"a":"é"}'.encode("utf-16-be"), '{"a":"é"}'.encode("utf-16"),
        '{"a":"é"}'.encode("utf-32"), '{"a":"é"}'.encode("utf-32-le"), '{"a":"é"}'.encode("utf-32-be"),
        '"😀"'.encode("utf-16-le"), b"\x7b\x00\x00", b"{\x00", b'{"a":"\xff"}', b'"\xc3"', b'"\xc0\xaf"',
        b'"\xed\xa0\x80"', b'"\xed\xa0\xbd\xed\xb8\x80"', b'"\xf4\x90\x80\x80"', b'"\\ud800"', b'"\\ud83d\\ude00"',
        b'"\\uD83D\\uDE00"', b'"\\ud800\\u0041"', b'"\\ud800\\x"', b'"\\ud800\\', b'"\\ud800\\u00"', b'"\\ud800\\u00g1"',
        b'"\\uDFFF"', b'"a\x01b"', b'"a\x1fb"', b'"a\x7fb"', b'"a\\qb"', b'"a\\', b'"\\u12"', b'"\\u1234"', b'"\\u12g4"',
        b'"\\u0041"x', b'"abc', b'"', b'{"a" 1}', b'{"a":1 "b":2}', b"{a:1}", b'{"a":}', b'{"a":', b'{"a"', b"{",
        b"[", b"[1,]", b"[1 2]", b"[1,", b'{"a":1,}', b'{"a":1}x', b'{"a":1} ', b'{"a":1}}', b"[1]]", b"1 2",
        b'\t\n\r {"a":[1,{"b":null}]} \r\n', b"\x0c{}", b"[" * 50 + b"]" * 50, b"[" * 100000, b'{"a":' * 100000,
        b"tru", b"true", b"nul", b"null", b"fals", b"[true,false,null]", b'"\\/\\b\\f\\n\\r\\t\\"\\\\"',
        b'"\x7f\xc2\x80\xe2\x80\xa8"', '"日本語 😀"'.encode(), b'{"":0}', b"1.5e-10", b"123456789012345678901234567890",
        b"0.1", b"-1e-7", b"1E+2", b"1e-2", b"0e0", b"1.5E", b'{"email":1}', b'{"x":[1.0,2.50,-0.0,1e16,1e-5]}',
        b'{"a":"\\u0000\\u001f\\u007f"}', b'{"\xc3\xa9":"\\u00e9"}', b'{"a":1, "b" : [ 1 , 2 ] }',
    ]
    out = []
    for doc in docs:
        try:
            v = json.loads(doc)
        except json.JSONDecodeError as e:
            out.append({"in": base64.b64encode(doc).decode(), "error": e.msg, "pos": e.pos})
            continue
        except (ValueError, RecursionError) as e:  # UnicodeDecodeError, batas digit int, nesting terlalu dalam
            out.append({"in": base64.b64encode(doc).decode(), "fatal": type(e).__name__})
            continue
        try:
            dumped = json.dumps(v, ensure_ascii=False, allow_nan=False, separators=(",", ":"))
            dumped.encode("utf-8")
        except (ValueError, UnicodeEncodeError):
            dumped = None
        out.append({"in": base64.b64encode(doc).decode(), "value": _canon(v), "dumps": dumped})
    return out


def float_repr_cases() -> list:
    xs = [0.0, -0.0, 1.0, -1.0, 0.1, 0.5, 2.5, 100.0, 1e-05, 0.0001, 0.00012, 1e-4 * 3, 1e16, 1e15, 9999999999999998.0,
          123456789012345680.0, 5e-324, 1.7976931348623157e308, 1 / 3, 2 / 3, 1e22, 1e21, 1.5e-10, 12345.678,
          0.1 + 0.2, 9007199254740993.0, 1234567890123456.7, 0.001, -2.5e-7, 3.0e100, 7199.99, 2.0, 1.25e-5]
    return [repr(x) for x in xs]


def isoformat_cases() -> list:
    from datetime import datetime, timezone
    from pydantic import TypeAdapter

    ta = TypeAdapter(datetime)
    stamps = [(2026, 12, 3, 4, 5, 12, 858123), (2026, 12, 3, 4, 5, 12, 0), (2026, 1, 9, 0, 0, 0, 400000),
              (1999, 12, 31, 23, 59, 59, 5), (2026, 12, 3, 4, 5, 12, 120)]
    out = []
    for s in stamps:
        dt = datetime(*s, tzinfo=timezone.utc)
        out.append([list(s), ta.dump_python(dt, mode="json")])
    return out


def url_cases() -> dict:
    """urllib.parse.unquote (path dari uvicorn) dan parse_qsl(keep_blank_values=True) (QueryParams Starlette)."""
    from urllib.parse import parse_qsl, unquote

    paths = ["/a%20b", "/%7Bx%7D", "/%zz", "/%4", "/%C3%A9", "/%C3", "/%ff%fe", "/a+b", "/%2F", "/%", "/%%41"]
    queries = ["limit=5", "limit=5&limit=7", "a", "a=", "=b", "a=1&&b=2", "a=%35", "a=+1+", "a=%2B", "a=%zz",
               "a=%C3", "a=1;b=2", "a=1=2", "%61=1", "", "&", "a=%ff"]
    return {
        "unquote": [[p, unquote(p)] for p in paths],
        "parse_qsl": [[q, [list(x) for x in parse_qsl(q, keep_blank_values=True)]] for q in queries],
    }


JWT_TEST_SECRET = "oracle-secret"
SAMPLE_HASH = "$2b$12$abcdefghijklmnopqrstuuABCDEFGHIJKLMNOPQRSTUVWXYZ01234"


def jwt_cases() -> dict:
    """python-jose 3.5: token yang dibuat backend (byte persis) dan hasil jwt.decode untuk token aneh.
    `exp` dibuat jauh dari batas (±10^9 / -10^4 detik dari sekarang) supaya hasilnya stabil kapan pun test jalan."""
    import base64 as b64
    import hashlib
    import hmac
    import time
    from datetime import datetime, timezone

    from jose import ExpiredSignatureError, JWTError, jwt

    from app.services.auth import password_fingerprint

    sub = "6f1c2d3e-4a5b-4c6d-8e7f-0123456789ab"
    encode = []
    for exp in [1700000000, 2000000000, 1764763512]:
        dt = datetime.fromtimestamp(exp, timezone.utc)
        encode.append({"kind": "access", "sub": sub, "exp": exp,
                       "token": jwt.encode({"sub": sub, "exp": dt}, JWT_TEST_SECRET, algorithm="HS256")})
        encode.append({"kind": "password_reset", "sub": sub, "exp": exp, "password_hash": SAMPLE_HASH,
                       "token": jwt.encode({"sub": sub, "purpose": "password_reset",
                                            "pwd": password_fingerprint(SAMPLE_HASH), "exp": dt},
                                           JWT_TEST_SECRET, algorithm="HS256")})

    now = int(time.time())
    future, past = now + 10**9, now - 10**4

    def enc(claims, secret=JWT_TEST_SECRET, alg="HS256"):
        return jwt.encode(claims, secret, algorithm=alg)

    def raw(header: bytes, payload: bytes, secret=JWT_TEST_SECRET):
        h = b64.urlsafe_b64encode(header).rstrip(b"=")
        p = b64.urlsafe_b64encode(payload).rstrip(b"=")
        sig = hmac.new(secret.encode(), h + b"." + p, hashlib.sha256).digest()
        return (h + b"." + p + b"." + b64.urlsafe_b64encode(sig).rstrip(b"=")).decode()

    good = enc({"sub": sub, "exp": future})
    tokens = [
        good, enc({"sub": sub}), enc({"sub": sub, "exp": past}), enc({"sub": sub, "exp": str(future)}),
        enc({"sub": sub, "exp": "soon"}), enc({"sub": sub, "exp": float(future) + 0.5}), enc({"sub": sub, "exp": None}),
        enc({"sub": sub, "exp": [1]}), enc({"sub": sub, "exp": True}), enc({"sub": sub, "exp": future, "nbf": future}),
        enc({"sub": sub, "exp": future, "nbf": past}), enc({"sub": sub, "exp": future, "nbf": "x"}),
        enc({"sub": sub, "exp": future, "iat": "x"}), enc({"sub": sub, "exp": future, "iat": None}),
        enc({"sub": sub, "exp": future, "iat": future}), enc({"sub": sub, "exp": future, "aud": "x"}),
        enc({"sub": 123, "exp": future}), enc({"exp": future}), enc({"sub": sub, "exp": future, "jti": 5}),
        enc({"sub": sub, "exp": future, "at_hash": "x"}), enc({"sub": sub, "exp": future, "iss": "anyone"}),
        enc({"sub": sub, "exp": future, "purpose": "password_reset"}), enc({"sub": sub, "exp": future}, secret="other"),
        enc({"sub": sub, "exp": future}, alg="HS512"), enc({"sub": sub, "exp": future, "exp2": " 5 "}),
        enc({"sub": sub, "exp": f" {future} "}), enc({"sub": sub, "exp": f"{future}_0"}),
        raw(b'{"alg":"none","typ":"JWT"}', b'{"sub":"x"}'), raw(b'{"typ":"JWT"}', b'{"sub":"x"}'),
        raw(b'{"alg":"HS256"}', b'[1,2]'), raw(b'[1]', b'{}'), raw(b'{"alg":"HS256"}', b'not json'),
        raw(b'{"alg":"HS256"}', b'{"sub":"x","sub":"y"}'), raw(b'{"alg":"HS256"}', b'{"exp":1e400}'),
        raw(b'{"alg":"HS256"}', b'{"exp":NaN}'), raw(b'{"alg":"HS256","kid":"k"}', b'{"sub":"x"}'),
        good + "=", good + "==", good[:-1], good.replace(".", "..", 1), "a.b", "abc", "", "a.b.c.d",
        good.rsplit(".", 1)[0] + ".", good + "x", good.upper(),
    ]
    decode = []
    for t in tokens:
        try:
            claims = jwt.decode(t, JWT_TEST_SECRET, algorithms=["HS256"])
            decode.append({"token": t, "result": "ok", "claims": _canon(claims)})
        except ExpiredSignatureError:
            decode.append({"token": t, "result": "expired"})
        except JWTError:
            decode.append({"token": t, "result": "invalid"})
        except Exception as e:  # noqa: BLE001 — di _decode_user_token jadi 500
            decode.append({"token": t, "result": "fatal", "exc": type(e).__name__})
    fingerprints = [[h, password_fingerprint(h)] for h in [SAMPLE_HASH, "", "x", "pässwörd-日本"]]
    return {"secret": JWT_TEST_SECRET, "encode": encode, "decode": decode, "fingerprints": fingerprints}


def bcrypt_cases() -> dict:
    """passlib CryptContext(schemes=["bcrypt"]) dengan bcrypt 4.0.1, persis seperti services/auth.py."""
    from passlib.context import CryptContext

    ctx = CryptContext(schemes=["bcrypt"], deprecated="auto")
    pwds = ["rahasia123", "pässwörd-日本", "a" * 72, "a" * 80, "😀" * 20, "", " spasi "]
    hashes = [[p, ctx.hash(p)] for p in pwds]
    verify = []
    for p, h in hashes:
        verify.append([p, h, ctx.verify(p, h)])
        verify.append([p + "x", h, ctx.verify(p + "x", h)])
    # password >72 byte: hanya 72 byte pertama yang dihitung
    verify.append(["a" * 72 + "beda", hashes[3][1], ctx.verify("a" * 72 + "beda", hashes[3][1])])
    oddballs = [
        ("pw", "x"), ("pw", ""), ("pw", "$2x$12$" + "a" * 53), ("pw", "$2b$12$short"),
        ("pw", hashes[0][1].replace("$2b$", "$2a$", 1)), ("rahasia123", hashes[0][1].replace("$2b$", "$2a$", 1)),
        ("rahasia123", hashes[0][1].replace("$2b$", "$2y$", 1)), ("a\x00b", hashes[0][1]),
        ("rahasia123", hashes[0][1][:-1]), ("rahasia123", hashes[0][1] + "x"), ("pw", "$2b$4$" + "a" * 53),
        ("pw", "$2b$03$" + "a" * 53),
    ]
    for p, h in oddballs:
        try:
            verify.append([p, h, ctx.verify(p, h)])
        except Exception as e:  # noqa: BLE001
            verify.append([p, h, {"error": type(e).__name__}])
    try:
        ctx.hash("a\x00b")
        nul_hash = "ok"
    except Exception as e:  # noqa: BLE001
        nul_hash = type(e).__name__
    h = ctx.handler("bcrypt")
    return {"verify": verify, "nul_hash": nul_hash, "default_rounds": h.default_rounds, "ident": h.default_ident}


GOOGLE_KEY = Path(__file__).with_name("google_test_key.pem")
GOOGLE_CERT = Path(__file__).with_name("google_test_cert.pem")
GOOGLE_KID = "parity-kid-1"
GOOGLE_CLIENT = "parity-client.apps.googleusercontent.com"


def _google_test_keypair():
    """Kunci RSA + sertifikat self-signed KHUSUS TEST (dipakai oracle dan server tiruan paritas).
    Dibuat sekali lalu di-commit supaya token di oracle tetap sah."""
    from datetime import datetime, timedelta, timezone

    from cryptography import x509
    from cryptography.hazmat.primitives import hashes, serialization
    from cryptography.hazmat.primitives.asymmetric import rsa
    from cryptography.x509.oid import NameOID

    if not GOOGLE_KEY.exists():
        key = rsa.generate_private_key(public_exponent=65537, key_size=2048)
        name = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, "kioku-parity-google-test")])
        now = datetime(2026, 1, 1, tzinfo=timezone.utc)
        cert = (x509.CertificateBuilder().subject_name(name).issuer_name(name).public_key(key.public_key())
                .serial_number(1).not_valid_before(now).not_valid_after(now + timedelta(days=36500))
                .sign(key, hashes.SHA256()))
        GOOGLE_KEY.write_bytes(key.private_bytes(serialization.Encoding.PEM, serialization.PrivateFormat.PKCS8,
                                                 serialization.NoEncryption()))
        GOOGLE_CERT.write_bytes(cert.public_bytes(serialization.Encoding.PEM))
    return GOOGLE_KEY.read_bytes(), GOOGLE_CERT.read_text()


def google_cases() -> dict:
    """google-auth 2.35: jwt.decode(token, certs, audience) + cek issuer, persis langkah verify_token setelah
    sertifikat diambil. Token ditandatangani kunci uji; iat/exp jauh dari batas supaya stabil."""
    import base64 as b64
    import time

    from cryptography.hazmat.primitives import hashes, serialization
    from cryptography.hazmat.primitives.asymmetric import padding
    from google.auth import exceptions as gexc
    from google.auth import jwt as gjwt
    from google.oauth2 import id_token as gid

    key_pem, cert_pem = _google_test_keypair()
    key = serialization.load_pem_private_key(key_pem, password=None)
    now = int(time.time())
    future, past = now + 10**9, now - 10**4

    def seg(obj) -> bytes:
        raw = obj if isinstance(obj, bytes) else json.dumps(obj, separators=(",", ":")).encode()
        return b64.urlsafe_b64encode(raw).rstrip(b"=")

    def sign(header, payload, signer=key) -> str:
        signed = seg(header) + b"." + seg(payload)
        sig = signer.sign(signed, padding.PKCS1v15(), hashes.SHA256())
        return (signed + b"." + b64.urlsafe_b64encode(sig).rstrip(b"=")).decode()

    other_key = __import__("cryptography.hazmat.primitives.asymmetric.rsa", fromlist=["rsa"]).generate_private_key(
        public_exponent=65537, key_size=2048)
    h = {"alg": "RS256", "kid": GOOGLE_KID, "typ": "JWT"}
    base = {"iss": "https://accounts.google.com", "aud": GOOGLE_CLIENT, "sub": "1234567890", "email": "a@b.c",
            "email_verified": True, "name": "Budi", "iat": past, "exp": future}
    variants = [
        ("valid", h, base), ("iss_plain", h, {**base, "iss": "accounts.google.com"}),
        ("iss_wrong", h, {**base, "iss": "https://evil.example"}), ("iss_missing", h, {k: v for k, v in base.items() if k != "iss"}),
        ("iss_list", h, {**base, "iss": ["accounts.google.com"]}),
        ("aud_wrong", h, {**base, "aud": "other"}), ("aud_list", h, {**base, "aud": [GOOGLE_CLIENT]}),
        ("aud_missing", h, {k: v for k, v in base.items() if k != "aud"}),
        ("expired", h, {**base, "exp": past}), ("iat_future", h, {**base, "iat": future}),
        ("iat_missing", h, {k: v for k, v in base.items() if k != "iat"}),
        ("exp_missing", h, {k: v for k, v in base.items() if k != "exp"}),
        ("iat_string", h, {**base, "iat": "1"}), ("exp_float", h, {**base, "exp": future + 0.5}),
        ("kid_unknown", {**h, "kid": "nope"}, base), ("kid_absent", {"alg": "RS256", "typ": "JWT"}, base),
        ("kid_empty", {**h, "kid": ""}, base), ("alg_hs256", {**h, "alg": "HS256"}, base),
        ("alg_missing", {"kid": GOOGLE_KID}, base), ("header_list", [1], base), ("payload_list", h, [1]),
    ]
    tokens = [(name, sign(hd, pl)) for name, hd, pl in variants]
    tokens.append(("wrong_key", sign(h, base, other_key)))
    good = tokens[0][1]
    tokens += [("tampered", good[:-6] + ("AAAAAA" if not good.endswith("AAAAAA") else "BBBBBB")),
               ("two_segments", good.rsplit(".", 1)[0]), ("four_segments", good + ".x"),
               ("padded", good + "=="), ("garbage", "a.b.c"), ("empty", "")]
    certs = {GOOGLE_KID: cert_pem}
    out = []
    for audience in [GOOGLE_CLIENT, ""]:
        for name, tok in tokens:
            try:
                info = gjwt.decode(tok, certs=certs, audience=audience, clock_skew_in_seconds=0)
                if info["iss"] not in gid._GOOGLE_ISSUERS:
                    raise gexc.GoogleAuthError("Wrong issuer")
                out.append({"name": name, "audience": audience, "token": tok, "result": "ok", "claims": _canon(info)})
            except (ValueError, gexc.GoogleAuthError):
                out.append({"name": name, "audience": audience, "token": tok, "result": "invalid"})
            except Exception as e:  # noqa: BLE001 — di authenticate_google jadi 500
                out.append({"name": name, "audience": audience, "token": tok, "result": "fatal", "exc": type(e).__name__})
    return {"kid": GOOGLE_KID, "cert": cert_pem, "cases": out}


def reset_email_case() -> dict:
    """Email reset password asli dari services/email.py, ditangkap tanpa SMTP (koneksi diganti tiruan)."""
    import email
    import email.header
    from unittest.mock import patch

    from app.services import email as email_service

    sent = {}

    class FakeSMTP:
        def __enter__(self):
            return self

        def __exit__(self, *a):
            return False

        def sendmail(self, from_addr, to_addrs, msg):
            sent.update(from_addr=from_addr, to=to_addrs, raw=msg)

    with patch.object(email_service, "_smtp_connection", lambda: FakeSMTP()), \
            patch.object(email_service.settings, "APP_BASE_URL", "http://app.test"), \
            patch.object(email_service.settings, "PASSWORD_RESET_TOKEN_EXPIRE_MINUTES", 30):
        email_service.send_password_reset_email("budi@example.com", "Budi <Santoso> & co", "tok.en-123")
    msg = email.message_from_string(sent["raw"])
    part = msg.get_payload()[0]
    return {
        "name": "Budi <Santoso> & co", "token": "tok.en-123", "app_base_url": "http://app.test", "minutes": 30,
        "subject": msg["Subject"], "content_type": msg.get_content_type(), "part_type": part.get_content_type(),
        "part_charset": part.get_content_charset(), "part_cte": part["Content-Transfer-Encoding"],
        "html": part.get_payload(decode=True).decode("utf-8"), "rcpt": sent["to"],
    }


def _capture_email(send) -> dict:
    """Jalankan fungsi kirim email Python asli dengan SMTP tiruan; kembalikan bagian-bagian MIME-nya."""
    import email
    import email.header
    from unittest.mock import patch

    from app.services import email as email_service

    sent = {}

    class FakeSMTP:
        def __enter__(self):
            return self

        def __exit__(self, *a):
            return False

        def sendmail(self, from_addr, to_addrs, msg):
            sent.update(from_addr=from_addr, to=to_addrs, raw=msg)

    with patch.object(email_service, "_smtp_connection", lambda: FakeSMTP()), \
            patch.object(email_service.settings, "APP_BASE_URL", "http://app.test"), \
            patch.object(email_service.settings, "SMTP_USER", ""):
        send(email_service)
    msg = email.message_from_string(sent["raw"])
    subject = str(email.header.make_header(email.header.decode_header(msg["Subject"])))
    parts = []
    for part in msg.get_payload():
        payload = part.get_payload(decode=True)
        entry = {
            "type": part.get_content_type(), "charset": part.get_content_charset(),
            "cte": part["Content-Transfer-Encoding"], "disposition": part["Content-Disposition"],
        }
        if part.get_content_maintype() == "text":
            entry["text"] = payload.decode(part.get_content_charset())
        else:
            entry["b64"] = base64.b64encode(payload).decode()
        parts.append(entry)
    return {"from": msg["From"], "to": msg["To"], "rcpt": sent["to"], "subject": subject,
            "content_type": msg.get_content_type(), "parts": parts}


def mail_cases() -> dict:
    """Email undangan (+QR) dan pengingat action item asli dari services/email.py, plus strftime."""
    from datetime import datetime, timezone

    from app.services.datefmt import fmt_long_wib

    class FakeDB:
        def add(self, _obj):
            pass

    def invitation(title, name, location):
        def send(svc):
            svc.send_invitation_email(
                recipient_email="peserta@example.com", recipient_name=name, meeting_title=title,
                scheduled_at=datetime(2026, 12, 3, 9, 5, tzinfo=timezone.utc), location=location,
                checkin_token="Tok_en-123abc", meeting_id="00000000-0000-0000-0000-000000000001", db=FakeDB(),
            )
        return {"title": title, "name": name, "location": location, "token": "Tok_en-123abc",
                "scheduled_at": "2026-12-03T09:05:00+00:00", **_capture_email(send)}

    def reminder(task, name):
        def send(svc):
            svc.send_action_item_reminder_email(
                recipient_email="peserta@example.com", recipient_name=name, task=task,
                due_date=date(2026, 12, 4), meeting_title="Rapat Mingguan", action_url="http://app.test/action-items",
            )
        return {"task": task, "name": name, "due_date": "2026-12-04", "meeting_title": "Rapat Mingguan",
                "action_url": "http://app.test/action-items", **_capture_email(send)}

    # Naive = UTC; 2026-12-31 23:59 UTC dan 2026-12-04 17:30 UTC melewati pergantian hari WIB.
    stamps = [datetime(2026, 1, 2, 3, 4), datetime(2026, 12, 31, 23, 59), datetime(2026, 5, 9, 12, 0),
              datetime(2026, 12, 4, 17, 30)]
    return {
        "invitations": [invitation("Rapat Mingguan", "Budi", "Ruang 1"),
                        invitation("Rapat <Tim> & Évaluasi", "Siti Ä", ""),
                        invitation("Sync", "x@y.z", "Gedung A, Lt. 3")],
        "reminders": [reminder("Kirim laporan", "Budi"), reminder("Siapkan slide — revisi", "Ana Ö")],
        "strftime": [[s.isoformat(), fmt_long_wib(s), s.strftime("%d %B %Y")] for s in stamps],
    }


# Kunci Fernet KHUSUS TEST (juga dipakai env paritas GOOGLE_TOKEN_ENCRYPTION_KEY).
FERNET_TEST_KEY = base64.urlsafe_b64encode(b"parity-fernet-key-32-bytes-long!").decode()


def fernet_case() -> dict:
    """Token Google terenkripsi oleh services/crypto.py (Fernet) harus bisa dibuka Rust."""
    from cryptography.fernet import Fernet

    return {"key": FERNET_TEST_KEY, "plain": "ya29.token-uji", "token": Fernet(FERNET_TEST_KEY).encrypt(b"ya29.token-uji").decode()}


def qr_cases() -> list:
    """qrcode.make(url) seperti services/qr.py: ukuran PNG dan matriks modul (termasuk border)."""
    import io

    import qrcode
    from PIL import Image

    out = []
    for url in ["http://localhost:3000/check-in/" + "A" * 43, "http://app.test/check-in/Tok_en-123abc",
                "https://kioku.example.com/check-in/" + "aZ0_-" * 8 + "xyz",
                "http://192.168.1.10:3000/check-in/" + "q" * 43]:
        from app.services.qr import generate_qr_bytes

        png = generate_qr_bytes(url)
        img = Image.open(io.BytesIO(png))
        qr = qrcode.QRCode()
        qr.add_data(url)
        qr.make(fit=True)
        out.append({"url": url, "width": img.width, "height": img.height, "mode": img.mode, "version": qr.version,
                    "matrix": ["".join("1" if c else "0" for c in row) for row in qr.get_matrix()]})
    return out


def _png_chunk(cid: bytes, data: bytes) -> bytes:
    import struct
    import zlib

    return struct.pack(">I", len(data)) + cid + data + struct.pack(">I", zlib.crc32(cid + data) & 0xFFFFFFFF)


def _handmade_png(width: int, height: int) -> bytes:
    import struct
    import zlib

    ihdr = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + _png_chunk(b"IHDR", ihdr) + _png_chunk(b"IDAT", zlib.compress(b"\x00" * 16))
            + _png_chunk(b"IEND", b""))


def pil_images() -> dict:
    """Gambar contoh (dibuat Pillow, plus varian rusak) untuk meniru Image.open + .format + verify()
    persis seperti upload_avatar. Dipakai test Rust (infra/image.rs) dan test paritas avatar."""
    import io

    from PIL import Image

    def save(fmt, mode="RGB", size=(8, 8), **kw):
        im = Image.new(mode, size, (200, 30, 60) if mode in ("RGB", "RGBA") else 120)
        buf = io.BytesIO()
        im.save(buf, fmt, **kw)
        return buf.getvalue()

    png = save("PNG")
    jpg = save("JPEG")
    webp = save("WEBP")
    sos = jpg.index(b"\xff\xda")
    sof = jpg.index(b"\xff\xc0")
    idat = png.index(b"IDAT") - 4
    iend = png.index(b"IEND") - 4
    second = Image.new("RGB", (8, 8), (10, 200, 10))
    mpo = io.BytesIO()
    Image.new("RGB", (8, 8)).save(mpo, "MPO", save_all=True, append_images=[second])
    anim = io.BytesIO()
    Image.new("RGB", (8, 8)).save(anim, "WEBP", save_all=True, append_images=[second], duration=100)
    jpg12 = bytearray(jpg)
    jpg12[sof + 4] = 12  # presisi SOF 12-bit
    jpg5 = bytearray(jpg)
    jpg5[sof + 9] = 2  # jumlah komponen 2
    bad_ihdr_crc = bytearray(png)
    bad_ihdr_crc[8 + 8 + 13] ^= 0xFF
    bad_idat_crc = bytearray(png)
    bad_idat_crc[iend - 1] ^= 0xFF
    images = {
        "png_rgb": png, "png_rgba": save("PNG", "RGBA"), "png_palette": save("PNG", "P"), "png_gray": save("PNG", "L"),
        "jpeg_baseline": jpg, "jpeg_progressive": save("JPEG", progressive=True), "jpeg_gray": save("JPEG", "L"),
        "jpeg_cmyk": save("JPEG", "CMYK"), "jpeg_exif": save("JPEG", exif=b"Exif\x00\x00MM\x00*\x00\x00\x00\x08\x00\x00"),
        "jpeg_mpo": mpo.getvalue(), "webp_lossy": webp, "webp_lossless": save("WEBP", lossless=True),
        "webp_animated": anim.getvalue(), "gif": save("GIF"), "bmp": save("BMP"), "tiff": save("TIFF"),
        "ico": save("ICO", size=(16, 16)), "ppm": save("PPM"),
        "png_bad_ihdr_crc": bytes(bad_ihdr_crc), "png_bad_idat_crc": bytes(bad_idat_crc),
        "png_truncated_in_idat": png[: idat + 12], "png_no_iend": png[:iend], "png_cut_in_iend": png[: iend + 6],
        "png_only_header": png[:8], "png_no_idat": png[:idat] + _png_chunk(b"IEND", b""),
        "png_bomb": _handmade_png(20000, 20000), "png_big_ok": _handmade_png(10000, 10000),
        "jpeg_cut_before_sos": jpg[:sos], "jpeg_cut_after_sos": jpg[: sos + 20], "jpeg_only_soi": jpg[:3],
        "jpeg_12bit": bytes(jpg12), "jpeg_2_layers": bytes(jpg5), "jpeg_junk_marker": jpg[:2] + b"\xff\x01" + jpg[2:],
        "webp_truncated": webp[: len(webp) // 2], "webp_bad_riff_size": webp[:4] + b"\xff\xff\x00\x00" + webp[8:],
        "webp_trailing": webp + b"extra", "random": bytes(range(256)) * 4, "empty": b"", "text": b"bukan gambar",
        "riff_not_webp": b"RIFF\x10\x00\x00\x00WAVEfmt " + b"\x00" * 8,
    }
    out = {}
    for name, data in images.items():
        try:
            im = Image.open(io.BytesIO(data))
            fmt = im.format
            im.verify()
            result = fmt
        except Exception as e:  # noqa: BLE001 — upload_avatar menangkap semua → 400 "tidak dapat dibaca"
            result = {"unreadable": type(e).__name__}
        out[name] = {"data": base64.b64encode(data).decode(), "result": result}
    return out


def limits_text() -> str:
    from limits import parse

    return str(parse("10/minute"))


AUDIO_DIR = Path(__file__).with_name("audio")


def _audio_corpus() -> dict:
    """Korpus kecil untuk tiruan mutagen di Rust (Tahap 5). Dibuat ffmpeg sekali lalu di-commit;
    file yang sudah ada tidak dibuat ulang supaya hasil oracle stabil."""
    import subprocess

    AUDIO_DIR.mkdir(exist_ok=True)
    sine = ["-f", "lavfi", "-i", "sine=frequency=440:duration=1.5"]
    exact = ["-fflags", "+bitexact", "-flags:a", "+bitexact", "-map_metadata", "-1"]
    made = {
        "cbr_lame.mp3": sine + ["-c:a", "libmp3lame", "-b:a", "64k"],
        "vbr_lame.mp3": sine + ["-c:a", "libmp3lame", "-q:a", "6"],
        "no_xing.mp3": sine + ["-c:a", "libmp3lame", "-b:a", "64k", "-write_xing", "0"],
        "no_id3.mp3": sine + ["-c:a", "libmp3lame", "-b:a", "64k", "-id3v2_version", "0", "-write_xing", "0"],
        "mono_22k.mp3": sine + ["-c:a", "libmp3lame", "-ac", "1", "-ar", "22050", "-b:a", "32k"],
        "aac.m4a": sine + ["-c:a", "aac", "-b:a", "48k"],
        "faststart.m4a": sine + ["-c:a", "aac", "-b:a", "48k", "-movflags", "+faststart"],
        "aac.mp4": sine + ["-c:a", "aac", "-b:a", "48k", "-f", "mp4"],
        "pcm16.wav": sine + ["-c:a", "pcm_s16le", "-ar", "44100", "-ac", "2"],
        "pcm8_mono.wav": sine + ["-c:a", "pcm_u8", "-ar", "8000", "-ac", "1"],
        "pcm_11k.wav": ["-f", "lavfi", "-i", "sine=frequency=300:duration=0.7777", "-c:a", "pcm_s16le", "-ar", "11025"],
        "vbr_no_xing.mp3": sine + ["-c:a", "libmp3lame", "-q:a", "6", "-write_xing", "0"],
        "audio.flac": sine + ["-c:a", "flac"],
        "audio.ogg": sine + ["-c:a", "libvorbis"],
    }
    for name, args in made.items():
        path = AUDIO_DIR / name
        if not path.exists():
            subprocess.run(["ffmpeg", "-y", "-loglevel", "error", *args, *exact, str(path)], check=True)

    def derive(name: str, data: bytes) -> None:
        path = AUDIO_DIR / name
        if not path.exists():
            path.write_bytes(data)

    m4a = (AUDIO_DIR / "aac.m4a").read_bytes()
    mp3 = (AUDIO_DIR / "cbr_lame.mp3").read_bytes()
    wav = (AUDIO_DIR / "pcm16.wav").read_bytes()
    derive("truncated.m4a", m4a[: len(m4a) // 3])
    derive("truncated_head.mp3", mp3[:300])
    derive("truncated.wav", wav[:30])
    derive("odd_data.wav", wav[:-1])
    derive("not_audio.txt", b"Notulen rapat Kioku, bukan audio. Formatnya mp4? tidak.\n" * 4)
    derive("id3_v25.mp3", b"ID3\x05\x00\x00\x00\x00\x00\x10" + mp3[10:])
    derive("id3_too_long.mp3", b"ID3\x04\x00\x00\x00\x7f\x7f\x7f" + mp3[10:2000])
    derive("sync_garbage.mp3", b"\xff\xfb" + bytes(range(256)) * 8)
    derive("riff_not_wave.wav", b"RIFF\x24\x00\x00\x00AVI " + wav[12:200])
    return {p.name: p for p in sorted(AUDIO_DIR.iterdir())}


def mutagen_cases() -> dict:
    """`mutagen.File(io.BytesIO(data))` persis seperti store_recording_result: jenis hasil
    (nama kelas, atau null kalau None/exception) dan repr(info.length)."""
    import io

    from mutagen import File as MutagenFile

    out = {}
    for name, path in _audio_corpus().items():
        try:
            audio = MutagenFile(io.BytesIO(path.read_bytes()))
        except Exception:
            audio = None
        if audio is None or audio.info is None:
            out[name] = {"kind": None, "length": None}
        else:
            out[name] = {"kind": type(audio).__name__, "length": repr(audio.info.length)}
    return out


def content_type_cases() -> list:
    """Aturan FastAPI memilih parse JSON: email.message.Message().get_content_maintype/subtype."""
    import email.message

    headers = ["", "application/json", "application/json; charset=utf-8", "Application/JSON", "APPLICATION/vnd.api+json",
               "application/merge-patch+json; x=1", "text/json", "application", "application/", "/json", "text/plain",
               "multipart/form-data; boundary=x", "application/x-www-form-urlencoded", " application/json ",
               "application/json+x", "application/jsonx", "app lication/json", "application/json;", ";application/json"]
    out = []
    for h in headers:
        m = email.message.Message()
        m["content-type"] = h
        out.append([h, m.get_content_maintype(), m.get_content_subtype()])
    return out


def fastapi_validation_cases() -> list:
    """Respons FastAPI asli (versi & skema Kioku) untuk request berbentuk salah, lewat app mini in-process.
    Rute mini memakai skema yang sama dengan endpoint auth/profile/admin; test Rust menyusun rute
    yang setara dari fungsi validasinya dan harus menghasilkan status + body yang sama persis."""
    import uuid as uuid_mod

    from fastapi import FastAPI, Query
    from fastapi.testclient import TestClient
    from app.schemas.admin import UserRoleUpdateRequest
    from app.schemas.auth import UserLogin, UserProfileUpdateRequest

    app = FastAPI()

    @app.post("/login")
    def _login(body: UserLogin):
        return {"ok": True}

    @app.patch("/me")
    def _me(body: UserProfileUpdateRequest):
        return body.model_dump(exclude_unset=True)

    @app.patch("/users/{user_id}/role")
    def _role(user_id: uuid_mod.UUID, body: UserRoleUpdateRequest):
        return {"user_id": str(user_id), "role": body.role.value}

    @app.get("/audit")
    def _audit(limit: int = Query(50, ge=1, le=200), offset: int = Query(0, ge=0)):
        return {"limit": limit, "offset": offset}

    client = TestClient(app, raise_server_exceptions=False)
    J = "application/json"
    uid = "6f1c2d3e-4a5b-4c6d-8e7f-0123456789ab"
    reqs = [
        ("POST", "/login", J, b'{"email":"a@b.c","password":"x"}'),
        ("POST", "/login", J, b'{"email":"a@b.c"}'),
        ("POST", "/login", J, b"{}"),
        ("POST", "/login", J, b'{"email":1,"password":null}'),
        ("POST", "/login", J, b'{"email":1.5,"password":true}'),
        ("POST", "/login", J, b'{"email":[],"password":{"a":1}}'),
        ("POST", "/login", J, b'{"email":"a","password":"b","extra":[1]}'),
        ("POST", "/login", J, b"[]"),
        ("POST", "/login", J, b'"s"'),
        ("POST", "/login", J, b"1"),
        ("POST", "/login", J, b"null"),
        ("POST", "/login", J, b""),
        ("POST", "/login", None, b""),
        ("POST", "/login", None, b'{"email":"a","password":"b"}'),
        ("POST", "/login", "text/plain", b'{"email":"a","password":"b"}'),
        ("POST", "/login", "text/plain", b"\xff\xfe"),
        ("POST", "/login", "application/vnd.api+json", b'{"email":"a","password":"b"}'),
        ("POST", "/login", J, b'{"email": "a@b.c",}'),
        ("POST", "/login", J, b'{"email":"a","password":"b"} x'),
        ("POST", "/login", J, '{"email":"é","password":" "}'.encode()),
        ("POST", "/login", J, b'{"email":NaN}'),
        ("POST", "/login", J, b'{"email":1e400}'),
        ("POST", "/login", J, b'{"email":"\\ud800"}'),
        ("POST", "/login", J, b'{"email":"a","email":2}'),
        ("POST", "/login", J, b'{"email":12345678901234567890123}'),
        ("POST", "/login", J, b"\xff"),
        ("POST", "/login", "application/json; charset=latin-1", b'{"email":"a","password":"b"}'),
        ("PATCH", "/me", J, b"{}"),
        ("PATCH", "/me", J, b'{"name":null,"bio":"x"}'),
        ("PATCH", "/me", J, b'{"name":1,"email":false,"job_title":[],"department":{},"bio":2.5}'),
        ("PATCH", "/me", J, b'{"role":"superadmin"}'),
        ("PATCH", f"/users/{uid}/role", J, b'{"role":"admin"}'),
        ("PATCH", f"/users/{uid}/role", J, b'{"role":"Admin"}'),
        ("PATCH", f"/users/{uid}/role", J, b'{"role":""}'),
        ("PATCH", f"/users/{uid}/role", J, b'{"role":1}'),
        ("PATCH", f"/users/{uid}/role", J, b'{"role":null}'),
        ("PATCH", f"/users/{uid}/role", J, b"{}"),
        ("PATCH", "/users/abc/role", J, b'{"role":"Admin"}'),
        ("PATCH", "/users/abc/role", J, b"[1]"),
        ("PATCH", f"/users/{uid.upper()}/role", J, b'{"role":"user"}'),
        ("PATCH", f"/users/{uid.replace('-', '')}/role", J, b'{"role":"user"}'),
        ("PATCH", f"/users/%7B{uid}%7D/role", J, b'{"role":"user"}'),
        ("PATCH", f"/users/urn:uuid:{uid}/role", J, b'{"role":"user"}'),
        ("PATCH", f"/users/{uid}0/role", J, b'{"role":"user"}'),
        ("PATCH", f"/users/{uid[:-1]}/role", J, b'{"role":"user"}'),
        ("PATCH", f"/users/{uid[:8]}x{uid[9:]}/role", J, b'{"role":"user"}'),
        ("PATCH", f"/users/{uid[:-1]}g/role", J, b'{"role":"user"}'),
        ("PATCH", f"/users/{uid.replace('-', '', 1)}/role", J, b'{"role":"user"}'),
        ("PATCH", "/users/%20/role", J, b'{"role":"user"}'),
        ("PATCH", "/users/%C3%A9/role", J, b'{"role":"user"}'),
        ("PATCH", "/users/00000000-0000-0000-0000-000000000000/role", J, b'{"role":"user"}'),
        ("PATCH", "/users/6F1C2D3E4A5B4C6D8E7F0123456789AB/role", J, b'{"role":"user"}'),
        ("PATCH", "/users/6f1c2d3e-4a5b-4c6d-8e7f-0123456789ab-/role", J, b'{"role":"user"}'),
        ("PATCH", "/users/6f1c2d3e-4a5b4c6d-8e7f-0123456789ab/role", J, b'{"role":"user"}'),
        ("GET", "/audit", None, b""),
        ("GET", "/audit?limit=5&offset=10", None, b""),
    ]
    for raw in ["0", "201", "abc", "5.0", " 5", "5 ", "+5", "-0", "1_0", "", "٣", "05", "200", "1e2", "0x10",
                "99999999999999999999999", "5.5", "%35", "5&limit=7", "true", "1__0", "_1", "1_", "5.", ".5", "5.00",
                "5.10", "-5.0", "+5.0", "%20%2B5%20", "%095%0A", "5%C2%A0", "0005", "00", "-00", "5e0", "1_000.0",
                "5.0_0", "%D9%A3_%D9%A3", "1_0_0", "+1_0", "-1_0", " 1_0 ", "5.0.0", "-", "+", "%2B-5",
                "5" * 4301]:
        reqs.append(("GET", f"/audit?limit={raw}", None, b""))
    for raw in ["-1", "x", "0"]:
        reqs.append(("GET", f"/audit?offset={raw}&limit=0", None, b""))
    out = []
    for method, path, ctype, body in reqs:
        headers = {} if ctype is None else {"content-type": ctype}
        r = client.request(method, path, content=body, headers=headers)
        out.append({
            "method": method, "path": path, "content_type": ctype, "body": base64.b64encode(body).decode(),
            "status": r.status_code, "response": base64.b64encode(r.content).decode(),
            "response_type": r.headers.get("content-type"),
        })
    return out


def fastapi_validation_t4_cases() -> list:
    """Tahap 4: body/query baru (datetime, date, int ge, bool, list[str], UUID opsional, Literal, enum)
    lewat skema meeting/action item/check-in asli. Korpus sengaja kecil: bentuk yang realistis dikirim
    frontend atau salah ketik pengguna. Respons sukses menampilkan hasil parse (datetime/date →
    `isoformat()`), supaya Rust juga terbukti mem-parse nilai yang sama, bukan cuma menolak yang sama."""
    import enum
    import uuid as uuid_mod
    from datetime import date as date_t, datetime as datetime_t
    from typing import Optional

    from fastapi import FastAPI, Query
    from fastapi.testclient import TestClient
    from app.models.action_item import ActionItemStatus
    from app.schemas.action_item import ActionItemCreateRequest, ActionItemUpdateRequest
    from app.schemas.checkin import AttendanceUpdateRequest, CheckinActionItemUpdateRequest
    from app.schemas.meeting import MeetingCreate, MeetingUpdate, RsvpRequest

    def plain(v):
        if isinstance(v, (datetime_t, date_t)):
            return v.isoformat()
        if isinstance(v, uuid_mod.UUID):
            return str(v)
        if isinstance(v, enum.Enum):
            return v.value
        return v

    def dump(model):
        return {k: plain(getattr(model, k)) for k in type(model).model_fields if k in model.model_fields_set}

    app = FastAPI()

    @app.post("/meetings")
    def _create(body: MeetingCreate):
        return {k: plain(getattr(body, k)) for k in ("title", "scheduled_at", "duration_minutes", "participant_emails")}

    @app.patch("/meetings")
    def _update(body: MeetingUpdate):
        return dump(body)

    @app.patch("/rsvp")
    def _rsvp(body: RsvpRequest):
        return {"response": body.response, "reason": body.reason}

    @app.patch("/attendance")
    def _attendance(body: AttendanceUpdateRequest):
        return {"status": plain(body.status)}

    @app.post("/action-items")
    def _ai_create(body: ActionItemCreateRequest):
        return {k: plain(getattr(body, k)) for k in ("task", "assignee_participant_id", "due_date")}

    @app.patch("/action-items")
    def _ai_update(body: ActionItemUpdateRequest):
        return dump(body)

    @app.patch("/checkin-ai")
    def _checkin_ai(body: CheckinActionItemUpdateRequest):
        return {"status": plain(body.status)}

    @app.get("/meetings")
    def _list(page: int = Query(1, ge=1), limit: int = Query(10, ge=1, le=100), status: Optional[str] = None,
              date_from: Optional[date_t] = None, date_to: Optional[date_t] = None):
        return {"page": page, "limit": limit, "status": status, "date_from": plain(date_from), "date_to": plain(date_to)}

    @app.get("/my")
    def _my(status: Optional[ActionItemStatus] = None):
        return {"status": plain(status)}

    client = TestClient(app, raise_server_exceptions=False)
    uid = "6f1c2d3e-4a5b-4c6d-8e7f-0123456789ab"

    def meeting(**over):
        body = {"title": "Rapat", "scheduled_at": "2026-12-03T10:00:00Z", "participant_emails": ["a@b.c"]}
        body.update(over)
        return body

    bodies = [("POST", "/meetings", meeting(scheduled_at=v)) for v in [
        "2026-12-03T10:00:00Z", "2026-12-03T10:00:00.000Z", "2026-12-03T17:00:00+07:00", "2026-12-03T10:00",
        "2026-12-03 10:00:00", "2026-12-03", 1764756000, "1764756000", 1764756000.5, "", "besok", None,
        "2026-13-01T00:00:00", "2026-12-03T25:00:00", True]]
    bodies += [("POST", "/meetings", meeting(duration_minutes=v)) for v in [60, "60", 60.0, 60.5, 0, True, None, "abc"]]
    bodies += [
        ("POST", "/meetings", {}),
        ("POST", "/meetings", meeting(participant_emails="a@b.c")),
        ("POST", "/meetings", meeting(participant_emails=[1, "x"])),
        ("POST", "/meetings", meeting(participant_emails=[], title=None)),
        ("PATCH", "/meetings", {}),
        ("PATCH", "/meetings", {"scheduled_at": None, "title": None, "participant_emails": None}),
        ("PATCH", "/meetings", {"duration_minutes": 0, "scheduled_at": "kemarin"}),
        ("PATCH", "/meetings", {"location": "R1", "scheduled_at": "2026-12-03T08:00:00+07:00", "participant_emails": ["x@y.z"]}),
        ("PATCH", "/rsvp", {"response": "akan_hadir"}),
        ("PATCH", "/rsvp", {"response": "tidak_hadir", "reason": "sakit"}),
        ("PATCH", "/rsvp", {"response": "hadir"}),
        ("PATCH", "/rsvp", {"response": "tidak_hadir", "reason": 5}),
        ("PATCH", "/rsvp", {}),
        ("PATCH", "/attendance", {"status": "hadir"}),
        ("PATCH", "/attendance", {"status": "Hadir"}),
        ("PATCH", "/attendance", {}),
        ("POST", "/action-items", {"task": "Kirim", "assignee_participant_id": uid, "due_date": "2026-12-04"}),
        ("POST", "/action-items", {"task": "Kirim", "assignee_participant_id": None, "due_date": None}),
        ("POST", "/action-items", {"task": "Kirim", "assignee_participant_id": "abc"}),
        ("POST", "/action-items", {}),
    ]
    bodies += [("POST", "/action-items", {"task": "Kirim", "due_date": v}) for v in [
        "2026-12-04T00:00:00", "2026-12-04T10:00:00", "", "04/12/2026", 1764806400, "2026-02-30"]]
    bodies += [("PATCH", "/action-items", b) for b in [
        {"task": "  "}, {"task": " Kirim "}, {"task": None}, {"status": "closed"}, {"status": None},
        {"status": "done", "assignee_participant_id": None, "due_date": None},
        {"dismiss_review": True}, {"dismiss_review": "yes"}, {"dismiss_review": 1}, {"dismiss_review": "x"},
        {"assignee_participant_id": uid.upper()}]]
    bodies += [("PATCH", "/checkin-ai", {"status": "done"}), ("PATCH", "/checkin-ai", {"status": "x"})]

    reqs = [(m, p, json.dumps(b).encode()) for m, p, b in bodies]
    for q in ["", "?page=2&limit=5&status=scheduled", "?date_from=2026-12-01&date_to=2026-12-31", "?date_from=x",
              "?date_from=", "?date_to=2026-12-01T00:00:00", "?page=0&limit=101", "?status="]:
        reqs.append(("GET", f"/meetings{q}", b""))
    for q in ["?status=open", "?status=x", "?status="]:
        reqs.append(("GET", f"/my{q}", b""))

    out = []
    for method, path, body in reqs:
        headers = {"content-type": "application/json"} if body else {}
        r = client.request(method, path, content=body, headers=headers)
        out.append({
            "method": method, "path": path, "body": base64.b64encode(body).decode(),
            "status": r.status_code, "response": base64.b64encode(r.content).decode(),
        })
    return out


RUST_SETTINGS = [
    "MINIO_SECURE", "LLM_PROVIDER", "GEMINI_API_KEY", "GEMINI_MODEL", "GEMINI_BASE_URL",
    "GEMINI_FILE_PROCESSING_TIMEOUT_SECONDS", "GEMINI_FILE_POLL_INTERVAL_SECONDS",
    "LLM_TRANSCRIBE_TIMEOUT_SECONDS", "LLM_EXTRACT_TIMEOUT_SECONDS", "PIPELINE_MAX_RETRIES",
    "PIPELINE_RETRY_BACKOFF_SECONDS", "PIPELINE_RETRY_BACKOFF_MAX_SECONDS", "PIPELINE_SOFT_TIME_LIMIT_SECONDS",
    "PIPELINE_ENGINE", "PIPELINE_MAX_CONCURRENT", "PIPELINE_LEASE_SECONDS", "PIPELINE_POLL_INTERVAL_SECONDS",
    # kioku-gateway (Tahap 2)
    "GATEWAY_RUST_ROUTES", "GATEWAY_UPSTREAM_URL", "GATEWAY_UPSTREAM_CONNECT_TIMEOUT_SECONDS",
    "GATEWAY_UPSTREAM_POOL_IDLE_SECONDS", "GATEWAY_TRUSTED_PROXIES", "APP_ENV", "CORS_ORIGINS",
    "MAX_UPLOAD_SIZE_MB", "ALLOWED_AUDIO_FORMATS", "AVATAR_MAX_SIZE_MB", "RECORDING_POLL_INTERVAL_SECONDS",
    "RECORDING_POLL_MAX_MINUTES", "RECORDING_CHUNK_SECONDS", "MAX_AUDIO_DURATION_HOURS",
    # kioku-api (Tahap 3)
    "JWT_EXPIRE_MINUTES", "PASSWORD_RESET_TOKEN_EXPIRE_MINUTES", "AUTH_RATE_LIMIT_PER_MINUTE", "GOOGLE_CLIENT_ID",
    "GOOGLE_SSO_ENABLED", "GOOGLE_ID_TOKEN_CERTS_URL", "SMTP_USER", "SMTP_PASSWORD", "SMTP_USE_TLS", "APP_BASE_URL",
    "MINIO_PUBLIC_ENDPOINT", "GATEWAY_DB_MAX_CONNECTIONS",
    # kioku-api (Tahap 4) + pengingat di kioku-pipeline
    "CHECKIN_RATE_LIMIT_PER_MINUTE", "CHECKIN_TOKEN_EXPIRE_HOURS", "GOOGLE_CALENDAR_SYNC_ENABLED",
    "GOOGLE_CLIENT_SECRET", "GOOGLE_TOKEN_ENCRYPTION_KEY", "GOOGLE_CALENDAR_API_BASE_URL", "GOOGLE_OAUTH_TOKEN_URL",
    "CALENDAR_API_TIMEOUT_SECONDS", "REMINDER_ENGINE", "ACTION_ITEM_REMINDER_HOUR_UTC",
    # perbaikan review Tahap 4 (angka yang tadinya tertanam di kode)
    "PIPELINE_HEARTBEAT_SECONDS", "REMINDER_DB_MAX_CONNECTIONS",
    # kioku-api (Tahap 6: notulen)
    "ORG_NAME", "ORG_LOGO_PATH",
    # kioku-api (Tahap 7: calendar)
    "GOOGLE_CALENDAR_REDIRECT_URI",
    # verifikasi email
    "EMAIL_VERIFICATION_TOKEN_EXPIRE_MINUTES",
    # review verifikasi email (angka yang tadinya tertanam di kode)
    "GOOGLE_CERTS_TIMEOUT_SECONDS", "GEMINI_UPLOAD_STATUS_RETRIES", "PIPELINE_DB_MAX_CONNECTIONS",
    # Tahap 5 (rekaman, rekam langsung, hapus audio otomatis)
    "RECORDING_AUDIO_RETENTION_DAYS",
    "OPENAI_TRANSCRIBE_MAX_UPLOAD_MB",
    "RECORDING_CHUNK_MAX_SIZE_MB",
    "RECORDING_CHUNK_COUNT_TOLERANCE_PERCENT",
    "RECORDING_SESSION_ABANDON_MINUTES",
    "RECORDING_FINALIZE_STALE_MINUTES",
    "RECORDING_FAILED_RETENTION_HOURS",
    "RECORDING_SWEEP_INTERVAL_MINUTES",
    "RECORDING_OUTPUT_SAMPLE_RATE",
    "RECORDING_OUTPUT_BITRATE_KBPS",
    "RECORDING_WORKER_DB_MAX_CONNECTIONS",
]


FPDF_WRAP_TEXTS = [
    "",
    "Rapat koordinasi persiapan akreditasi program studi semester ganjil",
    "Ringkasan: tim sepakat memindahkan rilis ke minggu depan karena pengujian belum selesai.",
    "x" * 120,
    "Lihat https://drive.example.com/folder/very-long-path/AbCdEfGhIjKlMnOpQrStUvWxYz0123456789/dokumen.pdf",
    "•  Topik satu yang cukup panjang untuk dipotong menjadi beberapa baris",
    "DRAFT — belum dipublikasikan",
    "Baris pertama\nBaris kedua yang lebih panjang sedikit\n\nSetelah baris kosong",
    "Akhir dengan baris baru\n",
    "dua  spasi   tiga    empat",
    "Évaluasi Ä Ö ü ß — “kutip” ‘tunggal’ … 12.345",
    "1. Keputusan: anggaran disetujui",
]
# (gaya, ukuran pt) yang dipakai services/pdf.py
FPDF_WRAP_FONTS = [("", 8.5), ("B", 8.5), ("", 9), ("B", 9), ("", 10), ("", 11), ("B", 11), ("BI", 18)]
# lebar sel (mm): kolom tabel peserta/aksi, isi (210 - 10 - 10 - 6 indentasi), judul sampul (0 → 190)
FPDF_WRAP_WIDTHS = [10, 22, 46, 50, 82, 184, 190]


def fpdf_wrap_cases() -> dict:
    """Lebar teks dan pemotongan baris fpdf2 asli dengan font DejaVu Serif yang dipakai PDF notulen."""
    from fpdf import FPDF
    from fpdf.enums import MethodReturnValue

    pdf = FPDF()
    base = "/usr/share/fonts/truetype/dejavu"
    for style, name in (("", "DejaVuSerif"), ("B", "DejaVuSerif-Bold"), ("I", "DejaVuSerif-Italic"),
                        ("BI", "DejaVuSerif-BoldItalic")):
        pdf.add_font("S", style, f"{base}/{name}.ttf")
    pdf.add_page()
    widths, wraps = [], []
    for style, size in FPDF_WRAP_FONTS:
        pdf.set_font("S", style, size)
        for text in FPDF_WRAP_TEXTS:
            widths.append([style, size, text, repr(pdf.get_string_width(text))])
            for w in FPDF_WRAP_WIDTHS:
                lines = pdf.multi_cell(w, 6, text, dry_run=True, output=MethodReturnValue.LINES)
                wraps.append([style, size, w, text, lines])
    return {"k": repr(pdf.k), "c_margin": repr(pdf.c_margin), "widths": widths, "wraps": wraps}


def settings_defaults() -> dict:
    # Default HARUS satu sumber dengan backend/app/config.py; test Rust membandingkan tabel defaultnya dengan ini.
    from app.config import Settings

    return {name: Settings.model_fields[name].default for name in RUST_SETTINGS}


SECTIONS = {
    "round2": round2_cases,
    "fromisoformat": fromisoformat_cases,
    "strip": strip_cases,
    "format": format_cases,
    "format_kwargs": lambda: {"a": "A{b}", "b": "B}}"},
    "read_text_newlines": newline_cases,
    "json_loads": json_loads_cases,
    "float_repr": float_repr_cases,
    "isoformat": isoformat_cases,
    "content_type": content_type_cases,
    "url": url_cases,
    "jwt": jwt_cases,
    "bcrypt": bcrypt_cases,
    "limits_text": limits_text,
    "google": google_cases,
    "reset_email": reset_email_case,
    "pil": pil_images,
    "fastapi_validation": fastapi_validation_cases,
    "fastapi_validation_t4": fastapi_validation_t4_cases,
    "mail": mail_cases,
    "qr": qr_cases,
    "fernet": fernet_case,
    "mutagen": mutagen_cases,
    "settings_defaults": settings_defaults,
    "fpdf_wrap": fpdf_wrap_cases,
}


if __name__ == "__main__":
    import sys

    # Tanpa argumen: tulis ulang semuanya. Dengan nama bagian (mis. `mail fpdf_wrap`): hanya bagian
    # itu yang dihitung ulang, sisanya dipertahankan — bagian acak (salt bcrypt, korpus) tidak berubah.
    only = sys.argv[1:]
    unknown = [name for name in only if name not in SECTIONS]
    if unknown:
        sys.exit(f"bagian tidak dikenal: {unknown}")
    data = json.loads(OUT.read_text(encoding="utf-8")) if only else {}
    for name, build in SECTIONS.items():
        if not only or name in only:
            data[name] = build()
    OUT.write_text(json.dumps(data, ensure_ascii=True, indent=1), encoding="utf-8", newline="\n")
    print("written", OUT, only or "(semua)")
