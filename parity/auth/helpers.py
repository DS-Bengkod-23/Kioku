"""Seed deterministik, pengiriman request, normalisasi, dan perbandingan dua target."""
import base64
import json
import random
import re
import time
import uuid
from dataclasses import dataclass, field
from datetime import datetime, timezone
from functools import lru_cache
from pathlib import Path

import httpx
from jose import jwt as jose_jwt
from sqlalchemy import text

from app.config import settings
from app.database import engine as sa_engine
from app.services.auth import hash_password

SEED_NS = uuid.UUID("2f4c8a52-7e1b-4f0e-9a51-6c1d7e8f9a00")
SEED_TIME = datetime(2026, 11, 1, 8, 0, 0, 123456, tzinfo=timezone.utc)
UUID_RE = re.compile(r"^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$")
UUID_IN_RE = re.compile(r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}")
TS_RE = re.compile(r"^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(\.\d{6})?Z$")
BCRYPT_RE = re.compile(r"^\$2b\$12\$[./A-Za-z0-9]{53}$")
# Header yang boleh beda: waktu, nama server, per-sambungan. content-length dicek terpisah
# (panjang token/waktu bisa beda satu-dua karakter antar-run, bukan antar-engine).
IGNORED_HEADERS = {"date", "server", "connection", "keep-alive", "transfer-encoding", "content-length"}

GOOGLE_KEY = Path("/app/parity/oracle/google_test_key.pem")
GOOGLE_KID = "parity-kid-1"


def truncate_all() -> None:
    with sa_engine.begin() as conn:
        tables = [
            r[0]
            for r in conn.execute(
                text("SELECT tablename FROM pg_tables WHERE schemaname='public' AND tablename <> 'alembic_version'")
            )
        ]
        conn.execute(text(f"TRUNCATE {', '.join(tables)} CASCADE"))


def sid(key: str) -> uuid.UUID:
    return uuid.uuid5(SEED_NS, key)


@lru_cache(maxsize=None)
def hashed(password: str) -> str:
    return hash_password(password)


@dataclass
class U:
    """User seed. `password=None` = akun Google tanpa password; `raw_hash` menimpa hash (mis. "x")."""

    key: str
    email: str | None = None
    name: str | None = None
    password: str | None = "rahasia123"
    raw_hash: str | None = None
    role: str = "user"
    suspended: bool = False
    google_sub: str | None = None
    auth_provider: str = "local"
    job_title: str | None = None
    department: str | None = None
    bio: str | None = None
    avatar_object_key: str | None = None
    extra: dict = field(default_factory=dict)
    # verifikasi email: default terverifikasi supaya kasus lama tidak berubah
    verified: bool = True
    pending_email: str | None = None

    @property
    def id(self) -> uuid.UUID:
        return sid(self.key)

    @property
    def mail(self) -> str:
        return self.email or f"{self.key}@example.com"


def seed(db, users: list[U], extra_sql: list[tuple[str, dict]] = ()) -> None:
    for u in users:
        pw = u.raw_hash if u.raw_hash is not None else (hashed(u.password) if u.password is not None else None)
        db.execute(
            text(
                "INSERT INTO users (id, email, name, password_hash, auth_provider, role, google_sub, suspended_at,"
                " job_title, department, bio, avatar_object_key, created_at, email_verified_at, pending_email)"
                " VALUES (:id, :email, :name, :pw, CAST(:ap AS authprovider), CAST(:role AS userrole), :gs, :susp,"
                " :jt, :dep, :bio, :av, :ca, :ver, :pend)"
            ),
            dict(id=u.id, email=u.mail, name=u.name or u.key.title(), pw=pw, ap=u.auth_provider, role=u.role,
                 gs=u.google_sub, susp=SEED_TIME if u.suspended else None, jt=u.job_title, dep=u.department,
                 bio=u.bio, av=u.avatar_object_key, ca=SEED_TIME, ver=SEED_TIME if u.verified else None,
                 pend=u.pending_email),
        )
    for sql, params in extra_sql:
        db.execute(text(sql), params)
    db.commit()


# IP klien unik per request (lewat X-Forwarded-For, dipercaya kedua target) supaya kantong rate
# limit tidak saling bocor antar-test. Basis acak: proses parity-api/gateway bertahan antar-run.
_ip_counter = random.randint(0, 2**22)


def next_ip() -> str:
    global _ip_counter
    _ip_counter += 1
    n = _ip_counter
    return f"10.{(n >> 16) & 255}.{(n >> 8) & 255}.{n & 255}"


