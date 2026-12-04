"""add email verification to users

`email_verified_at` NULL = email belum dibuktikan milik pemilik akun (akun tidak bisa login dan tidak
ditautkan ke undangan/Google). `pending_email` = email baru yang menunggu klik tautan konfirmasi.
Akun lama dianggap terverifikasi, lalu peserta rapat tanpa pemilik ditautkan ke akun dengan email
yang sama (sebelumnya peserta hanya ditautkan saat undangan dibuat, jadi orang yang register
setelah diundang tidak pernah melihat rapatnya di dashboard).

Revision ID: f8a9b0c1d2e3
Revises: e7f8a9b0c1d2
Create Date: 2026-12-04

"""
from typing import Sequence, Union
from alembic import op
import sqlalchemy as sa

revision: str = "f8a9b0c1d2e3"
down_revision: Union[str, None] = "e7f8a9b0c1d2"
branch_labels: Union[str, Sequence[str], None] = None
depends_on: Union[str, Sequence[str], None] = None


def upgrade() -> None:
    op.add_column("users", sa.Column("email_verified_at", sa.DateTime(timezone=True), nullable=True))
    op.add_column("users", sa.Column("pending_email", sa.String(255), nullable=True))
    op.execute("UPDATE users SET email_verified_at = COALESCE(created_at, now())")
    # Aturan penautan sama dengan services/auth.py::link_participants_by_email (dan Rust
    # handlers/verify.rs): NOT EXISTS mencegah satu user punya dua baris di rapat yang sama.
    op.execute(
        """
        UPDATE meeting_participants mp SET user_id = u.id FROM users u
        WHERE mp.user_id IS NULL AND mp.email = u.email
          AND NOT EXISTS (SELECT 1 FROM meeting_participants x
                          WHERE x.meeting_id = mp.meeting_id AND x.user_id = u.id)
        """
    )


def downgrade() -> None:
    op.drop_column("users", "pending_email")
    op.drop_column("users", "email_verified_at")
