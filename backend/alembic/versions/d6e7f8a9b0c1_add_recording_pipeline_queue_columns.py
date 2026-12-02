"""add pipeline queue columns to recordings (rewrite Rust Tahap 1)

Worker Rust memakai tabel recordings sebagai antrean (PIPELINE_ENGINE=rust):
jumlah percobaan, jadwal percobaan berikutnya (backoff), dan kunci sementara
(lease) supaya rekaman milik worker yang mati diambil ulang. Additive saja:
Celery (PIPELINE_ENGINE=python) mengabaikan kolom ini.

Revision ID: d6e7f8a9b0c1
Revises: c5d6e7f8a9b0
Create Date: 2026-12-02

"""
from typing import Sequence, Union
from alembic import op
import sqlalchemy as sa

revision: str = "d6e7f8a9b0c1"
down_revision: Union[str, None] = "c5d6e7f8a9b0"
branch_labels: Union[str, Sequence[str], None] = None
depends_on: Union[str, Sequence[str], None] = None


def upgrade() -> None:
    op.add_column(
        "recordings",
        sa.Column("pipeline_attempts", sa.Integer(), nullable=False, server_default="0"),
    )
    op.add_column(
        "recordings",
        sa.Column("pipeline_next_attempt_at", sa.DateTime(timezone=True), nullable=True),
    )
    op.add_column(
        "recordings",
        sa.Column("pipeline_locked_until", sa.DateTime(timezone=True), nullable=True),
    )


def downgrade() -> None:
    op.drop_column("recordings", "pipeline_locked_until")
    op.drop_column("recordings", "pipeline_next_attempt_at")
    op.drop_column("recordings", "pipeline_attempts")
