import functools
import hashlib
import io
import logging
import uuid
from datetime import datetime, timedelta, timezone
from jose import JWTError, jwt
from passlib.context import CryptContext
from PIL import Image
from fastapi import Depends, HTTPException, Request, UploadFile, status
from fastapi.security import HTTPBearer, HTTPAuthorizationCredentials
from sqlalchemy import text
from sqlalchemy.orm import Session
from google.oauth2 import id_token as google_id_token
from google.auth.transport import requests as google_requests
from google.auth import exceptions as google_exceptions
from app.config import settings
from app.database import get_db
from app.models.user import User, AuthProvider, UserRole
from app.schemas.auth import UserProfileResponse, UserProfileUpdateRequest
from app.services import email as email_service
from app.services import storage

logger = logging.getLogger(__name__)

VERIFY_INVALID = "Tautan verifikasi tidak valid atau sudah kedaluwarsa"
VERIFY_WRONG_PASSWORD = "Password salah"
CHANGE_EMAIL_NEEDS_PASSWORD = (
    "Akun ini belum punya password, padahal ganti email harus dikonfirmasi dengan password. "
    "Buat password dulu lewat Lupa password, lalu ganti email lagi."
)

# Ekstensi yang diterima buat avatar, dan format Pillow yang harus terdeteksi
# untuk masing-masing -- sama seperti mutagen di services/recording.py, ini
# memastikan isi file benar-benar gambar sesuai klaim ekstensinya, bukan cuma
# percaya nama file dari client.
_AVATAR_FORMAT_BY_EXT = {"jpg": "JPEG", "jpeg": "JPEG", "png": "PNG", "webp": "WEBP"}

_pwd_context = CryptContext(schemes=["bcrypt"], deprecated="auto")
_bearer = HTTPBearer()


def hash_password(password: str) -> str:
    return _pwd_context.hash(password)


def verify_password(plain: str, hashed: str) -> bool:
    return _pwd_context.verify(plain, hashed)


def create_access_token(data: dict) -> str:
    payload = data.copy()
    payload["exp"] = datetime.now(timezone.utc) + timedelta(minutes=settings.JWT_EXPIRE_MINUTES)
    return jwt.encode(payload, settings.JWT_SECRET_KEY, algorithm="HS256")


def _decode_user_token(token: str, db: Session) -> User:
    credentials_exc = HTTPException(
        status_code=status.HTTP_401_UNAUTHORIZED,
        detail="Token tidak valid atau sudah expired",
        headers={"WWW-Authenticate": "Bearer"},
    )
    try:
        payload = jwt.decode(token, settings.JWT_SECRET_KEY, algorithms=["HS256"])
        user_id: str | None = payload.get("sub")
        if user_id is None:
            raise credentials_exc
        # Token reset password / state OAuth Calendar membawa klaim `purpose` dan
        # hanya sah untuk keperluannya sendiri; access token tidak punya `purpose`.
        if "purpose" in payload:
            raise credentials_exc
        # sub yang bukan UUID valid akan bikin query di bawah lempar DataError
        # Postgres (500), bukan 401 — validasi dulu di sini.
        uuid.UUID(user_id)
    except (JWTError, ValueError):
        raise credentials_exc

    user = db.query(User).filter(User.id == user_id).first()
    if user is None:
        raise credentials_exc
    if user.suspended_at is not None:
        # Checked on every request (not just at login) so suspension takes
        # effect on the suspended user's very next call, regardless of how
        # long their existing JWT still has left.
        raise HTTPException(
            status_code=status.HTTP_401_UNAUTHORIZED,
            detail="Akun ini disuspend",
            headers={"WWW-Authenticate": "Bearer"},
        )
    return user


def get_current_user(
    credentials: HTTPAuthorizationCredentials = Depends(_bearer),
    db: Session = Depends(get_db),
) -> User:
    return _decode_user_token(credentials.credentials, db)


def get_current_admin_user(current_user: User = Depends(get_current_user)) -> User:
    if current_user.role not in (UserRole.admin, UserRole.superadmin):
        raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail="Akses admin diperlukan")
    return current_user


