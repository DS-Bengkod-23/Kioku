"""Harness paritas Tahap 6 (notulen + PDF), di atas `parity/meetings/mhelpers.py`.

Tambahan dibanding mhelpers: snapshot tabel notulen (`summaries`, `transcripts`, `notulen_versions`),
pengiriman notulen di latar (Python: task Celery yang diantrekan dijalankan di proses ini; Rust:
tunggu email di Mailhog), dan PDF dibandingkan lewat teks per halaman (pypdf), bukan byte.
"""
import json
import sys

from sqlalchemy import text

if "mhelpers" not in sys.modules:
    sys.path.insert(0, "/app/parity/meetings")
import mhelpers as mh  # noqa: E402
from mhelpers import SEED_TIME, U, Req, add_item, add_meeting, add_participant, pid, sid  # noqa: E402,F401

NOTULEN_TABLES = {
    "summaries": "SELECT m.title, s.tldr, s.decisions, s.topics FROM summaries s JOIN meetings m ON m.id = s.meeting_id"
                 " ORDER BY m.title",
    "transcripts": "SELECT m.title, t.segments FROM transcripts t JOIN meetings m ON m.id = t.meeting_id ORDER BY m.title",
    "notulen_versions": "SELECT m.title, v.kind::text, v.version, v.content, v.created_by, v.created_at"
                        " FROM notulen_versions v JOIN meetings m ON m.id = v.meeting_id ORDER BY m.title, v.version",
}


def seed_notulen(db, meeting_key, *, tldr="Ringkasan rapat", decisions=("Keputusan A",), topics=("Topik A",),
                 segments=None):
    """Ringkasan + transkrip untuk meeting yang sudah di-seed (`notulen_status` diatur lewat `add_meeting`)."""
    segments = segments if segments is not None else [
        {"speaker": "SPEAKER_00", "start": 0.0, "end": 1.5, "text": "Halo semua"},
        {"speaker": "SPEAKER_01", "start": 1.5, "end": 2.25, "text": "Lanjut ✓"},
        {"speaker": "SPEAKER_00", "start": 2.25, "end": 3.0, "text": "Oke"},
    ]
    db.execute(text("INSERT INTO summaries (id, meeting_id, tldr, decisions, topics) VALUES (:id, :m, :t, :d, :tp)"),
               dict(id=sid(f"sum:{meeting_key}"), m=sid(meeting_key), t=tldr, d=json.dumps(list(decisions)),
                    tp=json.dumps(list(topics))))
    db.execute(text("INSERT INTO transcripts (id, meeting_id, segments) VALUES (:id, :m, :s)"),
               dict(id=sid(f"tr:{meeting_key}"), m=sid(meeting_key), s=json.dumps(segments)))


def db_snapshot(db, norm) -> dict:
    out = mh.db_snapshot(db, norm)

    def n(v):
        if hasattr(v, "hex") and len(str(v)) == 36:
            return norm.uuid(str(v))
        if hasattr(v, "isoformat"):
            return mh.ts_norm(v)
        return norm.value(v)

    for name, sql in NOTULEN_TABLES.items():
        out[name] = [[n(v) for v in r.values()] for r in mh._rows(db, sql)]
    db.rollback()
    return out


def run_on(client, db, users, reqs, setup=None) -> dict:
    mh.truncate_all()
    mh.seed(db, users)
    if setup:
        setup(db)
        db.commit()
    norm = mh.Norm(users)
    ip = mh.next_ip()
    responses = [mh.response_snapshot(mh.CanonResponse(mh.send(client, r, ip)), norm) for r in reqs]
    return {"responses": responses, "db": db_snapshot(db, norm)}


def check(http, db, users, reqs, setup=None) -> dict:
    reqs = reqs if isinstance(reqs, list) else [reqs]
    want = run_on(http["direct"], db, users, reqs, setup)
    got = run_on(http["native"], db, users, reqs, setup)
    if got != want:
        raise AssertionError("native ≠ FastAPI:\n" + "\n".join(mh.diff(want, got)[:15]))
    return want
