"""Endpoint rekaman: upload (validasi isi ala mutagen, ganti rekaman lama), status, putar audio
(stream + 410 setelah dihapus otomatis), hapus."""
from datetime import date

import pytest
from sqlalchemy import text

from rhelpers import U, Req, add_item, add_meeting, add_notulen, add_recording, audio, check, sid

ORG, BUDI, SARI = U("org", name="Ola"), U("budi", name="Budi"), U("sari", name="Sari")
USERS = [ORG, BUDI, SARI]
M = "/api/v1/meetings"
MISSING = "00000000-0000-4000-8000-000000000000"


def rec(meeting="m1"):
    return f"{M}/{sid(meeting)}/recording"


def base(db):
    add_meeting(db, "m1", ORG, [BUDI])
    add_meeting(db, "lain", SARI, [], title="Rapat Lain")


def with_recording(status="completed", **kw):
    def setup(db):
        base(db)
        add_recording(db, "m1", status=status, data=audio("aac.m4a"), size=len(audio("aac.m4a")),
                      steps={"transcribe": "completed"}, **kw)
    return setup


def with_results(db):
    """Rekaman selesai + notulen + action item AI & manual (upload pengganti membersihkan yang AI)."""
    with_recording()(db)
    add_notulen(db, "m1")
    add_item(db, "m1", "Tugas dari AI", "budi", due=date(2027, 2, 1))
    add_item(db, "m1", "Tugas manual", "budi", source="manual")
    db.execute(text("UPDATE meetings SET notulen_status = 'draft' WHERE id = :m"), {"m": sid("m1")})


def upload(name, data, meeting="m1", user="org", field="file", ctype="application/octet-stream"):
    return Req("POST", rec(meeting), as_user=user, files={field: (name, data, ctype)})


CASES = {
    # --- upload: sukses per format, isi tidak cocok, bukan audio
    "upload_mp3": ([upload("Rapat Final.MP3", audio("cbr_lame.mp3"))], base),
    "upload_m4a": ([upload("rapat.m4a", audio("aac.m4a"))], base),
    "upload_wav": ([upload("rapat.wav", audio("pcm16.wav"))], base),
    "upload_vbr_mp3": ([upload("vbr.mp3", audio("vbr_no_xing.mp3"))], base),
    "upload_mp4_as_mp4": ([upload("video.mp4", audio("aac.mp4"))], base),
    "upload_wav_named_mp3": ([upload("salah.mp3", audio("pcm16.wav"))], base),
    "upload_flac_named_m4a": ([upload("salah.m4a", audio("audio.flac"))], base),
    "upload_text_named_mp3": ([upload("teks.mp3", audio("not_audio.txt"))], base),
    "upload_truncated_m4a": ([upload("potong.m4a", audio("truncated.m4a"))], base),
    "upload_bad_extension": ([upload("rapat.flac", audio("audio.flac"))], base),
    "upload_no_extension": ([upload("rapat", audio("cbr_lame.mp3"))], base),
    # --- upload: izin & validasi request
    "upload_by_peserta": ([upload("r.mp3", audio("cbr_lame.mp3"), user="budi")], base),
    "upload_missing_meeting": ([upload("r.mp3", audio("cbr_lame.mp3"), meeting="tidak-ada")], base),
    "upload_unknown_meeting": ([Req("POST", f"{M}/{MISSING}/recording", as_user="org",
                                    files={"file": ("r.mp3", audio("cbr_lame.mp3"), "audio/mpeg")})], base),
    "upload_no_file_bad_uuid": ([Req("POST", f"{M}/bukan-uuid/recording", as_user="org", data={"lain": "x"})], base),
    "upload_file_as_text": ([Req("POST", rec(), as_user="org", data={"file": "bukan file"})], base),
    "upload_no_token": ([Req("POST", rec(), files={"file": ("r.mp3", audio("cbr_lame.mp3"), "audio/mpeg")})], base),
    "upload_while_processing": ([upload("r.mp3", audio("cbr_lame.mp3"))], with_recording("transcribing")),
    "upload_replaces_old": ([upload("baru.wav", audio("pcm8_mono.wav")), Req("GET", f"{M}/{sid('m1')}", as_user="org")],
                            with_results),
    "upload_after_failed": ([upload("baru.mp3", audio("no_id3.mp3"))], with_recording("failed", error="gagal")),
    # --- status
    "status_peserta": ([Req("GET", f"{rec()}/status", as_user="budi")], with_recording("failed", error="Gemini error")),
    "status_outsider": ([Req("GET", f"{rec()}/status", as_user="sari")], with_recording()),
    "status_none": ([Req("GET", f"{rec()}/status", as_user="org")], base),
    "status_missing_meeting": ([Req("GET", f"{M}/{MISSING}/recording/status", as_user="org")], base),
    "status_bad_uuid": ([Req("GET", f"{M}/x/recording/status", as_user="org")], base),
    # --- audio
    "audio_stream": ([Req("GET", f"{rec()}/audio", as_user="budi")], with_recording()),
    "audio_deleted_410": ([Req("GET", f"{rec()}/audio", as_user="budi")], with_recording(deleted_audio=True)),
    "audio_object_missing": ([Req("GET", f"{rec()}/audio", as_user="org")],
                             lambda db: (base(db), add_recording(db, "m1", key="recordings/hilang.mp3"))),
    "audio_outsider": ([Req("GET", f"{rec()}/audio", as_user="sari")], with_recording()),
    "audio_none": ([Req("GET", f"{rec()}/audio", as_user="org")], base),
    # --- delete
    "delete": ([Req("DELETE", rec(), as_user="org"), Req("GET", f"{rec()}/status", as_user="org")], with_results),
    "delete_processing": ([Req("DELETE", rec(), as_user="org")], with_recording("extracting")),
    "delete_by_peserta": ([Req("DELETE", rec(), as_user="budi")], with_recording()),
    "delete_none": ([Req("DELETE", rec(), as_user="org")], base),
}


@pytest.mark.parametrize("name", list(CASES))
def test_recordings(http, db, name):
    reqs, setup = CASES[name]
    check(http, db, USERS, reqs, setup)
