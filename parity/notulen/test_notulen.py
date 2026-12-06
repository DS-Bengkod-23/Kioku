"""Kelompok `notulen`: edit ringkasan dan ganti nama speaker (hanya organizer; validasi Pydantic;
`notulen_edited_at` hanya untuk edit ringkasan)."""
import pytest

from nhelpers import U, Req, add_meeting, check, seed_notulen, sid

ORG, BUDI = U("org", name="Ola"), U("budi", name="Budi")
USERS = [ORG, BUDI]
M = "/api/v1/meetings"


def draft(with_notulen=True):
    def setup(db):
        add_meeting(db, "m1", ORG, [BUDI], notulen="draft" if with_notulen else None)
        if with_notulen:
            seed_notulen(db, "m1")
    return setup


def summary(body, as_user="org"):
    return Req("PATCH", f"{M}/{sid('m1')}/summary", as_user=as_user, json=body)


def speakers(body, as_user="org"):
    return Req("PATCH", f"{M}/{sid('m1')}/transcript/speakers", as_user=as_user, json=body)


CASES = {
    "summary_ok": ([summary({"tldr": "  Baru  ", "decisions": [" a ", "  "], "topics": None})], draft()),
    "summary_empty_body_marks_edited": ([summary({})], draft()),
    "summary_not_organizer_403": ([summary({"tldr": "x"}, as_user="budi")], draft()),
    "summary_blank_tldr_422": ([summary({"tldr": "   ", "decisions": [1, "ok", None], "topics": "x"})], draft()),
    "summary_no_notulen_404": ([summary({"tldr": "x"})], draft(with_notulen=False)),
    "speakers_ok": ([speakers({"renames": {"SPEAKER_00": "  Ola ", "SPEAKER_01": "SPEAKER_00"}})], draft()),
    "speakers_unknown_label_400": ([speakers({"renames": {"SPEAKER_00": "Ola", "SPEAKER_09": "X"}})], draft()),
    "speakers_empty_422": ([speakers({"renames": {}}), speakers({"renames": {"A": 1, "B": None}}),
                            speakers({"renames": {"SPEAKER_00": "   "}}), speakers({})], draft()),
}


@pytest.mark.parametrize("name", list(CASES))
def test_notulen(http, db, name):
    reqs, setup = CASES[name]
    check(http, db, USERS, reqs, setup)


# ---- publish / kirim ulang (+ email & PDF di latar) ------------------------------------------

from datetime import date  # noqa: E402

from nhelpers import add_item, add_participant, check_send  # noqa: E402
import mhelpers  # noqa: E402

SARI = U("sari", name="Sari")
SEND_USERS = [ORG, BUDI, SARI]


def ready():
    """Draft lengkap: 2 peserta bertoken (Budi, Sari), 1 tamu tanpa token, organizer tanpa undangan."""
    def setup(db):
        add_meeting(db, "m1", ORG, [BUDI, SARI], notulen="draft", title="Rapat Anggaran Q4")
        add_participant(db, "m1", "tamu", "tamu@luar.test", None, token=False)
        mhelpers.add_attendance(db, "m1", "budi")
        seed_notulen(db, "m1", decisions=("Anggaran disetujui", "Rapat lanjutan Jumat"), topics=("Anggaran", "Jadwal"))
        add_item(db, "m1", "Kirim laporan ke https://drive.example.com/folder/AbCdEfGhIjKlMnOpQrStUvWxYz0123456789",
                 "budi", due=date(2027, 2, 1))
        add_item(db, "m1", "Siapkan ruang", "sari", source="manual")
        add_item(db, "m1", "Cek anggaran", None, ai_assignee="Pak Andi")
    return setup


def publish(as_user="org"):
    return Req("POST", f"{M}/{sid('m1')}/notulen/publish", as_user=as_user)


def resend(as_user="org"):
    return Req("POST", f"{M}/{sid('m1')}/notulen/resend", as_user=as_user)


SEND_CASES = {
    "publish_ok": [publish()],
    "publish_twice_409": [publish(), publish()],
    "resend_no_changes_409": [resend(), publish(), resend()],
    "resend_after_edit_ok": [publish(), summary({"tldr": "Ringkasan baru"}), resend()],
    "publish_not_organizer_403": [publish(as_user="budi")],
}


@pytest.mark.parametrize("name", list(SEND_CASES))
def test_publish(http, db, name):
    check_send(http, db, SEND_USERS, SEND_CASES[name], ready())


# ---- unduh PDF ----------------------------------------------------------------------------------

from nhelpers import SEED_TIME, check  # noqa: E402,F811