def get_current_superadmin_user(current_user: User = Depends(get_current_user)) -> User:
    if current_user.role != UserRole.superadmin:
        raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail="Akses superadmin diperlukan")
    return current_user


def get_current_user_from_cookie(request: Request, db: Session) -> User:
    # Dipakai khusus untuk endpoint yang diakses lewat full-page browser
    # navigation (mis. GET /auth/google/calendar/connect via window.location.href),
    # bukan axios/fetch — browser tidak mengirim header Authorization pada
    # navigasi biasa, cuma cookie. lib/api.ts sudah mirror JWT ke cookie
    # `access_token` (awalnya buat middleware Next.js), jadi dipakai ulang di sini.
    token = request.cookies.get("access_token")
    if not token:
        raise HTTPException(status_code=status.HTTP_401_UNAUTHORIZED, detail="Belum login")
    return _decode_user_token(token, db)


def create_calendar_state_token(user_id: uuid.UUID) -> str:
    payload = {
        "sub": str(user_id),
        "purpose": "calendar_connect",
        "exp": datetime.now(timezone.utc) + timedelta(minutes=10),
    }
    return jwt.encode(payload, settings.JWT_SECRET_KEY, algorithm="HS256")


def decode_calendar_state_token(token: str) -> uuid.UUID:
    try:
        payload = jwt.decode(token, settings.JWT_SECRET_KEY, algorithms=["HS256"])
        if payload.get("purpose") != "calendar_connect":
            raise ValueError("wrong token purpose")
        return uuid.UUID(payload["sub"])
    except (JWTError, ValueError, KeyError) as e:
        raise HTTPException(status_code=status.HTTP_400_BAD_REQUEST, detail="State tidak valid atau sudah expired") from e


def password_fingerprint(password_hash: str) -> str:
    """Sidik jari hash password saat ini, dibawa token reset (klaim `pwd`). Begitu password
    berganti, sidik jarinya berubah dan semua token reset lama otomatis tidak berlaku —
    jadi link reset benar-benar sekali pakai tanpa tabel token."""
    return hashlib.sha256(password_hash.encode("utf-8")).hexdigest()[:16]


def create_password_reset_token(user_id: uuid.UUID, password_hash: str) -> str:
    payload = {
        "sub": str(user_id),
        "purpose": "password_reset",
        "pwd": password_fingerprint(password_hash),
        "exp": datetime.now(timezone.utc) + timedelta(minutes=settings.PASSWORD_RESET_TOKEN_EXPIRE_MINUTES),
    }
    return jwt.encode(payload, settings.JWT_SECRET_KEY, algorithm="HS256")


def decode_password_reset_token(token: str) -> tuple[uuid.UUID, str]:
    """(user_id, sidik jari hash password saat token dibuat)."""
    try:
        payload = jwt.decode(token, settings.JWT_SECRET_KEY, algorithms=["HS256"])
        if payload.get("purpose") != "password_reset":
            raise ValueError("wrong token purpose")
        fingerprint = payload["pwd"]
        if not isinstance(fingerprint, str):
            raise ValueError("bad fingerprint")
        return uuid.UUID(payload["sub"]), fingerprint
    except (JWTError, ValueError, KeyError) as e:
        raise HTTPException(
            status_code=status.HTTP_400_BAD_REQUEST,
            detail="Token reset tidak valid atau sudah expired",
        ) from e


def create_email_verification_token(user_id: uuid.UUID, email: str, password_hash: str | None) -> str:
    """Tautan verifikasi email (register & ganti email). `email` = alamat yang dibuktikan; `pwd` =
    sidik jari hash password saat dibuat, jadi tautan register gugur begitu akun belum-terverifikasi
    ditimpa register ulang. Klaim `purpose` membuatnya tidak pernah sah sebagai access token."""
    payload = {
        "sub": str(user_id),
        "purpose": "email_verify",
        "email": email,
        "pwd": password_fingerprint(password_hash) if password_hash else "",
        "exp": datetime.now(timezone.utc) + timedelta(minutes=settings.EMAIL_VERIFICATION_TOKEN_EXPIRE_MINUTES),
    }
    return jwt.encode(payload, settings.JWT_SECRET_KEY, algorithm="HS256")


