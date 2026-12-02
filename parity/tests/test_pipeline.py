"""Paritas pipeline rekaman: hasil yang diharapkan ditulis literal, berlaku untuk engine Python dan Rust.

Angka timestamp dihitung manual dari aturan transcribe.py (proporsional jumlah
karakter, minimal 0,5 dtk, dibulatkan 2 desimal) supaya test tidak sekadar
mengulang rumus implementasinya.
"""
import json
import re
from datetime import date, datetime, timezone
from pathlib import Path

import pytest
from sqlalchemy import select

from app.models.action_item import ActionItem, ActionItemSource
from app.models.meeting import Meeting, MeetingStatus, NotulenStatus
from app.models.notulen_version import NotulenVersion, NotulenVersionKind
from app.models.participant import MeetingParticipant
from app.models.recording import ProcessingStatus, Recording
from app.models.summary import Summary
from app.models.transcript import Transcript

from conftest import run_engine, seed_meeting, seed_recording, wav_bytes

PROMPTS = Path("/app/ml/prompts")
FIXTURE_M4A = Path("/app/backend/tests/fixtures/tiny.m4a")

MEMBERS = [
    {"name": "Ani Peserta", "email": "ani@kioku.test"},
    {"email": "tamu@luar.test"},  # tamu tanpa akun: namanya = email
]

TRANSCRIPT_JSON = [
    {"speaker": "SPEAKER_00", "text": "Selamat pagi semua, kita mulai."},  # 31 karakter
    {"speaker": "SPEAKER_01", "text": "   "},  # kosong setelah strip → dibuang
    {"text": "Saya setuju dengan rencana {anggaran} é—ok."},  # tanpa speaker → SPEAKER_00; 43 karakter (bukan byte)
    {"speaker": "SPEAKER_02", "text": "Ani akan kirim laporan."},  # 23 karakter
]
# durasi 2,0 dtk, total 97 karakter: 0,6392 / 0,8866 / max(0,4742; 0,5)
EXPECTED_SEGMENTS = [
    {"speaker": "SPEAKER_00", "start": 0.0, "end": 0.64, "text": "Selamat pagi semua, kita mulai."},
    {"speaker": "SPEAKER_00", "start": 0.64, "end": 1.53, "text": "Saya setuju dengan rencana {anggaran} é—ok."},
    {"speaker": "SPEAKER_02", "start": 1.53, "end": 2.03, "text": "Ani akan kirim laporan."},
]
TRANSCRIPT_TEXT = (
    "SPEAKER_00: Selamat pagi semua, kita mulai.\n"
    "SPEAKER_00: Saya setuju dengan rencana {anggaran} é—ok.\n"
    "SPEAKER_02: Ani akan kirim laporan."
)
SUMMARY_JSON = {"tldr": "Rapat membahas anggaran.", "decisions": ["Anggaran disetujui"], "topics": ["Anggaran", "Laporan"]}
ACTION_ITEMS_JSON = {
    "action_items": [
        {"task": "Kirim laporan keuangan", "assignee_name": "Ani Peserta", "due_date_text": "2026-12-10"},
        {"task": "Siapkan ruang rapat", "assignee_name": "Pak Joko", "due_date_text": "minggu depan"},
        {"task": "Konfirmasi vendor", "assignee_name": "tamu@luar.test", "due_date_text": "20261211"},
        {"task": "Rangkum masukan", "assignee_name": None, "due_date_text": "  "},
    ]
}


def ok(payload) -> dict:
    return {"text": json.dumps(payload, ensure_ascii=False)}


def happy_generate(**override) -> dict:
    gen = {
        "transcribe": [ok(TRANSCRIPT_JSON)],
        "summary": [ok(SUMMARY_JSON)],
        "action_items": [ok(ACTION_ITEMS_JSON)],
    }
    gen.update(override)
    return gen


def _prompt(name: str) -> str:
    return (PROMPTS / name).read_text(encoding="utf-8")


def _reload(db, model, id_):
    db.expire_all()
    return db.get(model, id_)