def access_token_for(user_id: uuid.UUID, **extra) -> str:
    from datetime import timedelta

    claims = {"sub": str(user_id), "exp": datetime.now(timezone.utc) + timedelta(minutes=30), **extra}
    return jose_jwt.encode(claims, settings.JWT_SECRET_KEY, algorithm="HS256")


def google_token(**overrides) -> str:
    """ID token yang ditandatangani kunci Google uji (sertifikatnya disajikan mock-gemini)."""
    from cryptography.hazmat.primitives import hashes, serialization
    from cryptography.hazmat.primitives.asymmetric import padding

    now = int(time.time())
    header = {"alg": "RS256", "kid": GOOGLE_KID, "typ": "JWT"}
    claims = {"iss": "https://accounts.google.com", "aud": settings.GOOGLE_CLIENT_ID, "sub": "g-123",
              "email": "gina@example.com", "email_verified": True, "name": "Gina", "iat": now - 60, "exp": now + 3600}
    for k, v in overrides.items():
        if v is ...:
            claims.pop(k, None)
        else:
            claims[k] = v

    def seg(obj):
        return base64.urlsafe_b64encode(json.dumps(obj, separators=(",", ":")).encode()).rstrip(b"=")

    key = serialization.load_pem_private_key(GOOGLE_KEY.read_bytes(), password=None)
    signed = seg(header) + b"." + seg(claims)
    sig = key.sign(signed, padding.PKCS1v15(), hashes.SHA256())
    return (signed + b"." + base64.urlsafe_b64encode(sig).rstrip(b"=")).decode()


@dataclass
class Req:
    method: str
    path: str
    json: object = None
    content: bytes | None = None
    headers: dict = field(default_factory=dict)
    # nama user seed yang token-nya dipasang (Bearer), atau token mentah lewat headers
    as_user: str | None = None
    # multipart lewat httpx: files={"file": (nama, bytes, content_type)}, data={field: nilai}
    files: object = None
    data: dict | None = None


def send(client: httpx.Client, r: Req, ip: str) -> httpx.Response:
    headers = {"x-forwarded-for": ip, **r.headers}
    if r.as_user:
        headers["authorization"] = f"Bearer {access_token_for(sid(r.as_user))}"
    if r.json is not None:
        return client.request(r.method, r.path, json=r.json, headers=headers)
    if r.files is not None or r.data is not None:
        return client.request(r.method, r.path, files=r.files, data=r.data, headers=headers)
    return client.request(r.method, r.path, content=r.content, headers=headers)


def clear_avatars() -> None:
    from app.services import storage

    storage.delete_prefix("avatars/")


def put_object(key: str, data: bytes) -> None:
    from app.services import storage

    storage.put_bytes(key, data)


def storage_snapshot(norm) -> list:
    import hashlib

    from app.services import storage

    client = storage.get_minio_client()
    out = []
    for key, _size in storage.list_objects("avatars/"):
        obj = client.get_object(Bucket=settings.MINIO_BUCKET, Key=key)
        out.append([norm.value(key), obj.get("ContentType"), hashlib.sha256(obj["Body"].read()).hexdigest()])
    return sorted(out)


class Norm:
    """Ganti nilai yang wajar beda antar-run (UUID baru, waktu, token) dengan penanda stabil.
    Penomoran UUID baru mengikuti urutan kemunculan, jadi tetap membuktikan kesamaan relasi."""

    def __init__(self, seeds: list[U]):
        self.known = {str(u.id): f"<seed:{u.key}>" for u in seeds}
        self.fresh: dict[str, str] = {}

    def uuid(self, v: str) -> str:
        if v in self.known:
            return self.known[v]
        return self.fresh.setdefault(v, f"<new:{len(self.fresh) + 1}>")

    def value(self, v):
        if isinstance(v, str):
            if UUID_RE.match(v):
                return self.uuid(v)
            if UUID_IN_RE.search(v) and "/" in v:  # key/URL avatar berisi UUID
                return UUID_IN_RE.sub(lambda m: self.uuid(m.group(0)), v)
            if TS_RE.match(v) and v != SEED_TIME.isoformat().replace("+00:00", "Z"):
                return "<ts>"
            if v.count(".") == 2 and v.startswith("eyJ"):
                return self.token(v)
            return v
        if isinstance(v, list):
            return [self.value(x) for x in v]
        if isinstance(v, dict):
            # daftar pasangan supaya urutan key ikut dibandingkan
            return [[k, self.value(x)] for k, x in v.items()]
        return v

    def token(self, tok: str):
        header = jose_jwt.get_unverified_header(tok)
        claims = jose_jwt.get_unverified_claims(tok)
        out = []
        for k, v in claims.items():
            if k in ("exp", "iat") and isinstance(v, int):
                out.append([k, f"now{(v - int(time.time())) / 60:+.0f}m"])
            else:
                out.append([k, self.value(v)])
        return {"jwt_header": sorted(header.items()), "claims": out, "len": len(tok)}