def decode_email_verification_token(token: str) -> tuple[uuid.UUID, str, str]:
    """(user_id, email yang dibuktikan, sidik jari password)."""
    try:
        payload = jwt.decode(token, settings.JWT_SECRET_KEY, algorithms=["HS256"])
        if payload.get("purpose") != "email_verify":
            raise ValueError("wrong token purpose")
        email, fingerprint = payload["email"], payload["pwd"]
        if not isinstance(email, str) or not isinstance(fingerprint, str):
            raise ValueError("bad claims")
        return uuid.UUID(payload["sub"]), email, fingerprint
    except (JWTError, ValueError, KeyError, TypeError) as e:
        raise HTTPException(status_code=status.HTTP_400_BAD_REQUEST, detail=VERIFY_INVALID) from e


def link_participants_by_email(db: Session, user_id: uuid.UUID, email: str) -> None:
    """Tautkan baris peserta tanpa pemilik dengan email ini ke user yang baru membuktikan email itu.
    Dipanggil di setiap titik verifikasi (konfirmasi tautan, login Google, reset password). NOT EXISTS:
    user yang sudah punya baris di rapat itu tidak mendapat baris kedua. Tidak commit."""
    db.flush()
    db.execute(
        text(
            "UPDATE meeting_participants mp SET user_id = :uid"
            " WHERE mp.user_id IS NULL AND mp.email = :email"
            " AND NOT EXISTS (SELECT 1 FROM meeting_participants x"
            " WHERE x.meeting_id = mp.meeting_id AND x.user_id = :uid)"
        ),
        {"uid": user_id, "email": email},
    )


def find_verified_user_by_email(db: Session, email: str) -> User | None:
    """Akun pemilik email untuk undangan rapat: hanya akun yang emailnya sudah terbukti."""
    return db.query(User).filter(User.email == email, User.email_verified_at.isnot(None)).first()


def send_verification(user: User, email: str, kind: str) -> None:
    """Kirim tautan verifikasi ke `email` (kind "register" / "change"). Dipanggil setelah commit;
    gagal kirim hanya dicatat — user bisa meminta kirim ulang."""
    token = create_email_verification_token(user.id, email, user.password_hash)
    try:
        email_service.send_email_verification_email(email, user.name, token, kind)
    except Exception:
        logger.exception("Gagal mengirim email verifikasi ke %s", email)


def register_user(db: Session, name: str, email: str, password: str) -> User:
    # Akun belum-terverifikasi dengan email yang sama ditimpa: siapa pun yang memegang inbox-nya yang
    # akhirnya mengaktifkan akun, jadi penyerobot tidak bisa mengunci email orang lain.
    user = db.query(User).filter(User.email == email).with_for_update().first()
    if user is not None and user.email_verified_at is not None:
        raise HTTPException(status_code=status.HTTP_400_BAD_REQUEST, detail="Email sudah terdaftar")
    if user is None:
        user = User(id=uuid.uuid4(), email=email, name=name, password_hash=hash_password(password))
        db.add(user)
    else:
        user.name = name
        user.password_hash = hash_password(password)
    db.commit()
    db.refresh(user)
    send_verification(user, user.email, "register")
    return user


def _require_password(user: User, password: str) -> None:
    # Mengklik tautan hanya membuktikan inbox; password membuktikan bahwa yang mengklik juga yang
    # membuat akun/permintaan ini. Tanpa ini, penyerang bisa mendaftar dengan email korban lalu
    # menunggu korban mengklik tautannya (akun aktif dengan password penyerang).
    if not user.password_hash or not verify_password(password, user.password_hash):
        raise HTTPException(status_code=status.HTTP_400_BAD_REQUEST, detail=VERIFY_WRONG_PASSWORD)


