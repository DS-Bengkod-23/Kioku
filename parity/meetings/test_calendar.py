"""Sync Google Calendar yang dipicu kelompok `meetings` (buat/ubah/hapus rapat, peserta keluar).

Python: task Celery yang diantrekan FastAPI dijalankan harness seperti worker. Rust: sync berjalan
di latar gateway. Dibandingkan: request ke Google tiruan (body JSON, token Bearer), baris
`calendar_sync_events`, dan kredensial (token didekripsi, `connected`)."""
from datetime import timedelta

import pytest
from cryptography.fernet import Fernet
from sqlalchemy import text

from app.config import settings
from mhelpers import SEED_TIME, U, Req, add_meeting, check, now, pid, sid

ORG, BUDI, SARI, LUAR = U("org", name="Ola"), U("budi", name="Budi"), U("sari", name="Sari"), U("luar")
USERS = [ORG, BUDI, SARI, LUAR]
M = "/api/v1/meetings"


def add_cred(db, user: U, *, expired=False, connected=True, refresh=True):
    f = Fernet(settings.GOOGLE_TOKEN_ENCRYPTION_KEY.encode())
    db.execute(text(
        "INSERT INTO google_calendar_credentials (id, user_id, access_token, refresh_token, token_expiry, connected,"
        " created_at, updated_at) VALUES (:id, :u, :a, :r, :x, :c, :t, :t)"
    ), dict(id=sid(f"cred:{user.key}"), u=user.id, a=f.encrypt(f"acc-lama-{user.key}".encode()).decode(),
            r=f.encrypt(f"ref-{user.key}".encode()).decode() if refresh else None,
            x=now() + (timedelta(hours=-1) if expired else timedelta(days=1)), c=connected, t=SEED_TIME))


def add_event(db, meeting_key, pkey, event_id):
    db.execute(text(
        "INSERT INTO calendar_sync_events (id, meeting_participant_id, google_event_id, created_at)"
        " VALUES (:id, :p, :e, :t)"
    ), dict(id=sid(f"ev:{meeting_key}:{pkey}"), p=pid(meeting_key, pkey), e=event_id, t=SEED_TIME))


def creds(db, budi_expired=True):
    add_cred(db, ORG)
    add_cred(db, BUDI, expired=budi_expired)
    add_cred(db, LUAR)  # terhubung tapi bukan peserta: tidak disentuh


def synced(db):
    creds(db, budi_expired=False)
    add_meeting(db, "m1", ORG, [BUDI, SARI])
    add_event(db, "m1", "organizer", "evt-lama-org")
    add_event(db, "m1", "budi", "evt-lama-budi")


CREATE = {"title": "Rapat Sync", "scheduled_at": "2027-01-15T09:30:00+07:00", "location": "Ruang 2",
          "duration_minutes": 90, "participant_emails": [BUDI.mail, SARI.mail]}

CASES = {
    "create_refreshes_and_inserts": ([Req("POST", f"{M}/", json=CREATE, as_user="org")], creds, {}),
    "update_patches_existing": ([Req("PATCH", f"{M}/{sid('m1')}", as_user="org", json={"title": "Judul Baru"})],
                                synced, {}),
    "patch_404_recreates": ([Req("PATCH", f"{M}/{sid('m1')}", as_user="org", json={"location": None})],
                            synced, {"patch_404": True}),
    "removed_guest_event_deleted": ([Req("PATCH", f"{M}/{sid('m1')}", as_user="org",
                                         json={"participant_emails": [SARI.mail]})], synced, {}),
    "delete_meeting_deletes_events": ([Req("DELETE", f"{M}/{sid('m1')}", as_user="org")], synced, {}),
    "invalid_grant_disconnects": ([Req("POST", f"{M}/", json=CREATE, as_user="org")], creds, {"invalid_grant": True}),
}


@pytest.mark.parametrize("name", list(CASES))
def test_calendar(http, db, name):
    reqs, setup, scenario = CASES[name]
    check(http, db, USERS, reqs, setup, calendar=scenario)


def test_rapid_updates_do_not_duplicate_events(http, db):
    """Dua PATCH bersamaan (Rust saja): sync per meeting harus bergiliran → satu event per peserta."""
    from concurrent.futures import ThreadPoolExecutor

    import httpx

    from auth_helpers import access_token_for, seed
    from mhelpers import gcal, settle_rust_sync, truncate_all

    truncate_all()
    seed(db, USERS)
    creds(db, budi_expired=False)
    add_meeting(db, "m1", ORG, [BUDI, SARI])
    db.commit()
    gcal("/_gcal/reset", method="POST", json={})
    h = {"authorization": f"Bearer {access_token_for(ORG.id)}"}
    url = f"{str(http['native'].base_url).rstrip('/')}{M}/{sid('m1')}"
    with ThreadPoolExecutor(2) as pool:
        codes = list(pool.map(lambda body: httpx.patch(url, json=body, headers=h, timeout=30).status_code,
                              [{"title": "Satu"}, {"location": "Dua"}]))
    assert codes == [200, 200]
    settle_rust_sync()
    posts = [c for c in gcal("/_gcal/requests").json() if c["method"] == "POST"]
    rows = db.execute(text("SELECT count(*) FROM calendar_sync_events")).scalar()
    db.rollback()
    assert (len(posts), rows) == (2, 2), "satu event per peserta terhubung (org & budi), tanpa duplikat"
