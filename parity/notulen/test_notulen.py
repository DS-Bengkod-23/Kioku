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
