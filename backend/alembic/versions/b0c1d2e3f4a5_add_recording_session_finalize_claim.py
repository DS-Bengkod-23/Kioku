"""add recording_sessions.finalize_claim (fencing token finalize worker Rust)

Setiap klaim finalize worker Rust menulis UUID baru di sini; semua tulisan klaim itu (perpanjang
kunci, tandai finalized/failed) disaring dengan nilai ini. Berbeda dengan `finalize_locked_until`
yang berubah tiap heartbeat, nilai ini tetap selama satu klaim, jadi heartbeat yang terputus di
tengah jalan tidak bisa membuat klaim yang sah kehilangan haknya menulis hasil.
`finalize_locked_until` tetap dipakai sebagai waktu habis kunci. Diabaikan jalur Celery.

Revision ID: b0c1d2e3f4a5
Revises: a9b0c1d2e3f4
Create Date: 2026-12-05

"""
from typing import Sequence, Union
from alembic import op
import sqlalchemy as sa
from sqlalchemy.dialects import postgresql

revision: str = "b0c1d2e3f4a5"
down_revision: Union[str, None] = "a9b0c1d2e3f4"
branch_labels: Union[str, Sequence[str], None] = None
depends_on: Union[str, Sequence[str], None] = None


def upgrade() -> None:
    op.add_column("recording_sessions", sa.Column("finalize_claim", postgresql.UUID(as_uuid=True), nullable=True))


def downgrade() -> None:
    op.drop_column("recording_sessions", "finalize_claim")