def confirm_email_verification(db: Session, token: str, password: str) -> None:
    user_id, email, fingerprint = decode_email_verification_token(token)
    invalid = HTTPException(status_code=status.HTTP_400_BAD_REQUEST, detail=VERIFY_INVALID)
    # FOR UPDATE: konfirmasi bersamaan untuk akun yang sama dijalankan satu per satu.
    user = db.query(User).filter(User.id == user_id).with_for_update().first()
    if user is None:
        raise invalid
    now = datetime.now(timezone.utc)
    current = password_fingerprint(user.password_hash) if user.password_hash else ""
    if user.pending_email is not None and user.pending_email == email:
        if current != fingerprint:
            raise invalid  # password diganti sejak tautan dibuat (mis. setelah sesi dicuri lalu direset)
        _require_password(user, password)
        # Ganti email: alamat tujuan bisa sudah diambil akun lain sejak tautan dikirim. Akun yang belum
        # terverifikasi tidak dihitung: yang mengklik tautan ini terbukti pemilik inbox-nya, jadi baris
        # itu (penyerobot, atau pendaftaran lama yang tak pernah selesai) dihapus.
        other = db.query(User).filter(User.email == email, User.id != user.id).with_for_update().first()
        if other is not None:
            if other.email_verified_at is not None:
                raise HTTPException(status_code=status.HTTP_400_BAD_REQUEST, detail="Email sudah terdaftar")
            db.delete(other)
            db.flush()
        user.email = email
        user.pending_email = None
        if user.email_verified_at is None:
            user.email_verified_at = now
    elif user.email == email:
        if user.email_verified_at is not None:
            db.rollback()
            return  # klik kedua / pemindai tautan: tetap sukses, tanpa perubahan
        if current != fingerprint:
            raise invalid  # tautan dari sebelum register ulang
        _require_password(user, password)
        user.email_verified_at = now
    else:
        raise invalid
    link_participants_by_email(db, user.id, email)
    db.commit()


def resend_verification(db: Session, email: str) -> None:
    user = db.query(User).filter(User.email == email).first()
    if user is not None and user.email_verified_at is None and user.password_hash:
        send_verification(user, user.email, "register")


def authenticate_google(db: Session, id_token_str: str) -> User:
    try:
        # Sama dengan google_id_token.verify_oauth2_token, tapi alamat sertifikatnya
        # dari setting supaya test paritas bisa memakai kunci tiruan.
        payload = google_id_token.verify_token(
            id_token_str,
            functools.partial(google_requests.Request(), timeout=settings.GOOGLE_CERTS_TIMEOUT_SECONDS),
            audience=settings.GOOGLE_CLIENT_ID,
            certs_url=settings.GOOGLE_ID_TOKEN_CERTS_URL,
        )
        if payload["iss"] not in google_id_token._GOOGLE_ISSUERS:
            raise google_exceptions.GoogleAuthError(
                "Wrong issuer. 'iss' should be one of the following: {}".format(google_id_token._GOOGLE_ISSUERS)
            )
    except (ValueError, google_exceptions.GoogleAuthError):
        raise HTTPException(
            status_code=status.HTTP_400_BAD_REQUEST,
            detail="ID token Google tidak valid atau sudah expired",
        )

    if not payload.get("email_verified"):
        raise HTTPException(
            status_code=status.HTTP_400_BAD_REQUEST,
            detail="Email akun Google belum diverifikasi",
        )

    google_sub = payload["sub"]
    email = payload["email"]
    name = payload.get("name", email)

    user = db.query(User).filter(User.google_sub == google_sub).first()
    if user is None:
        # Auto-link ke akun password yang sudah ada dengan email sama —
        # email Google selalu terverifikasi, jadi email sama = orang sama.
        user = db.query(User).filter(User.email == email).first()
        if user is not None:
            user.google_sub = google_sub
            if user.email_verified_at is None:
                # Google sudah membuktikan email ini milik si pemegang token. Akun belum-terverifikasi
                # dengan email yang sama dibuat orang lain (atau pemiliknya sendiri yang belum klik
                # tautan): password-nya dibuang supaya pembuatnya tidak bisa masuk lagi.
                user.email_verified_at = datetime.now(timezone.utc)
                user.password_hash = None
                link_participants_by_email(db, user.id, email)
        else:
            user = User(
                id=uuid.uuid4(),
                email=email,
                name=name,
                password_hash=None,
                auth_provider=AuthProvider.google,
                google_sub=google_sub,
                email_verified_at=datetime.now(timezone.utc),
            )
            db.add(user)
            link_participants_by_email(db, user.id, email)
    db.commit()
    db.refresh(user)
    return user


