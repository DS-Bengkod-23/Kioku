"""Kelompok `checkin`: portal magic-link tanpa login. Aturan bisnis yang diuji: jendela waktu (tidak
boleh check-in setelah `scheduled_at + duration`), `attendance_locked`, idempoten setelah terkunci,
visibilitas notulen draft, action item hanya milik sendiri, rate limit per IP."""
from datetime import timedelta

import pytest

from mhelpers import U, Req, add_item, add_meeting, add_notulen, add_recording, check, now, sid

ORG, BUDI, SARI = U("org", name="Ola"), U("budi", name="Budi"), U("sari", name="Sari")
USERS = [ORG, BUDI, SARI]
C = "/api/v1/check-in"
TOK = "tok-m1-budi"


def running(notulen=None, locked=False):
    def setup(db):
        add_meeting(db, "m1", ORG, [BUDI, SARI], outsiders=["tamu@luar.test"], start=now() - timedelta(minutes=10),
                    duration=60, notulen=notulen, locked=locked)
        if notulen:
            add_notulen(db, "m1", published_versions=1 if notulen == "published" else 0)
            add_item(db, "m1", "Tugas Budi", "budi", ai_due="minggu depan")
            add_item(db, "m1", "Tugas Sari", "sari")
            add_recording(db, "m1", deleted=True)
    return setup


def ended(db):
    add_meeting(db, "m1", ORG, [BUDI], start=now() - timedelta(hours=3), duration=60)


def item(task):
    return sid(f"item:m1:{task}")


CASES = {
    "page_running": ([Req("GET", f"{C}/{TOK}")], running()),
    "page_ended_shows_locked": ([Req("GET", f"{C}/{TOK}")], ended),
    "page_published_own_items": ([Req("GET", f"{C}/{TOK}")], running("published")),
    "page_draft_hidden": ([Req("GET", f"{C}/{TOK}")], running("draft")),
    "page_guest_without_account": ([Req("GET", f"{C}/tok-m1-tamu@luar.test")], running()),
    "page_bad_token": ([Req("GET", f"{C}/salah")], running()),
    "confirm": ([Req("POST", f"{C}/{TOK}/confirm"), Req("GET", f"{C}/{TOK}")], running()),
    "confirm_again_after_lock": ([Req("POST", f"{C}/{TOK}/confirm"),
                                  Req("PATCH", f"/api/v1/meetings/{sid('m1')}/attendance/lock", as_user="org"),
                                  Req("POST", f"{C}/{TOK}/confirm")], running()),
    "confirm_locked": ([Req("POST", f"{C}/{TOK}/confirm")], running(locked=True)),
    "confirm_after_meeting_end": ([Req("POST", f"{C}/{TOK}/confirm")], ended),
    "confirm_bad_token": ([Req("POST", f"{C}/salah/confirm")], running()),
    "item_own": ([Req("PATCH", f"{C}/{TOK}/action-items/{item('Tugas Budi')}", json={"status": "done"})],
                 running("published")),
    "item_of_someone_else": ([Req("PATCH", f"{C}/{TOK}/action-items/{item('Tugas Sari')}", json={"status": "done"})],
                             running("published")),
    "item_while_draft": ([Req("PATCH", f"{C}/{TOK}/action-items/{item('Tugas Budi')}", json={"status": "done"})],
                         running("draft")),
    "item_bad_status": ([Req("PATCH", f"{C}/{TOK}/action-items/{item('Tugas Budi')}", json={"status": "selesai"})],
                        running("published")),
    # 31 request dari satu IP: 30 lolos, yang ke-31 ditolak 429 (kantong per endpoint per IP)
    "rate_limit": ([Req("GET", f"{C}/{TOK}") for _ in range(31)] + [Req("POST", f"{C}/{TOK}/confirm")], running()),
}


@pytest.mark.parametrize("name", list(CASES))
def test_checkin(http, db, name):
    reqs, setup = CASES[name]
    check(http, db, USERS, reqs, setup)
