"""Data lintas engine: yang ditulis Rust harus terbaca & bisa diubah Python, dan sebaliknya
(saklar `GATEWAY_RUST_ROUTES` bisa dipindah kapan saja tanpa merusak data)."""
import pytest
from sqlalchemy import text

from auth_helpers import access_token_for, seed
from mhelpers import U, canon, truncate_all

ORG, BUDI = U("org", name="Ola"), U("budi", name="Budi")
CREATE = {"title": "Lintas Engine", "scheduled_at": "2099-01-01T09:00:00Z", "duration_minutes": 60,
          "participant_emails": [BUDI.mail]}


def h(user: U) -> dict:
    return {"authorization": f"Bearer {access_token_for(user.id)}"}


@pytest.fixture
def fresh(db):
    truncate_all()
    seed(db, [ORG, BUDI])


@pytest.mark.parametrize("writer,reader", [("native", "direct"), ("direct", "native")])
def test_meeting_written_by_one_engine_is_readable_by_the_other(http, db, fresh, writer, reader):
    created = http[writer].post("/api/v1/meetings/", json=CREATE, headers=h(ORG))
    assert created.status_code == 201
    mid = created.json()["id"]
    a = http[writer].get(f"/api/v1/meetings/{mid}", headers=h(ORG))
    b = http[reader].get(f"/api/v1/meetings/{mid}", headers=h(ORG))
    assert (a.status_code, b.status_code) == (200, 200)
    assert canon(a.json()) == canon(b.json())
    # diubah engine lain, lalu dibaca balik oleh penulis
    upd = http[reader].patch(f"/api/v1/meetings/{mid}", json={"title": "Diubah"}, headers=h(ORG))
    assert upd.status_code == 200
    assert http[writer].get("/api/v1/meetings/", headers=h(BUDI)).json()["items"][0]["title"] == "Diubah"
    # token undangan buatan satu engine dipakai check-in di engine lain
    token = next(p["checkin_token"] for p in a.json()["participants"] if p["email"] == BUDI.mail)
    assert len(token) == 43
    page = http[reader].get(f"/api/v1/check-in/{token}")
    assert page.status_code == 200 and page.json()["participant_name"] == "Budi"
    assert http[reader].post(f"/api/v1/check-in/{token}/confirm").status_code == 200
    assert http[writer].get(f"/api/v1/check-in/{token}").json()["already_checked_in"] is True


@pytest.mark.parametrize("writer,reader", [("native", "direct"), ("direct", "native")])
def test_verification_link_from_one_engine_is_confirmed_by_the_other(http, db, fresh, writer, reader):
    from mhelpers import verify_token_from_mail

    mail = f"lintas.{writer}@example.com"
    body = {"name": "Lintas", "email": mail, "password": "rahasia123"}
    assert http[writer].post("/api/v1/auth/register", json=body).status_code == 201
    login = {"email": mail, "password": "rahasia123"}
    assert http[reader].post("/api/v1/auth/login", json=login).status_code == 403
    confirmed = http[reader].post("/api/v1/auth/verify-email/confirm", json={"token": verify_token_from_mail(mail),
                                                                                 "password": "rahasia123"})
    assert confirmed.status_code == 200
    assert http[writer].post("/api/v1/auth/login", json=login).status_code == 200


@pytest.mark.parametrize("writer,reader", [("native", "direct"), ("direct", "native")])
def test_action_item_written_by_one_engine_is_used_by_the_other(http, db, fresh, writer, reader):
    mid = http[writer].post("/api/v1/meetings/", json=CREATE, headers=h(ORG)).json()["id"]
    detail = http[writer].get(f"/api/v1/meetings/{mid}", headers=h(ORG)).json()
    budi_pid = next(p["id"] for p in detail["participants"] if p["email"] == BUDI.mail)
    item = http[writer].post(f"/api/v1/meetings/{mid}/action-items", headers=h(ORG),
                             json={"task": "Lintas", "assignee_participant_id": budi_pid, "due_date": "2099-01-05"})
    assert item.status_code == 201
    source = db.execute(text("SELECT source::text FROM action_items WHERE id = :i"), {"i": item.json()["id"]}).scalar()
    db.rollback()
    assert source == "manual"
    db.execute(text("UPDATE meetings SET notulen_status = 'published' WHERE id = :m"), {"m": mid})
    db.commit()
    mine = http[reader].get("/api/v1/me/action-items", headers=h(BUDI)).json()["items"]
    assert [(i["task"], i["due_date"], i["status"]) for i in mine] == [("Lintas", "2099-01-05", "open")]
    toggled = http[reader].patch(f"/api/v1/action-items/{item.json()['id']}", json={"status": "done"}, headers=h(BUDI))
    assert toggled.status_code == 200
    back = http[writer].get(f"/api/v1/meetings/{mid}", headers=h(BUDI)).json()["action_items"]
    assert [(i["task"], i["status"], i["assignee"]["name"]) for i in back] == [("Lintas", "done", "Budi")]
