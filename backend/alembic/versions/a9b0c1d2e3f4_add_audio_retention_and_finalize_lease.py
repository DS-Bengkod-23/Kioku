"""add recordings.audio_deleted_at and recording_sessions.finalize_locked_until (rewrite Tahap 5)

`audio_deleted_at`: diisi job hapus audio otomatis (RECORDING_AUDIO_RETENTION_DAYS setelah
upload). File audionya hilang, tapi baris rekaman, transkrip, dan notulen tetap.

`finalize_locked_until`: kunci (lease) worker Rust saat menggabung + mengonversi potongan
sesi rekam langsung; tabel `recording_sessions` berstatus `finalizing` = antreannya.
Diabaikan jalur Celery.

Revision ID: a9b0c1d2e3f4
Revises: f8a9b0c1d2e3
Create Date: 2026-12-05

"""
from typing import Sequence, Union
from alembic import op
import sqlalchemy as sa

revision: str = "a9b0c1d2e3f4"
down_revision: Union[str, None] = "f8a9b0c1d2e3"
branch_labels: Union[str, Sequence[str], None] = None
depends_on: Union[str, Sequence[str], None] = None


def upgrade() -> None:
    op.add_column("recordings", sa.Column("audio_deleted_at", sa.DateTime(timezone=True), nullable=True))
    op.add_column(
        "recording_sessions",
        sa.Column("finalize_locked_until", sa.DateTime(timezone=True), nullable=True),
    )


def downgrade() -> None:
    op.drop_column("recording_sessions", "finalize_locked_until")
    op.drop_column("recordings", "audio_deleted_at")
