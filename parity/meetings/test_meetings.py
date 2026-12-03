"""Kelompok `meetings`: CRUD, daftar/cari, RSVP, selesai, kunci & ubah absensi, email undangan."""
from datetime import date, datetime, timedelta, timezone

import pytest

from mhelpers import U, Req, add_attendance, add_item, add_meeting, add_notulen, add_recording, check, pid, sid

ORG, BUDI, SARI, LUAR = U("org", name="Ola Organizer"), U("budi", name="Budi"), U("sari", name="Sari"), U("luar")
USERS = [ORG, BUDI, SARI, LUAR]
M = "/api/v1/meetings"
MISSING = "00000000-0000-4000-8000-000000000000"


def one(db):
    add_meeting(db, "m1", ORG, [BUDI, SARI], outsiders=["tamu@luar.test"])


def with_notulen(status):
    def setup(db):
        add_meeting(db, "m1", ORG, [BUDI, SARI], notulen=status)
        add_notulen(db, "m1", published_versions=1 if status == "published" else 0)
        add_item(db, "m1", "Kirim laporan", "budi", due=date(2027, 2, 1), ai_assignee="Pak Budi")
        add_item(db, "m1", "Siapkan slide", "sari", status="done")
        add_recording(db, "m1")
        add_attendance(db, "m1", "budi")
    return setup


def many(db):
    base = datetime(2027, 3, 1, 1, 0, tzinfo=timezone.utc)
    add_meeting(db, "a", ORG, [BUDI], title="Alpha", start=base)
    add_meeting(db, "b", ORG, [SARI], title="Beta", start=base + timedelta(days=1), status="completed")
    add_meeting(db, "c", BUDI, [ORG], title="Gamma", start=base + timedelta(days=2))
    add_meeting(db, "d", BUDI, [SARI], title="Delta (bukan milik org)", start=base + timedelta(days=3))
    add_notulen(db, "a", tldr="Ringkasan anggaran 100%")
    add_recording(db, "c", status="transcribing")


CREATE = {"title": "Rapat Ü & <Tim>", "scheduled_at": "2027-01-15T09:30:00+07:00", "location": "Ruang 2",
          "duration_minutes": 45, "participant_emails": [BUDI.mail, "tamu@luar.test", BUDI.mail, ORG.mail]}

