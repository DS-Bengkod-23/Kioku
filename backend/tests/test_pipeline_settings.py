"""Setting Tahap 1 rewrite Rust: saklar engine pipeline + batas & antrean worker Rust."""
import pytest
from pydantic import ValidationError

from app.config import Settings


def _default(name: str):
    return Settings.model_fields[name].default


def test_pipeline_engine_defaults_to_python():
    # Default HARUS python: deploy yang belum menjalankan worker Rust tidak boleh
    # tiba-tiba berhenti memproses rekaman.
    assert _default("PIPELINE_ENGINE") == "python"


def test_pipeline_engine_rejects_unknown_value(monkeypatch):
    monkeypatch.setenv("PIPELINE_ENGINE", "golang")
    with pytest.raises(ValidationError):
        Settings()


def test_pipeline_engine_accepts_rust(monkeypatch):
    monkeypatch.setenv("PIPELINE_ENGINE", "rust")
    assert Settings().PIPELINE_ENGINE == "rust"


def test_pipeline_worker_defaults():
    assert _default("PIPELINE_MAX_CONCURRENT") == 3
    assert _default("PIPELINE_LEASE_SECONDS") == 300
    assert _default("PIPELINE_POLL_INTERVAL_SECONDS") == 5
    assert _default("CELERY_WORKER_CONCURRENCY") == 2


def test_gemini_file_processing_wait_defaults():
    # Dulu angka tetap di ml/transcribe.py (tunggu maks 120 dtk, cek tiap 2 dtk).
    assert _default("GEMINI_FILE_PROCESSING_TIMEOUT_SECONDS") == 120
    assert _default("GEMINI_FILE_POLL_INTERVAL_SECONDS") == 2


def test_gemini_base_url_defaults_to_official_endpoint():
    assert _default("GEMINI_BASE_URL") == "https://generativelanguage.googleapis.com/"


def test_celery_worker_uses_configured_concurrency():
    from app.config import settings
    from app.worker import celery_app

    assert celery_app.conf.worker_concurrency == settings.CELERY_WORKER_CONCURRENCY


def test_gemini_file_poll_interval_must_be_positive(monkeypatch):
    # 0 membuat loop tunggu file Gemini (PROCESSING) berputar tanpa jeda dan tanpa
    # pernah mencapai GEMINI_FILE_PROCESSING_TIMEOUT_SECONDS.
    monkeypatch.setenv("GEMINI_FILE_POLL_INTERVAL_SECONDS", "0")
    with pytest.raises(ValidationError):
        Settings()