def update_profile(db: Session, user: User, data: UserProfileUpdateRequest) -> User:
    update_data = data.model_dump(exclude_unset=True)
    verify_target = None
    # Email baru tidak langsung berlaku: disimpan di pending_email sampai tautan di email itu diklik.
    # `email: null` tetap diteruskan apa adanya seperti sebelumnya.
    if update_data.get("email") is not None:
        new_email = update_data.pop("email")
        if new_email == user.email:
            user.pending_email = None  # kembali ke email sekarang = batalkan permintaan
        else:
            # Tautannya dikonfirmasi dengan password (lihat _require_password); akun Google tanpa
            # password tidak akan pernah bisa mengonfirmasinya.
            if not user.password_hash:
                raise HTTPException(status_code=400, detail=CHANGE_EMAIL_NEEDS_PASSWORD)
            # Akun belum terverifikasi tidak memblokir: ia dihapus saat tautan konfirmasi diklik.
            if find_verified_user_by_email(db, new_email):
                raise HTTPException(status_code=400, detail="Email sudah terdaftar")
            user.pending_email = verify_target = new_email
    for field, value in update_data.items():
        setattr(user, field, value)
    db.commit()
    db.refresh(user)
    if verify_target is not None:
        send_verification(user, verify_target, "change")
    return user


def build_profile_response(user: User) -> UserProfileResponse:
    avatar_url = storage.get_avatar_url(user.avatar_object_key) if user.avatar_object_key else None
    return UserProfileResponse(
        id=user.id,
        name=user.name,
        email=user.email,
        pending_email=user.pending_email,
        role=user.role,
        job_title=user.job_title,
        department=user.department,
        bio=user.bio,
        avatar_url=avatar_url,
        created_at=user.created_at,
    )


async def upload_avatar(db: Session, user: User, file: UploadFile) -> User:
    ext = (file.filename or "").rsplit(".", 1)[-1].lower() if file.filename and "." in file.filename else ""
    if ext not in _AVATAR_FORMAT_BY_EXT:
        raise HTTPException(
            status_code=400,
            detail=f"Format file tidak didukung. Gunakan: {', '.join(_AVATAR_FORMAT_BY_EXT)}",
        )

    file_bytes = await file.read()
    if len(file_bytes) > settings.AVATAR_MAX_SIZE_MB * 1024 * 1024:
        raise HTTPException(status_code=400, detail=f"Ukuran file melebihi {settings.AVATAR_MAX_SIZE_MB}MB")

    try:
        image = Image.open(io.BytesIO(file_bytes))
        detected_format = image.format
        image.verify()
    except Exception:
        raise HTTPException(status_code=400, detail="File tidak dapat dibaca sebagai gambar yang valid")

    if detected_format != _AVATAR_FORMAT_BY_EXT[ext]:
        raise HTTPException(status_code=400, detail="Isi file tidak sesuai dengan ekstensi yang diklaim")

    old_object_key = user.avatar_object_key
    user.avatar_object_key = storage.upload_avatar_file(file_bytes, file.filename or f"avatar.{ext}", str(user.id))
    db.commit()
    db.refresh(user)

    if old_object_key:
        storage.delete_file(old_object_key)  # best-effort, sudah menelan ClientError di dalamnya

    return user


def delete_avatar(db: Session, user: User) -> User:
    if user.avatar_object_key:
        storage.delete_file(user.avatar_object_key)
        user.avatar_object_key = None
        db.commit()
        db.refresh(user)
    return user