def response_snapshot(resp: httpx.Response, norm: Norm) -> dict:
    assert int(resp.headers.get("content-length", len(resp.content))) == len(resp.content)
    headers = sorted(
        (k.decode("latin-1").lower(), v.decode("latin-1"))
        for k, v in resp.headers.raw
        if k.decode("latin-1").lower() not in IGNORED_HEADERS
    )
    try:
        body = norm.value(json.loads(resp.content)) if resp.content else None
        raw = None
    except ValueError:
        body, raw = None, resp.content
    if body is not None and resp.content:
        # bentuk persis (spasi, urutan, escape) tetap dicek: render ulang harus identik dengan aslinya
        assert json.dumps(json.loads(resp.content), ensure_ascii=False, separators=(",", ":")).encode() == resp.content
    return {"status": resp.status_code, "headers": headers, "json": body, "raw": raw}


def _ts(v):
    if v is None:
        return None
    return v.isoformat() if v == SEED_TIME else "<ts>"


def db_snapshot(db, norm: Norm, seeds: list[U]) -> dict:
    db.rollback()
    seed_hashes = {str(u.id): (u.raw_hash if u.raw_hash is not None else (hashed(u.password) if u.password else None))
                   for u in seeds}
    users = []
    for r in db.execute(text(
        "SELECT id, email, name, password_hash, auth_provider::text, role::text, google_sub, suspended_at, job_title,"
        " department, bio, avatar_object_key, created_at, email_verified_at, pending_email FROM users"
        " ORDER BY email, name"
    )).mappings():
        pw = r["password_hash"]
        if pw is not None and pw == seed_hashes.get(str(r["id"])):
            pw = "<seed-hash>"
        elif pw is not None and BCRYPT_RE.match(pw):
            pw = "<bcrypt-new>"
        users.append([norm.uuid(str(r["id"])), r["email"], r["name"], pw, r["auth_provider"], r["role"],
                      r["google_sub"], _ts(r["suspended_at"]), r["job_title"], r["department"], r["bio"],
                      norm.value(r["avatar_object_key"]) if r["avatar_object_key"] else None, _ts(r["created_at"]),
                      _ts(r["email_verified_at"]), r["pending_email"]])
    audit = [
        [norm.uuid(str(r["actor_id"])) if r["actor_id"] else None, r["action"], r["target_type"],
         norm.uuid(str(r["target_id"])), r["reason"], _ts(r["created_at"])]
        for r in db.execute(text(
            "SELECT actor_id, action::text, target_type, target_id, reason, created_at FROM audit_logs"
            " ORDER BY created_at, action"
        )).mappings()
    ]
    deleted = [
        [table, norm.uuid(str(r["id"])), _ts(r["deleted_at"]),
         norm.uuid(str(r["deleted_by_admin_id"])) if r["deleted_by_admin_id"] else None]
        for table in ("meetings", "recordings")
        for r in db.execute(text(f"SELECT id, deleted_at, deleted_by_admin_id FROM {table} ORDER BY id")).mappings()
    ]
    db.rollback()  # jangan tahan lock baca: TRUNCATE kasus berikutnya akan menunggu selamanya
    return {"users": users, "audit": audit, "deleted": deleted}


def run_on(client: httpx.Client, db, seeds: list[U], reqs: list[Req], extra_sql=(), setup=None) -> dict:
    truncate_all()
    clear_avatars()
    seed(db, seeds, extra_sql)
    if setup:
        setup(db)
    norm = Norm(seeds)
    ip = next_ip()
    responses = [response_snapshot(send(client, r, ip), norm) for r in reqs]
    return {"responses": responses, "db": db_snapshot(db, norm, seeds), "storage": storage_snapshot(norm)}


def assert_parity(http, db, seeds: list[U], reqs: list[Req] | Req, extra_sql=(), setup=None) -> dict:
    reqs = reqs if isinstance(reqs, list) else [reqs]
    want = run_on(http["direct"], db, seeds, reqs, extra_sql, setup)
    got = run_on(http["native"], db, seeds, reqs, extra_sql, setup)
    assert got == want
    return want
