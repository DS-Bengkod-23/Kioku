import uuid
import enum
from datetime import datetime, timezone
from sqlalchemy import String, DateTime, Text, Enum as SAEnum
from sqlalchemy.orm import Mapped, mapped_column, relationship
from sqlalchemy.dialects.postgresql import UUID
from app.database import Base


class AuthProvider(str, enum.Enum):
    local = "local"
    google = "google"


class UserRole(str, enum.Enum):
    user = "user"
    admin = "admin"
    superadmin = "superadmin"


# Urutan hak akses — dipakai services/admin.py buat membedakan promote vs demote,
# dan services/seed.py buat memastikan seeder hanya menaikkan role.
ROLE_RANK = {UserRole.user: 0, UserRole.admin: 1, UserRole.superadmin: 2}


class User(Base):
    __tablename__ = "users"

    id: Mapped[uuid.UUID] = mapped_column(
        UUID(as_uuid=True), primary_key=True, default=uuid.uuid4
    )
    email: Mapped[str] = mapped_column(String(255), unique=True, nullable=False, index=True)
    name: Mapped[str] = mapped_column(String(255), nullable=False)
    password_hash: Mapped[str | None] = mapped_column(String(255), nullable=True)
    auth_provider: Mapped[AuthProvider] = mapped_column(
        SAEnum(AuthProvider, name="authprovider"),
        default=AuthProvider.local,
        nullable=False,
    )
    google_sub: Mapped[str | None] = mapped_column(String(255), unique=True, nullable=True)
    role: Mapped[UserRole] = mapped_column(
        SAEnum(UserRole, name="userrole"),
        default=UserRole.user,
        nullable=False,
    )
    # Presence means suspended; also records *when* for free, no separate
    # boolean needed. Checked on every request in _decode_user_token, not
    # just at login.
    suspended_at: Mapped[datetime | None] = mapped_column(DateTime(timezone=True), nullable=True)
    # NULL = email belum dibuktikan (klik tautan verifikasi). Akun seperti itu tidak bisa login dan
    # tidak pernah ditautkan ke undangan rapat atau login Google (lihat services/auth.py).
    email_verified_at: Mapped[datetime | None] = mapped_column(DateTime(timezone=True), nullable=True)
    # Email baru yang diminta lewat PATCH /auth/me; baru menggantikan `email` setelah tautan diklik.
    pending_email: Mapped[str | None] = mapped_column(String(255), nullable=True)
    job_title: Mapped[str | None] = mapped_column(String(255), nullable=True)
    department: Mapped[str | None] = mapped_column(String(255), nullable=True)
    bio: Mapped[str | None] = mapped_column(Text, nullable=True)
    # Object key di MinIO/R2 (mis. "avatars/<user_id>/<uuid>.png"), bukan URL --
    # avatar_url yang dibalikin ke FE dihitung dari ini (lihat services/auth.py
    # ::build_profile_response), bukan disimpan langsung sebagai URL.
    avatar_object_key: Mapped[str | None] = mapped_column(String(500), nullable=True)
    created_at: Mapped[datetime] = mapped_column(
        DateTime(timezone=True), default=lambda: datetime.now(timezone.utc)
    )

    meetings_organized: Mapped[list["Meeting"]] = relationship(
        "Meeting", back_populates="organizer", foreign_keys="Meeting.organizer_id"
    )
    participations: Mapped[list["MeetingParticipant"]] = relationship(
        "MeetingParticipant", back_populates="user"
    )