# --------------------------------------------------------------------------- sukses


def test_happy_path_stores_draft_notulen_exactly(db, mock, engine):
    meeting = seed_meeting(db, MEMBERS)
    # Sisa percobaan lama: transcript/summary/AI item dihapus, item manual organizer dipertahankan.
    db.add(Transcript(meeting_id=meeting.id, segments=[{"speaker": "X", "start": 0, "end": 1, "text": "lama"}]))
    db.add(Summary(meeting_id=meeting.id, tldr="lama", decisions=[], topics=[]))
    db.add(ActionItem(meeting_id=meeting.id, task="Item AI lama", source=ActionItemSource.ai))
    db.add(ActionItem(meeting_id=meeting.id, task="Tugas manual organizer", source=ActionItemSource.manual))
    db.commit()
    audio = wav_bytes(2.0)
    mock.reset({"generate": happy_generate()})
    rec = seed_recording(db, meeting, "rapat.wav", audio)

    run_engine(engine, rec)

    rec = _reload(db, Recording, rec.id)
    assert rec.processing_status == ProcessingStatus.completed
    assert rec.processing_steps == {"upload": "completed", "transcribe": "completed", "diarize": "completed", "extract": "completed"}
    assert rec.error_message is None
    meeting = _reload(db, Meeting, meeting.id)
    assert meeting.status == MeetingStatus.completed
    assert meeting.attendance_locked is True

    transcript = db.scalars(select(Transcript).where(Transcript.meeting_id == meeting.id)).one()
    assert transcript.segments == EXPECTED_SEGMENTS
    summary = db.scalars(select(Summary).where(Summary.meeting_id == meeting.id)).one()
    assert (summary.tldr, summary.decisions, summary.topics) == (
        "Rapat membahas anggaran.", ["Anggaran disetujui"], ["Anggaran", "Laporan"]
    )

    by_email = {p.email: p.id for p in db.scalars(select(MeetingParticipant).where(MeetingParticipant.meeting_id == meeting.id))}
    items = {
        i.task: (i.source, i.assignee_participant_id, i.due_date, i.ai_assignee_text, i.ai_due_date_text)
        for i in db.scalars(select(ActionItem).where(ActionItem.meeting_id == meeting.id))
    }
    assert items == {
        "Tugas manual organizer": (ActionItemSource.manual, None, None, None, None),
        "Kirim laporan keuangan": (ActionItemSource.ai, by_email["ani@kioku.test"], date(2026, 12, 10), None, None),
        "Siapkan ruang rapat": (ActionItemSource.ai, None, None, "Pak Joko", "minggu depan"),
        "Konfirmasi vendor": (ActionItemSource.ai, by_email["tamu@luar.test"], date(2026, 12, 11), None, None),
        "Rangkum masukan": (ActionItemSource.ai, None, None, None, None),
    }

    versions = db.scalars(select(NotulenVersion).where(NotulenVersion.meeting_id == meeting.id)).all()
    assert [(v.kind, v.version, v.created_by) for v in versions] == [(NotulenVersionKind.ai, None, None)]
    assert versions[0].content == {**SUMMARY_JSON, "action_items": ACTION_ITEMS_JSON["action_items"]}

    # ---- apa yang dikirim ke Gemini
    starts = mock.requests("upload_start")
    assert [(r["mime_type"], r["declared_size"], r["protocol"], r["command"]) for r in starts] == [
        ("audio/wav", str(len(audio)), "resumable", "start")
    ]
    # body pembuka upload persis seperti SDK Python (snake_case, ukuran berupa angka)
    assert starts[0]["body"] == {"file": {"mime_type": "audio/wav", "size_bytes": len(audio)}}
    assert starts[0]["content_type"].startswith("application/json")
    assert sum(r["size"] for r in mock.requests("upload_chunk")) == len(audio)
    assert mock.requests("upload_chunk")[-1]["command"] == "upload, finalize"

    (tr,) = mock.requests("generate_transcribe")
    assert tr["prompt"] == _prompt("transcribe.txt")
    assert tr["model_action"] == "parity-model:generateContent"
    assert tr["generation_config"] == {"responseMimeType": "application/json"}
    # Bentuk persis kiriman SDK Python (kunci dalam snake_case); Rust wajib meniru.
    file_part = tr["parts"][0]["fileData"]
    assert set(file_part) == {"file_uri", "mime_type"}
    assert file_part["mime_type"] == "audio/wav"
    assert file_part["file_uri"].startswith("http://mock-gemini:8090/v1/files/")
    assert tr["parts"][1] == {}  # bagian kedua = prompt teks (teksnya dicek lewat tr["prompt"])

    (sm,) = mock.requests("generate_summary")
    assert sm["prompt"] == _prompt("summary.txt").format(transcript=TRANSCRIPT_TEXT)
    assert sm["generation_config"] == {"responseMimeType": "application/json"}

    (ai,) = mock.requests("generate_action_items")
    names_line = re.search(r"Peserta rapat: (.*)", ai["prompt"]).group(1)
    # Python tidak menetapkan urutan peserta (relasi tanpa order_by) → bandingkan sebagai himpunan.
    assert sorted(names_line.split(", ")) == ["Ani Peserta", "Budi Organizer", "tamu@luar.test"]
    expected_ai_prompt = _prompt("action_items.txt").format(transcript=TRANSCRIPT_TEXT, participant_names=names_line)
    assert ai["prompt"] == expected_ai_prompt

    assert len(mock.requests("delete_file")) == 1


