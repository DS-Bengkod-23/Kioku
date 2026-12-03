"""add pipeline_givebacks to recordings (rewrite Rust, perbaikan review)

`pipeline_attempts` dipakai worker Rust sebagai fencing token (setiap penulisan
percobaan difilter `pipeline_attempts = <percobaan ini>`), jadi nilainya tidak boleh
turun. Percobaan yang dikembalikan saat worker berhenti (SIGTERM) kini dicatat di
kolom terpisah ini; jatah retry = pipeline_attempts - pipeline_givebacks.

Revision ID: e7f8a9b0c1d2
Revises: d6e7f8a9b0c1
Create Date: 2026-12-03

"""
from typing import Sequence, Union
from alembic import op
import sqlalchemy as sa

revision: str = "e7f8a9b0c1d2"
down_revision: Union[str, None] = "d6e7f8a9b0c1"
branch_labels: Union[str, Sequence[str], None] = None
depends_on: Union[str, Sequence[str], None] = None


def upgrade() -> None:
    op.add_column(
        "recordings",
        sa.Column("pipeline_givebacks", sa.Integer(), nullable=False, server_default="0"),
    )


def downgrade() -> None:
    op.drop_column("recordings", "pipeline_givebacks")
