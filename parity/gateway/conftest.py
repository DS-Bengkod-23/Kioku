"""Harness paritas HTTP gateway Rust (rewrite Tahap 2).

Request yang sama dikirim ke tiga target dan hasilnya dibandingkan:
- direct  : FastAPI langsung (`parity-api`) — acuan;
- proxy   : gateway dengan GATEWAY_RUST_ROUTES kosong (semua diteruskan);
- native  : gateway dengan GATEWAY_RUST_ROUTES=health,config.
Ketiganya memakai database `meetmate_parity` dan setting yang sama (anchor
`x-parity-api-env` di docker-compose.yml). Dijalankan oleh `make parity-gateway`.
"""
import os
import time
import uuid

import httpx
import pytest
from sqlalchemy import text

from app.database import SessionLocal, engine as sa_engine
from app.models.user import User
from app.services.auth import create_access_token
from ensure_db import ensure_parity_db

TARGETS = {
    "direct": os.environ.get("PARITY_API_URL", "http://parity-api:8000"),
    "proxy": os.environ.get("PARITY_GW_PROXY_URL", "http://parity-gw-proxy:8000"),
    "native": os.environ.get("PARITY_GW_NATIVE_URL", "http://parity-gw-native:8000"),
}
# Host yang sama untuk semua target, supaya `Location` redirect bisa dibandingkan.
HOST = "kioku.test"
STARTUP_TIMEOUT_SECONDS = 90


@pytest.fixture(scope="session", autouse=True)
def _targets_ready():
    ensure_parity_db()
    deadline = time.monotonic() + STARTUP_TIMEOUT_SECONDS
    for name, url in TARGETS.items():
        while True:
            try:
                if httpx.get(f"{url}/health", timeout=2).status_code == 200:
                    break
            except httpx.HTTPError:
                pass
            if time.monotonic() > deadline:
                raise AssertionError(f"target {name} ({url}) tidak siap dalam {STARTUP_TIMEOUT_SECONDS} dtk")
            time.sleep(1)
    yield


@pytest.fixture(autouse=True)
def _clean_tables():
    with sa_engine.begin() as conn:
        tables = [
            r[0]
            for r in conn.execute(
                text("SELECT tablename FROM pg_tables WHERE schemaname='public' AND tablename <> 'alembic_version'")
            )
        ]
        conn.execute(text(f"TRUNCATE {', '.join(tables)} CASCADE"))
    yield


@pytest.fixture(scope="session")
def http():
    clients = {
        name: httpx.Client(base_url=url, headers={"host": HOST}, timeout=120, follow_redirects=False)
        for name, url in TARGETS.items()
    }
    yield clients
    for c in clients.values():
        c.close()


@pytest.fixture
def db():
    session = SessionLocal()
    yield session
    session.close()


@pytest.fixture
def organizer(db):
    """(user, header Authorization). Token dibuat langsung — tidak memanggil login,
    supaya tidak menghabiskan rate limit 10/menit."""
    user = User(email=f"org-{uuid.uuid4().hex[:6]}@kioku.test", name="Budi Organizer", password_hash="x")
    db.add(user)
    db.commit()
    return user, {"authorization": f"Bearer {create_access_token({'sub': str(user.id)})}"}