@pytest.mark.parametrize("previous_status", [None, NotulenStatus.published])
def test_completed_recording_leaves_notulen_as_unedited_draft(db, mock, engine, previous_status):
    # save_ai_results menandai notulen sebagai draft (tanpa ini organizer dapat 404 saat
    # publish), juga saat notulen lama sudah pernah dipublikasikan lalu diproses ulang.
    meeting = seed_meeting(db, MEMBERS)
    meeting.notulen_status = previous_status
    meeting.notulen_edited_at = datetime.now(timezone.utc) if previous_status else None
    db.commit()
    mock.reset({"generate": happy_generate()})
    rec = seed_recording(db, meeting, "rapat.wav", wav_bytes(2.0))

    run_engine(engine, rec)

    assert _reload(db, Recording, rec.id).processing_status == ProcessingStatus.completed
    meeting = _reload(db, Meeting, meeting.id)
    assert (meeting.notulen_status, meeting.notulen_edited_at) == (NotulenStatus.draft, None)


def test_file_still_processing_is_polled_until_active(db, mock, engine):
    meeting = seed_meeting(db, MEMBERS)
    mock.reset({"upload_state": "PROCESSING", "get_states": ["PROCESSING", "ACTIVE"], "generate": happy_generate()})
    rec = seed_recording(db, meeting, "rapat.wav", wav_bytes(2.0))

    run_engine(engine, rec)

    assert _reload(db, Recording, rec.id).processing_status == ProcessingStatus.completed
    assert len(mock.requests("get_file")) == 2


def test_action_items_as_top_level_list_is_accepted(db, mock, engine):
    meeting = seed_meeting(db, MEMBERS)
    mock.reset({"generate": happy_generate(action_items=[ok(ACTION_ITEMS_JSON["action_items"][:1])])})
    rec = seed_recording(db, meeting, "rapat.wav", wav_bytes(2.0))

    run_engine(engine, rec)

    assert _reload(db, Recording, rec.id).processing_status == ProcessingStatus.completed
    tasks = [i.task for i in db.scalars(select(ActionItem).where(ActionItem.meeting_id == meeting.id))]
    assert tasks == ["Kirim laporan keuangan"]


