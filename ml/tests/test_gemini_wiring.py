"""Prompt transkripsi dari file + alamat API Gemini dari GEMINI_BASE_URL.

Dua hal ini dibutuhkan rewrite Rust Tahap 1: prompt harus satu sumber (dibaca
Python dan Rust dari file yang sama), dan alamat API harus bisa diarahkan ke
server tiruan supaya Python dan Rust diuji terhadap respons yang sama.
"""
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
