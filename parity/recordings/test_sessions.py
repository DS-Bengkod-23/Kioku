"""Sesi rekam langsung: mulai, kirim potongan (byte mentah, idempoten), selesai (klaim atomik,
409 `missing_indices`), status. Finalize-nya sendiri dites per engine di `parity/tests`."""
import pytest

from rhelpers import U, Req, add_meeting, add_recording, add_session, check, session_id, sid

ORG, BUDI = U("org", name="Ola"), U("budi", name="Budi")
USERS = [ORG, BUDI]
M = "/api/v1/meetings"
MISSING = "00000000-0000-4000-8000-000000000000"


def sessions(meeting="m1"):
    return f"{M}/{sid(meeting)}/recording/sessions"


def sess(meeting="m1", skey="s1"):
    return f"{sessions(meeting)}/{session_id(meeting, skey)}"


def chunk(i, data=b"\x1aE\xdf\xa3potongan", meeting="m1", skey="s1", user="org"):
    return Req("PUT", f"{sess(meeting, skey)}/chunks/{i}", as_user=user, content=data,
               headers={"content-type": "application/octet-stream"})


def base(db):
    add_meeting(db, "m1", ORG, [BUDI])


def with_session(status="recording", chunks=(), **kw):
    def setup(db):
        base(db)
        add_session(db, "m1", status=status, chunks=chunks, **kw)
    return setup


def deleted_meeting(db):
    add_meeting(db, "m1", ORG, [BUDI], deleted=True)


START = {"mime_type": "audio/webm;codecs=opus"}

CASES = {
    # --- mulai
    "start": ([Req("POST", sessions(), as_user="org", json=START)], base),
    "start_ogg_upper": ([Req("POST", sessions(), as_user="org", json={"mime_type": "  AUDIO/OGG ; codecs=opus"})], base),
    "start_video_mime": ([Req("POST", sessions(), as_user="org", json={"mime_type": "video/webm"})], base),
    "start_missing_mime": ([Req("POST", sessions(), as_user="org", json={})], base),
    "start_bad_json": ([Req("POST", sessions(), as_user="org", content=b"{rusak", headers={"content-type": "application/json"})],
                       base),
    "start_second_active": ([Req("POST", sessions(), as_user="org", json=START)], with_session(chunks=(0, 1))),
    "start_after_failed": ([Req("POST", sessions(), as_user="org", json=START)], with_session("failed", error="x")),
    "start_while_processing": ([Req("POST", sessions(), as_user="org", json=START)],
                               lambda db: (base(db), add_recording(db, "m1", status="queued"))),
    "start_by_peserta": ([Req("POST", sessions(), as_user="budi", json=START)], base),
    "start_deleted_meeting": ([Req("POST", sessions(), as_user="org", json=START)], deleted_meeting),
    # --- potongan
    "chunks_and_overwrite": ([chunk(0), chunk(1), chunk(0, b"ganti"), Req("GET", sess(), as_user="org")],
                             with_session()),
    "chunk_out_of_range": ([chunk(792), chunk(-1)], with_session()),
    "chunk_bad_index": ([chunk("satu"), Req("PUT", f"{sessions()}/bukan/chunks/x", as_user="org", content=b"a")],
                        with_session()),
    "chunk_empty": ([chunk(0, b"")], with_session()),
    "chunk_too_big": ([chunk(0, b"a" * (5 * 1024 * 1024 + 1))], with_session()),
    "chunk_not_recording": ([chunk(0)], with_session("finalizing", chunks=(0,))),
    "chunk_other_meeting": ([chunk(0, meeting="m2")], lambda db: (with_session()(db), add_meeting(db, "m2", ORG, [], title="M2"))),
    "chunk_by_peserta": ([chunk(0, user="budi")], with_session()),
    # --- selesai
    "finish": ([Req("POST", f"{sess()}/finish", as_user="org", json={"total_chunks": 3}),
                Req("POST", f"{sess()}/finish", as_user="org", json={"total_chunks": 3})], with_session(chunks=(0, 1, 2))),
    "finish_missing": ([Req("POST", f"{sess()}/finish", as_user="org", json={"total_chunks": 5})],
                       with_session(chunks=(0, 2))),
    "finish_out_of_range": ([Req("POST", f"{sess()}/finish", as_user="org", json={"total_chunks": 0}),
                             Req("POST", f"{sess()}/finish", as_user="org", json={"total_chunks": 793})], with_session()),
    "finish_bad_total": ([Req("POST", f"{sess()}/finish", as_user="org", json={"total_chunks": "dua"})], with_session()),
    "finish_retry_failed": ([Req("POST", f"{sess()}/finish", as_user="org", json={"total_chunks": 2})],
                            with_session("failed", chunks=(0, 1), error="Konversi audio gagal: x")),
    "finish_abandoned": ([Req("POST", f"{sess()}/finish", as_user="org", json={"total_chunks": 1})],
                         with_session("abandoned")),
    "finish_failed_while_other_active": ([Req("POST", f"{sess()}/finish", as_user="org", json={"total_chunks": 1})],
                                         lambda db: (with_session("failed", chunks=(0,))(db),
                                                     add_session(db, "m1", "s2", chunks=(0,)))),
    # --- status
    "get": ([Req("GET", sess(), as_user="org")], with_session("failed", chunks=(0,), error="Potongan hilang")),
    "get_unknown": ([Req("GET", f"{sessions()}/{MISSING}", as_user="org")], with_session()),
    "get_by_peserta": ([Req("GET", sess(), as_user="budi")], with_session()),
}


@pytest.mark.parametrize("name", list(CASES))
def test_sessions(http, db, name):
    reqs, setup = CASES[name]
    check(http, db, USERS, reqs, setup)