def test_non_string_speaker_on_blank_text_is_dropped(db, mock, engine):
    # Python membuang segmen bertext kosong SEBELUM speaker divalidasi TranscriptSegment,
    # jadi speaker bukan-string di segmen kosong tidak menggagalkan rekaman.
    meeting = seed_meeting(db, MEMBERS)
    raw = [{"speaker": 1, "text": "  "}, {"speaker": "SPEAKER_00", "text": "halo"}]
    mock.reset({"generate": happy_generate(transcribe=[ok(raw)])})
    rec = seed_recording(db, meeting, "rapat.wav", wav_bytes(2.0))

    run_engine(engine, rec)

    rec = _reload(db, Recording, rec.id)
    assert rec.processing_status == ProcessingStatus.completed, rec.error_message
    (seg,) = db.scalars(select(Transcript).where(Transcript.meeting_id == meeting.id)).one().segments
    assert (seg["speaker"], seg["text"]) == ("SPEAKER_00", "halo")


def test_m4a_duration_comes_from_ffprobe(db, mock, engine):
    meeting = seed_meeting(db, MEMBERS)
    mock.reset({"generate": happy_generate(transcribe=[ok([{"speaker": "SPEAKER_00", "text": "satu"}])])})
    rec = seed_recording(db, meeting, "rapat.m4a", FIXTURE_M4A.read_bytes())

    run_engine(engine, rec)

    assert _reload(db, Recording, rec.id).processing_status == ProcessingStatus.completed
    (seg,) = db.scalars(select(Transcript).where(Transcript.meeting_id == meeting.id)).one().segments
    # soundfile tidak bisa membaca m4a → durasi dari ffprobe = 1,000000 dtk (diukur dari fixture)
    assert seg["start"] == 0.0 and seg["end"] == 1.0
    assert mock.requests("upload_start")[0]["mime_type"] == "audio/mp4"


def test_transient_server_error_is_retried_then_succeeds(db, mock, engine):
    meeting = seed_meeting(db, MEMBERS)
    err = {"status": 500, "error": {"code": 500, "message": "boom", "status": "INTERNAL"}}
    mock.reset({"generate": happy_generate(transcribe=[err, ok(TRANSCRIPT_JSON)])})
    rec = seed_recording(db, meeting, "rapat.wav", wav_bytes(2.0))

    run_engine(engine, rec)

    rec = _reload(db, Recording, rec.id)
    assert rec.processing_status == ProcessingStatus.completed
    assert len(mock.requests("upload_start")) == 2
    assert len(mock.requests("delete_file")) == 2  # file Gemini dihapus juga di percobaan yang gagal


# --------------------------------------------------------------------------- gagal


FAILURE_CASES = {
    # nama: (skenario mock, error_message yang diharapkan, jumlah percobaan transkripsi).
    # Pesan yang seluruhnya buatan kode Kioku dikunci UTUH; yang ekornya dari library
    # (error SDK, parser JSON, Pydantic) cukup awalannya — lihat EXACT_MESSAGES.
    "client_error_is_permanent": (
        {"generate": happy_generate(transcribe=[{"status": 400, "error": {"code": 400, "message": "bad", "status": "INVALID_ARGUMENT"}}])},
        "Gemini STT gagal (permanen): ",
        1,
    ),
    "empty_text_is_permanent": (
        {"generate": happy_generate(transcribe=[{"empty": True, "finish_reason": "SAFETY"}])},
        "Gemini tidak mengembalikan teks transkrip (finish_reason=FinishReason.SAFETY, finish_message=None)",
        1,
    ),
    "blocked_prompt_is_permanent": (
        {"generate": happy_generate(transcribe=[{"no_candidates": True, "block_reason": "SAFETY"}])},
        "Gemini tidak mengembalikan hasil (prompt diblokir: BlockedReason.SAFETY)",
        1,
    ),
    "uploaded_file_failed_retries_until_exhausted": (
        {"upload_state": "FAILED", "generate": happy_generate()},
        "Gemini STT gagal: Gemini gagal memproses file audio yang diupload: None",
        4,
    ),
    "invalid_json_retries_until_exhausted": (
        {"generate": happy_generate(transcribe=[{"text": "bukan json"}])},
        "Output Gemini bukan JSON valid: ",
        4,
    ),
    "no_segments_retries_until_exhausted": (
        {"generate": happy_generate(transcribe=[ok([{"speaker": "SPEAKER_00", "text": "  "}])])},
        "Gemini tidak mengembalikan segmen transkrip",
        4,
    ),
    "summary_schema_mismatch_retries_until_exhausted": (
        {"generate": happy_generate(summary=[ok({"tldr": "x", "decisions": "bukan list", "topics": []})])},
        "Output LLM tidak sesuai skema SummaryResult",
        4,
    ),
    "action_items_missing_key_retries_until_exhausted": (
        {"generate": happy_generate(action_items=[ok({"items": []})])},
        "Output LLM tidak punya key 'action_items': {\"items\": []}",
        4,
    ),
}