def long_published():
    """40 peserta + 30 action item (task dengan URL panjang) → beberapa halaman, header tabel diulang."""
    def setup(db):
        ready()(db)
        db.execute(mhelpers.text("UPDATE meetings SET notulen_status = 'published' WHERE id = :m"), dict(m=sid("m1")))
        db.execute(mhelpers.text(
            "INSERT INTO notulen_versions (id, meeting_id, kind, version, content, created_at) VALUES"
            " (:id, :m, 'published', 1, '{}', :c)"), dict(id=sid("nv:m1:1"), m=sid("m1"), c=SEED_TIME))
        for i in range(40):
            add_participant(db, "m1", f"p{i:02d}", f"peserta{i:02d}@luar.test", None, token=False)
        for i in range(30):
            add_item(db, "m1", f"Tugas {i:02d} lihat https://drive.example.com/folder/{'x' * 60}", "budi" if i % 2 else None,
                     due=date(2027, 3, 1 + i % 28))
    return setup


def pdf(as_user="org"):
    return Req("GET", f"{M}/{sid('m1')}/notulen.pdf", as_user=as_user)


def checkin_pdf(who="budi"):
    return Req("GET", f"/api/v1/check-in/tok-m1-{who}/notulen.pdf")


PDF_CASES = {
    "pdf_organizer_draft": ([pdf()], ready()),
    "pdf_participant_draft_404": ([pdf(as_user="budi")], ready()),
    "pdf_long_published": ([pdf(as_user="budi")], long_published()),
    "checkin_pdf_own_items": ([checkin_pdf("budi"), checkin_pdf("sari")], long_published()),
    "checkin_pdf_draft_404": ([checkin_pdf("budi"), Req("GET", "/api/v1/check-in/tidak-ada/notulen.pdf")], ready()),
}


@pytest.mark.parametrize("name", list(PDF_CASES))
def test_pdf(http, db, name):
    reqs, setup = PDF_CASES[name]
    check(http, db, SEND_USERS, reqs, setup)


# ---- regresi review Tahap 6: settle >1 dtk & balapan publish/resend serentak ------------------


def test_settle_rust_send_waits_past_one_second(db):
    import threading
    import time
    import uuid

    from nhelpers import settle_rust_send

    mhelpers.truncate_all()
    mhelpers.seed(db, [ORG, BUDI])
    add_meeting(db, "m1", ORG, [BUDI], notulen="draft")
    db.commit()

    def delayed_insert():
        time.sleep(1.2)
        with db.get_bind().begin() as conn:
            conn.execute(
                mhelpers.text(
                    "INSERT INTO email_logs (id, recipient, type, meeting_id, sent_at, status) "
                    "VALUES (:id, :r, 'distribution', :m, :t, 'sent')"
                ),
                dict(id=uuid.uuid4(), r=BUDI.mail, m=sid("m1"), t=SEED_TIME),
            )

    worker = threading.Thread(target=delayed_insert)
    worker.start()
    try:
        settle_rust_send(db)
        n = db.execute(mhelpers.text("SELECT count(*) FROM email_logs WHERE type = 'distribution'")).scalar()
        db.rollback()
        assert n == 1
    finally:
        worker.join(timeout=5.0)


@pytest.mark.parametrize("engine", ["direct", "native"])
def test_concurrent_publish_and_resend(http, db, engine):
    from concurrent.futures import ThreadPoolExecutor
    import threading

    import httpx
    from auth_helpers import access_token_for
    from nhelpers import dist_count, drain_python_send, settle_rust_send

    mhelpers.truncate_all()
    mhelpers.seed(db, SEND_USERS)
    ready()(db)
    db.commit()
    mhelpers.purge_python_tasks()

    base_url = str(http[engine].base_url)
    headers = {"authorization": f"Bearer {access_token_for(ORG.id)}"}
    base_path = f"{M}/{sid('m1')}"

    def burst(path: str, n_workers: int = 6) -> list[int]:
        barrier = threading.Barrier(n_workers)

        def call(_: int) -> int:
            with httpx.Client(base_url=base_url, timeout=15.0) as c:
                barrier.wait(timeout=5.0)
                return c.post(path, headers=headers).status_code

        with ThreadPoolExecutor(max_workers=n_workers) as pool:
            return sorted(pool.map(call, range(n_workers)))

    before = dist_count(db)
    assert burst(f"{base_path}/notulen/publish") == [200, 409, 409, 409, 409, 409]
    drain_python_send() if engine == "direct" else settle_rust_send(db, before=before)

    versions = db.execute(
        mhelpers.text("SELECT version FROM notulen_versions WHERE kind = 'published' ORDER BY version")
    ).scalars().all()
    dist_after_pub = dist_count(db)
    assert versions == [1]
    assert dist_after_pub == 2

    assert http[engine].patch(f"{base_path}/summary", json={"tldr": "Revisi serentak"}, headers=headers).status_code == 200
    before = dist_count(db)
    assert burst(f"{base_path}/notulen/resend") == [200, 409, 409, 409, 409, 409]
    drain_python_send() if engine == "direct" else settle_rust_send(db, before=before)

    versions = db.execute(
        mhelpers.text("SELECT version FROM notulen_versions WHERE kind = 'published' ORDER BY version")
    ).scalars().all()
    dist_after_resend = db.execute(
        mhelpers.text("SELECT count(*) FROM email_logs WHERE type = 'distribution'")
    ).scalar()
    db.rollback()
    assert versions == [1, 2]
    assert dist_after_resend == 4