CASES = {
    # --- create (+ email undangan & QR)
    "create": ([Req("POST", f"{M}/", json=CREATE, as_user="org")], None),
    "create_naive_time_no_guests": ([Req("POST", f"{M}/", as_user="org", json={
        "title": "Solo", "scheduled_at": "2027-02-01T10:00", "participant_emails": []})], None),
    "create_no_token": ([Req("POST", f"{M}/", json=CREATE)], None),
    "create_bad_time": ([Req("POST", f"{M}/", as_user="org", json={**CREATE, "scheduled_at": "besok"})], None),
    "create_zero_duration": ([Req("POST", f"{M}/", as_user="org", json={**CREATE, "duration_minutes": 0})], None),
    # --- list & search
    "list_paged": ([Req("GET", f"{M}/?page=2&limit=2", as_user="org"), Req("GET", f"{M}/", as_user="org")], many),
    "list_filters": ([Req("GET", f"{M}/?status=scheduled&date_from=2020-01-01&date_to=2099-12-31", as_user="org"),
                      Req("GET", f"{M}/?date_from=2099-01-01", as_user="org")], many),
    "list_bad_status_500": ([Req("GET", f"{M}/?status=bogus", as_user="org")], many),
    "list_no_token": ([Req("GET", f"{M}/")], many),
    "search": ([Req("GET", f"{M}/search?q=alp", as_user="org"), Req("GET", f"{M}/search?q=anggaran", as_user="org"),
                Req("GET", f"{M}/search?q=anggaran", as_user="budi"), Req("GET", f"{M}/search?q=%25", as_user="sari")],
               many),
    "search_missing_q": ([Req("GET", f"{M}/search", as_user="org")], many),
    # --- detail
    "detail_organizer": ([Req("GET", f"{M}/{sid('m1')}", as_user="org")], with_notulen("draft")),
    "detail_peserta_draft_hidden": ([Req("GET", f"{M}/{sid('m1')}", as_user="budi")], with_notulen("draft")),
    "detail_peserta_published": ([Req("GET", f"{M}/{sid('m1')}", as_user="budi")], with_notulen("published")),
    "detail_not_participant": ([Req("GET", f"{M}/{sid('m1')}", as_user="luar")], one),
    "detail_missing": ([Req("GET", f"{M}/{MISSING}", as_user="org")], one),
    "detail_bad_uuid": ([Req("GET", f"{M}/abc", as_user="org")], one),
    "detail_soft_deleted": ([Req("GET", f"{M}/{sid('d')}", as_user="org")],
                            lambda db: add_meeting(db, "d", ORG, [BUDI], deleted=True)),
    # --- update
    "update_title_and_guests": ([Req("PATCH", f"{M}/{sid('m1')}", as_user="org", json={
        "title": "Rapat Baru", "location": None, "participant_emails": [SARI.mail, "baru@luar.test", ORG.mail]})], one),
    "update_time_with_new_guest": ([Req("PATCH", f"{M}/{sid('m1')}", as_user="org", json={
        "scheduled_at": "2027-03-01T08:00:00+07:00", "participant_emails": [BUDI.mail, SARI.mail, "tamu@luar.test",
                                                                             LUAR.mail]})], one),
    "update_by_peserta": ([Req("PATCH", f"{M}/{sid('m1')}", as_user="budi", json={"title": "x"})], one),
    "update_missing": ([Req("PATCH", f"{M}/{MISSING}", as_user="org", json={"title": "x"})], one),
    "update_null_title_409": ([Req("PATCH", f"{M}/{sid('m1')}", as_user="org", json={"title": None})], one),
    # --- complete
    "complete": ([Req("PATCH", f"{M}/{sid('m1')}/complete", as_user="org"),
                  Req("PATCH", f"{M}/{sid('m1')}/complete", as_user="org")],
                 lambda db: (one(db), add_attendance(db, "m1", "sari"))),
    "complete_by_peserta": ([Req("PATCH", f"{M}/{sid('m1')}/complete", as_user="budi")], one),
    # --- rsvp
    "rsvp": ([Req("PATCH", f"{M}/{sid('m1')}/rsvp", as_user="budi", json={"response": "tidak_hadir", "reason": "Sakit"}),
              Req("PATCH", f"{M}/{sid('m1')}/rsvp", as_user="sari", json={"response": "akan_hadir", "reason": "x"})], one),
    "rsvp_not_participant": ([Req("PATCH", f"{M}/{sid('m1')}/rsvp", as_user="luar", json={"response": "akan_hadir"})], one),
    "rsvp_missing": ([Req("PATCH", f"{M}/{MISSING}/rsvp", as_user="budi", json={"response": "akan_hadir"})], one),
    "rsvp_bad_value": ([Req("PATCH", f"{M}/{sid('m1')}/rsvp", as_user="budi", json={"response": "hadir"})], one),
    # --- delete
    "delete": ([Req("DELETE", f"{M}/{sid('m1')}", as_user="org"), Req("GET", f"{M}/{sid('m1')}", as_user="org")],
               with_notulen("published")),
    "delete_by_peserta": ([Req("DELETE", f"{M}/{sid('m1')}", as_user="budi")], one),
    "delete_missing": ([Req("DELETE", f"{M}/{MISSING}", as_user="org")], one),
    # --- absensi
    "lock": ([Req("PATCH", f"{M}/{sid('m1')}/attendance/lock", as_user="org")],
             lambda db: (one(db), add_attendance(db, "m1", "budi"))),
    "lock_by_peserta": ([Req("PATCH", f"{M}/{sid('m1')}/attendance/lock", as_user="budi")], one),
    "attendance_manual": ([
        Req("PATCH", f"{M}/{sid('m1')}/participants/{pid('m1', 'budi')}/attendance", as_user="org", json={"status": "hadir"}),
        Req("PATCH", f"{M}/{sid('m1')}/participants/{pid('m1', 'budi')}/attendance", as_user="org",
            json={"status": "tidak_hadir"}),
        Req("PATCH", f"{M}/{sid('m1')}/participants/{pid('m1', 'tamu@luar.test')}/attendance", as_user="org",
            json={"status": "hadir"})], one),
    "attendance_other_meeting": ([Req("PATCH", f"{M}/{sid('m1')}/participants/{pid('x', 'sari')}/attendance",
                                      as_user="org", json={"status": "hadir"})],
                                 lambda db: (one(db), add_meeting(db, "x", BUDI, [SARI], title="Lain"))),
    "attendance_by_peserta": ([Req("PATCH", f"{M}/{sid('m1')}/participants/{pid('m1', 'sari')}/attendance",
                                   as_user="budi", json={"status": "hadir"})], one),
    "attendance_bad_status": ([Req("PATCH", f"{M}/{sid('m1')}/participants/{pid('m1', 'sari')}/attendance",
                                   as_user="org", json={"status": "Hadir"})], one),
}


@pytest.mark.parametrize("name", list(CASES))
def test_meetings(http, db, name):
    reqs, setup = CASES[name]
    check(http, db, USERS, reqs, setup)
