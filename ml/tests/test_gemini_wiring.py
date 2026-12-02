"""Prompt transkripsi dari file + alamat API Gemini dari GEMINI_BASE_URL.

Dua hal ini dibutuhkan rewrite Rust Tahap 1: prompt harus satu sumber (dibaca
Python dan Rust dari file yang sama), dan alamat API harus bisa diarahkan ke
server tiruan supaya Python dan Rust diuji terhadap respons yang sama.
"""
import types

import pytest

from ml import extract, transcribe

# Teks persis prompt yang dulu ditulis inline di _transcribe_gemini. Memindahkannya
# ke file tidak boleh mengubah satu karakter pun.
PINNED_TRANSCRIBE_PROMPT = (
    "Transcribe this meeting recording accurately and completely, in the language spoken. "
    "Identify each distinct speaker by their voice and label them consistently as "
    "SPEAKER_00, SPEAKER_01, SPEAKER_02, etc. — the same person must keep the same label "
    "everywhere they speak in the recording. "
    "Split the transcript into segments, one segment per continuous utterance by a single speaker, "
    "in chronological order. "
    "Return ONLY a JSON array with this exact shape, nothing else:\n"
    '[{"speaker": "SPEAKER_00", "text": "..."}, {"speaker": "SPEAKER_01", "text": "..."}]'
)


def test_transcription_prompt_is_read_from_file_unchanged():
    assert transcribe._transcription_prompt() == PINNED_TRANSCRIBE_PROMPT


class _ClientCreated(Exception):
    pass


@pytest.fixture
def captured_client_kwargs(monkeypatch):
    captured = {}

    def fake_client(**kwargs):
        captured.update(kwargs)
        raise _ClientCreated

    monkeypatch.setattr(transcribe.genai, "Client", fake_client)
    monkeypatch.setattr(extract.genai, "Client", fake_client)
    monkeypatch.setenv("LLM_PROVIDER", "gemini")
    monkeypatch.setenv("GEMINI_API_KEY", "test-key")
    monkeypatch.setenv("GEMINI_MODEL", "test-model")
    monkeypatch.setenv("GEMINI_BASE_URL", "http://mock-gemini:8090/")
    monkeypatch.setenv("LLM_TRANSCRIBE_TIMEOUT_SECONDS", "300")
    monkeypatch.setenv("LLM_EXTRACT_TIMEOUT_SECONDS", "120")
    monkeypatch.setenv("GEMINI_FILE_PROCESSING_TIMEOUT_SECONDS", "120")
    monkeypatch.setenv("GEMINI_FILE_POLL_INTERVAL_SECONDS", "2")
    return captured


def test_transcribe_client_uses_gemini_base_url(captured_client_kwargs, tmp_path):
    audio = tmp_path / "a.m4a"
    audio.write_bytes(b"x")

    with pytest.raises(_ClientCreated):
        transcribe._transcribe_gemini(str(audio))

    assert captured_client_kwargs["http_options"].base_url == "http://mock-gemini:8090/"


def test_extract_client_uses_gemini_base_url(captured_client_kwargs):
    # _complete_gemini membungkus semua error jadi RuntimeError "tidak bisa diakses".
    with pytest.raises(RuntimeError):
        extract._complete_gemini("prompt")

    assert captured_client_kwargs["http_options"].base_url == "http://mock-gemini:8090/"


class _AlwaysProcessingClient:
    """Client Gemini palsu: file yang diupload tidak pernah keluar dari PROCESSING."""

    def __init__(self, **kwargs):
        processing = types.SimpleNamespace(name="files/abc", state=types.SimpleNamespace(name="PROCESSING"))
        self.files = types.SimpleNamespace(
            upload=lambda **kw: processing,
            get=lambda **kw: processing,
            delete=lambda **kw: None,
        )


def test_file_processing_wait_follows_env(captured_client_kwargs, monkeypatch, tmp_path):
    # Batas tunggu & jeda cek file Gemini dari .env, bukan angka tetap di kode.
    monkeypatch.setattr(transcribe.genai, "Client", _AlwaysProcessingClient)
    monkeypatch.setenv("GEMINI_FILE_PROCESSING_TIMEOUT_SECONDS", "10")
    monkeypatch.setenv("GEMINI_FILE_POLL_INTERVAL_SECONDS", "5")
    sleeps = []
    monkeypatch.setattr(transcribe.time, "sleep", sleeps.append)
    audio = tmp_path / "a.m4a"
    audio.write_bytes(b"x")

    with pytest.raises(RuntimeError, match="Timeout menunggu file selesai diproses Gemini"):
        transcribe._transcribe_gemini(str(audio))

    assert sleeps == [5, 5]


@pytest.mark.parametrize("missing", ["GEMINI_BASE_URL", "LLM_EXTRACT_TIMEOUT_SECONDS"])
def test_extract_missing_setting_is_reported_as_config_error(captured_client_kwargs, monkeypatch, missing):
    # .env lama (dibaca ml/evaluation/evaluate.py) tanpa setting baru: pesannya harus
    # menunjuk setting yang kurang, bukan dibungkus jadi "Gemini tidak bisa diakses".
    monkeypatch.delenv(missing)

    with pytest.raises(RuntimeError, match=f"^{missing} tidak ditemukan di environment"):
        extract._complete_gemini("prompt")
