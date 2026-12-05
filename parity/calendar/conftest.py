"""Harness paritas kelompok calendar (rewrite Tahap 7).

Sama dengan `parity/auth`: tiap kasus dijalankan dari keadaan yang sama ke FastAPI langsung
(`parity-api`, acuan) lalu ke gateway native (`parity-gw-native`), dan respons + isi DB + email
di server Google tiruan harus identik setelah dinormalisasi. Dijalankan oleh `make parity-calendar`
(subset: `make parity-calendar PARITY_K=callback`).
"""
import os
import time

import httpx
import pytest

pytest.register_assert_rewrite("chelpers", "mhelpers", "auth_helpers")

from app.database import SessionLocal
from ensure_db import ensure_parity_db
from chelpers import mh  # noqa: F401 — memuat mhelpers + auth_helpers

TARGETS = {
    "direct": os.environ.get("PARITY_API_URL", "http://parity-api:8000"),
    "native": os.environ.get("PARITY_GW_NATIVE_URL", "http://parity-gw-native:8000"),
}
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


@pytest.fixture(scope="session")
def http():
    clients = {name: httpx.Client(base_url=url, timeout=120, follow_redirects=False) for name, url in TARGETS.items()}
    yield clients
    for c in clients.values():
        c.close()


@pytest.fixture
def db():
    session = SessionLocal()
    yield session
    session.close()
