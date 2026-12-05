from datetime import datetime, timezone
from fastapi import APIRouter, Depends, File, HTTPException, Request, UploadFile, status
from sqlalchemy.orm import Session
from app.config import settings
from app.database import get_db
from app.models.user import User
from app.rate_limit import limiter
from app.schemas.auth import (
    UserRegister,
    UserLogin,
    UserResponse,
    TokenResponse,
    UserProfileResponse,
    UserProfileUpdateRequest,
    GoogleAuthRequest,
    PasswordResetConfirmRequest,
    VerifyEmailConfirmRequest,
    VerifyEmailResendRequest,
)
from app.services.auth import (
    hash_password,
    verify_password,
    create_access_token,
    get_current_user,
    update_profile,
    authenticate_google,
    decode_password_reset_token,
    password_fingerprint,
    build_profile_response,
    upload_avatar,
    delete_avatar,
    register_user,
    confirm_email_verification,
    resend_verification,
    link_participants_by_email,
)

router = APIRouter(prefix="/auth", tags=["auth"])


@router.post("/register", response_model=UserResponse, status_code=status.HTTP_201_CREATED)
@limiter.limit(f"{settings.AUTH_RATE_LIMIT_PER_MINUTE}/minute")
def register(request: Request, body: UserRegister, db: Session = Depends(get_db)):
    # Akun baru belum bisa login sampai tautan verifikasi di emailnya diklik.
    return register_user(db, body.name, body.email, body.password)


@router.post("/login", response_model=TokenResponse)
@limiter.limit(f"{settings.AUTH_RATE_LIMIT_PER_MINUTE}/minute")
def login(request: Request, body: UserLogin, db: Session = Depends(get_db)):
    user = db.query(User).filter(User.email == body.email).first()
    if not user or not user.password_hash or not verify_password(body.password, user.password_hash):
        raise HTTPException(
            status_code=status.HTTP_401_UNAUTHORIZED,
            detail="Email atau password salah",
        )
    # Dicek setelah password benar, jadi tidak membocorkan apa pun ke yang salah menebak password.
    if user.email_verified_at is None:
        raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail="Email belum diverifikasi")
    return TokenResponse(
        access_token=create_access_token({"sub": str(user.id)}),
        id=user.id,
        name=user.name,
        email=user.email,
    )


@router.post("/google", response_model=TokenResponse)
@limiter.limit(f"{settings.AUTH_RATE_LIMIT_PER_MINUTE}/minute")
def google_login(request: Request, body: GoogleAuthRequest, db: Session = Depends(get_db)):
    if not settings.GOOGLE_SSO_ENABLED:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not Found")
    user = authenticate_google(db, body.id_token)
    return TokenResponse(
        access_token=create_access_token({"sub": str(user.id)}),
        id=user.id,
        name=user.name,
        email=user.email,
    )


@router.post("/reset-password/confirm")
def confirm_password_reset(body: PasswordResetConfirmRequest, db: Session = Depends(get_db)):
    user_id, fingerprint = decode_password_reset_token(body.token)
    # FOR UPDATE: dua konfirmasi bersamaan dengan token yang sama tidak bisa sama-sama lolos
    # (yang kedua menunggu, lalu melihat hash yang sudah berganti).
    user = db.query(User).filter(User.id == user_id).with_for_update().first()
    if user is None or user.password_hash is None or password_fingerprint(user.password_hash) != fingerprint:
        raise HTTPException(
            status_code=status.HTTP_400_BAD_REQUEST,
            detail="Token reset tidak valid atau sudah expired",
        )
    user.password_hash = hash_password(body.new_password)
    if user.email_verified_at is None:
        # Tautan reset dikirim ke users.email, jadi membukanya juga membuktikan email itu.
        user.email_verified_at = datetime.now(timezone.utc)
        link_participants_by_email(db, user.id, user.email)
    db.commit()
    return {"detail": "Password berhasil direset"}


@router.post("/verify-email/confirm")
@limiter.limit(f"{settings.AUTH_RATE_LIMIT_PER_MINUTE}/minute")
def confirm_verify_email(request: Request, body: VerifyEmailConfirmRequest, db: Session = Depends(get_db)):
    # Password wajib (lihat _require_password di services/auth.py), jadi dibatasi seperti login.
    confirm_email_verification(db, body.token, body.password)
    return {"detail": "Email berhasil diverifikasi"}


@router.post("/verify-email/resend", status_code=status.HTTP_202_ACCEPTED)
@limiter.limit(f"{settings.AUTH_RATE_LIMIT_PER_MINUTE}/minute")
def resend_verify_email(request: Request, body: VerifyEmailResendRequest, db: Session = Depends(get_db)):
    # Jawaban sama apa pun hasilnya: endpoint tanpa login ini tidak memberi tahu email mana yang terdaftar.
    resend_verification(db, body.email)
    return {"detail": "Kalau email terdaftar dan belum diverifikasi, tautan verifikasi baru sudah dikirim"}


@router.get("/me", response_model=UserProfileResponse)
def get_me(current_user: User = Depends(get_current_user)):
    return build_profile_response(current_user)


@router.patch("/me", response_model=UserProfileResponse)
def update_me(
    body: UserProfileUpdateRequest,
    db: Session = Depends(get_db),
    current_user: User = Depends(get_current_user),
):
    return build_profile_response(update_profile(db, current_user, body))


@router.post("/me/avatar", response_model=UserProfileResponse)
async def upload_my_avatar(
    file: UploadFile = File(...),
    db: Session = Depends(get_db),
    current_user: User = Depends(get_current_user),
):
    user = await upload_avatar(db, current_user, file)
    return build_profile_response(user)


@router.delete("/me/avatar", response_model=UserProfileResponse)
def delete_my_avatar(
    db: Session = Depends(get_db),
    current_user: User = Depends(get_current_user),
):
    user = delete_avatar(db, current_user)
    return build_profile_response(user)
