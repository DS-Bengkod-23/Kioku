"""Kelompok `action_items`: siapa boleh ubah apa (organizer vs assignee vs peserta lain),
visibilitas draft (404, bukan 403), `source=manual`, `notulen_edited_at` (tidak untuk toggle status)."""
from datetime import date

import pytest

from mhelpers import U, Req, add_item, add_meeting, add_notulen, check, pid, sid

ORG, BUDI, SARI = U("org", name="Ola"), U("budi", name="Budi"), U("sari", name="Sari")
USERS = [ORG, BUDI, SARI]
M, A = "/api/v1/meetings", "/api/v1/action-items"
MISSING = "00000000-0000-4000-8000-000000000000"


def notulen(status):
    def setup(db):
        add_meeting(db, "m1", ORG, [BUDI, SARI], notulen=status)
        add_meeting(db, "x", SARI, [BUDI], title="Rapat Lain", notulen="published")
        add_notulen(db, "m1")
        add_item(db, "m1", "Kirim laporan", "budi", due=date(2027, 2, 1), ai_assignee="Pak Budi", ai_due="Jumat")
        add_item(db, "m1", "Siapkan slide", "sari", status="done")
        add_item(db, "x", "Tugas rapat lain", "budi", source="manual")
    return setup


def item(task, meeting="m1"):
    return sid(f"item:{meeting}:{task}")


CASES = {
    # --- create
    "create": ([Req("POST", f"{M}/{sid('m1')}/action-items", as_user="org", json={
        "task": "Booking ruang", "assignee_participant_id": str(pid("m1", "sari")), "due_date": "2027-02-10"})],
        notulen("draft")),
    "create_assignee_other_meeting": ([Req("POST", f"{M}/{sid('m1')}/action-items", as_user="org", json={
        "task": "x", "assignee_participant_id": str(pid("x", "budi"))})], notulen("draft")),
    "create_by_peserta": ([Req("POST", f"{M}/{sid('m1')}/action-items", as_user="budi", json={"task": "x"})],
                          notulen("published")),
    "create_bad_due_date": ([Req("POST", f"{M}/{sid('m1')}/action-items", as_user="org",
                                 json={"task": "x", "due_date": "10/02/2027"})], notulen("draft")),
    # --- update
    "assignee_toggles_status": ([Req("PATCH", f"{A}/{item('Kirim laporan')}", as_user="budi", json={"status": "done"})],
                                notulen("published")),
    "assignee_cannot_edit_task": ([Req("PATCH", f"{A}/{item('Kirim laporan')}", as_user="budi", json={"task": "x"})],
                                  notulen("published")),
    "other_peserta_cannot_toggle": ([Req("PATCH", f"{A}/{item('Kirim laporan')}", as_user="sari",
                                         json={"status": "done"})], notulen("published")),
    "organizer_edits_all": ([Req("PATCH", f"{A}/{item('Kirim laporan')}", as_user="org", json={
        "task": "  Kirim laporan final ", "due_date": None, "assignee_participant_id": str(pid("m1", "sari"))}),
        Req("PATCH", f"{A}/{item('Siapkan slide')}", as_user="org", json={"dismiss_review": True, "status": "open"})],
        notulen("draft")),
    "peserta_while_draft_404": ([Req("PATCH", f"{A}/{item('Kirim laporan')}", as_user="budi", json={"status": "done"})],
                                notulen("draft")),
    "blank_task_422": ([Req("PATCH", f"{A}/{item('Kirim laporan')}", as_user="org", json={"task": "   "})],
                       notulen("draft")),
    "update_missing": ([Req("PATCH", f"{A}/{MISSING}", as_user="org", json={"status": "done"})], notulen("draft")),
    # --- delete
    "delete": ([Req("DELETE", f"{A}/{item('Kirim laporan')}", as_user="org")], notulen("draft")),
    "delete_by_peserta": ([Req("DELETE", f"{A}/{item('Kirim laporan')}", as_user="budi")], notulen("published")),
    "delete_missing": ([Req("DELETE", f"{A}/{MISSING}", as_user="org")], notulen("draft")),
    # --- milik saya
    "mine_published_only": ([Req("GET", "/api/v1/me/action-items", as_user="budi"),
                             Req("GET", "/api/v1/me/action-items?status=open", as_user="budi")], notulen("draft")),
    "mine_after_publish": ([Req("GET", "/api/v1/me/action-items", as_user="budi")], notulen("published")),
    "mine_bad_status": ([Req("GET", "/api/v1/me/action-items?status=selesai", as_user="budi")], notulen("draft")),
    "mine_no_token": ([Req("GET", "/api/v1/me/action-items")], notulen("draft")),
}


@pytest.mark.parametrize("name", list(CASES))
def test_action_items(http, db, name):
    reqs, setup = CASES[name]
    check(http, db, USERS, reqs, setup)