@pytest.mark.parametrize("case", list(FAILURE_CASES))
def test_failure_is_recorded_with_message(db, mock, engine, case):
    scenario, expected_message, attempts = FAILURE_CASES[case]
    meeting = seed_meeting(db, MEMBERS)
    mock.reset(scenario)
    rec = seed_recording(db, meeting, "rapat.wav", wav_bytes(2.0))

    run_engine(engine, rec)

    rec = _reload(db, Recording, rec.id)
    assert rec.processing_status == ProcessingStatus.failed
    if case in EXACT_MESSAGES:
        assert rec.error_message == expected_message
    else:
        assert rec.error_message.startswith(expected_message), rec.error_message
    assert len(mock.requests("upload_start")) == attempts
    assert len(mock.requests("delete_file")) == attempts
    # gagal tidak boleh meninggalkan hasil setengah jadi
    assert db.scalars(select(Summary).where(Summary.meeting_id == meeting.id)).first() is None
    assert _reload(db, Meeting, meeting.id).status != MeetingStatus.completed


def test_rate_limit_429_is_retried_by_rust_but_permanent_in_python(db, mock, engine):
    # PERUBAHAN DISENGAJA (keputusan user 2026-12-02): Python menganggap 429 permanen,
    # worker Rust mencoba ulang karena batas per menit bisa pulih sendiri.
    meeting = seed_meeting(db, MEMBERS)
    err = {"status": 429, "error": {"code": 429, "message": "quota", "status": "RESOURCE_EXHAUSTED"}}
    mock.reset({"generate": happy_generate(transcribe=[err, ok(TRANSCRIPT_JSON)])})
    rec = seed_recording(db, meeting, "rapat.wav", wav_bytes(2.0))

    run_engine(engine, rec)

    rec = _reload(db, Recording, rec.id)
    if engine == "python":
        assert rec.processing_status == ProcessingStatus.failed
        assert rec.error_message.startswith("Gemini STT gagal (permanen): 429 RESOURCE_EXHAUSTED")
        assert len(mock.requests("upload_start")) == 1
    else:
        assert rec.processing_status == ProcessingStatus.completed
        assert len(mock.requests("upload_start")) == 2


def test_celery_skips_recording_already_claimed_by_rust(db, mock, engine):
    # Saklar python→rust saat task Celery masih antre di Redis: worker Rust sudah
    # mengambil rekamannya (pipeline_attempts > 0), jadi Celery tidak boleh ikut memproses.
    if engine != "python":
        pytest.skip("khusus task Celery")
    meeting = seed_meeting(db, MEMBERS)
    mock.reset({"generate": happy_generate()})
    rec = seed_recording(db, meeting, "rapat.wav", wav_bytes(2.0))
    rec.pipeline_attempts = 1
    rec.processing_status = ProcessingStatus.transcribing
    db.commit()

    run_engine(engine, rec)

    rec = _reload(db, Recording, rec.id)
    assert (rec.processing_status, rec.processing_steps, rec.error_message) == (ProcessingStatus.transcribing, None, None)
    assert mock.requests() == []


# Pesan yang seluruhnya dibentuk kode Kioku (bukan teks library) → Rust wajib sama persis.
EXACT_MESSAGES = {
    "empty_text_is_permanent",
    "blocked_prompt_is_permanent",
    "uploaded_file_failed_retries_until_exhausted",
    "no_segments_retries_until_exhausted",
    "action_items_missing_key_retries_until_exhausted",
}
