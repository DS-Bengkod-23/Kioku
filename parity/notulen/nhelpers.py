"""Harness paritas Tahap 6 (notulen + PDF), di atas `parity/meetings/mhelpers.py`.

Tambahan dibanding mhelpers: snapshot tabel notulen (`summaries`, `transcripts`, `notulen_versions`),
pengiriman notulen di latar (Python: task Celery yang diantrekan dijalankan di proses ini; Rust:
tunggu email di Mailhog), dan PDF dibandingkan lewat teks per halaman (pypdf), bukan byte.
"""
import email
import email.header
import io
import json
import re
import sys
import time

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
    responses = [pdf_snapshot(mh.response_snapshot(mh.CanonResponse(mh.send(client, r, ip)), norm)) for r in reqs]
    return {"responses": responses, "db": db_snapshot(db, norm)}


def pdf_snapshot(snap: dict) -> dict:
    """Respons PDF: byte diganti teks per halaman (`pdf_pages`)."""
    if isinstance(snap.get("raw"), bytes) and snap["raw"].startswith(b"%PDF"):
        snap["raw"] = pdf_pages(snap["raw"])
    return snap


def check(http, db, users, reqs, setup=None) -> dict:
    reqs = reqs if isinstance(reqs, list) else [reqs]
    want = run_on(http["direct"], db, users, reqs, setup)
    got = run_on(http["native"], db, users, reqs, setup)
    if got != want:
        raise AssertionError("native ≠ FastAPI:\n" + "\n".join(mh.diff(want, got)[:15]))
    return want


# ---- pengiriman notulen di latar ------------------------------------------------------------


def drain_python_send() -> None:
    """Jalankan `send_notulen_task` yang diantrekan FastAPI, seperti worker Celery."""
    import app.tasks.send_notulen  # noqa: F401 — mendaftarkan task

    mh.drain_python_tasks()


def dist_count(db) -> int:
    n = db.execute(text("SELECT count(*) FROM email_logs WHERE type = 'distribution'")).scalar()
    db.rollback()
    return int(n or 0)


def _tokenized_recipient_count(db) -> int:
    n = db.execute(text("SELECT count(*) FROM invitations WHERE token <> ''")).scalar()
    db.rollback()
    return int(n or 0)


def settle_rust_send(db, before: int = 0, timeout: float = 15.0) -> None:
    """Pengiriman Rust di latar: `notulen_send::send` menulis seluruh baris `email_logs`
    distribution dalam satu commit setelah semua email terkirim. Tunggu sampai seluruh baris
    penerima bertoken masuk (atau langsung kembali bila tidak ada penerima bertoken)."""
    expected = _tokenized_recipient_count(db)
    if expected == 0:
        return
    target = before + expected
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if dist_count(db) >= target:
            return
        time.sleep(0.05)


def pdf_pages(data: bytes) -> list[str]:
    """Teks tiap halaman PDF (standar paritas PDF: jumlah halaman + teks per halaman sama).

    Pengecualian: baris tabel peserta. Python mengambil peserta tanpa ORDER BY (urutan tidak tentu),
    Rust memakai organizer dulu lalu urutan sisip (perbedaan disengaja sejak Tahap 4). Baris itu
    dikeluarkan dari halamannya (nomor urut dibuang) dan dibandingkan sebagai himpunan."""
    from pypdf import PdfReader

    pages, rows, in_table = [], [], False
    for page in PdfReader(io.BytesIO(data)).pages:
        kept = []
        for line in page.extract_text().split("\n"):
            if line.startswith("No Nama Jabatan"):
                in_table = True
            elif line.startswith("2.  LOKASI"):
                in_table = False
            elif in_table and re.match(r"\d+ ", line):
                rows.append(re.sub(r"^\d+ ", "", line))
                continue
            kept.append(line)
        pages.append("\n".join(kept))
    return {"pages": pages, "peserta_rows": sorted(rows)}


MSGID_RE = re.compile(r"^<[^<>@\s]+@([^<>@\s]+)>$")


def notulen_mail_snapshot(raws: list[str], norm) -> list:
    out = []
    for raw in raws:
        msg = email.message_from_string(raw)
        mid = msg["Message-ID"]
        root = msg["In-Reply-To"]
        if root is None:
            mid_n = norm.value(mid)  # v1: ID tetap per (meeting, peserta)
        else:
            m = MSGID_RE.match(mid or "")
            mid_n = f"<acak@{m.group(1)}>" if m else mid
        parts = []
        for part in msg.get_payload():
            payload = part.get_payload(decode=True)
            entry = [part.get_content_type(), part.get_content_charset(), part["Content-Transfer-Encoding"],
                     part["Content-Disposition"]]
            if part.get_content_maintype() == "text":
                entry.append(norm.value(payload.decode(part.get_content_charset()).replace("\r\n", "\n")))
            else:
                entry.append(pdf_pages(payload))
            parts.append(entry)
        out.append([msg["To"], str(email.header.make_header(email.header.decode_header(msg["Subject"]))), msg["From"],
                    msg.get_content_type(), mid_n, norm.value(root), norm.value(msg["References"]), parts])
    return sorted(out, key=lambda m: (m[0] or "", m[1] or ""))


def run_send(client, db, users, reqs, setup=None, direct=False) -> dict:
    """Seperti `run_on`, ditambah email notulen yang dikirim di latar."""
    mh.truncate_all()
    mh.seed(db, users)
    if setup:
        setup(db)
        db.commit()
    mh.purge_python_tasks()
    norm = mh.Norm(users)
    ip = mh.next_ip()
    marker = mh.mail_marker()
    responses = []
    for r in reqs:
        before = dist_count(db)
        raw_resp = mh.CanonResponse(mh.send(client, r, ip))
        responses.append(mh.response_snapshot(raw_resp, norm))
        if direct:
            drain_python_send()
        elif raw_resp.status_code == 200 and r.path.endswith(("/notulen/publish", "/notulen/resend")):
            settle_rust_send(db, before=before)
    time.sleep(0.3)
    return {"responses": responses, "db": db_snapshot(db, norm),
            "mail": notulen_mail_snapshot(mh.new_mails(marker), norm)}


def check_send(http, db, users, reqs, setup=None) -> dict:
    reqs = reqs if isinstance(reqs, list) else [reqs]
    want = run_send(http["direct"], db, users, reqs, setup, direct=True)
    got = run_send(http["native"], db, users, reqs, setup)
    if got != want:
        raise AssertionError("native ≠ FastAPI:\n" + "\n".join(mh.diff(want, got)[:15]))
    return want
