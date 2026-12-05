import html
import smtplib
import uuid
import logging
from email.utils import make_msgid
from datetime import date, datetime
from email import encoders
from email.mime.base import MIMEBase
from email.mime.image import MIMEImage
from email.mime.multipart import MIMEMultipart
from email.mime.text import MIMEText
from sqlalchemy.orm import Session

from app.config import settings
from app.models.email_log import EmailLog, EmailType, EmailStatus
from app.services.datefmt import fmt_long_wib
from app.services.qr import generate_qr_bytes

logger = logging.getLogger(__name__)


def _smtp_connection():
    if settings.SMTP_USE_TLS:
        conn = smtplib.SMTP_SSL(settings.SMTP_HOST, settings.SMTP_PORT)
    else:
        conn = smtplib.SMTP(settings.SMTP_HOST, settings.SMTP_PORT)
    if settings.SMTP_USER and settings.SMTP_PASSWORD:
        conn.login(settings.SMTP_USER, settings.SMTP_PASSWORD)
    return conn


def _esc(value: str) -> str:
    """Teks dari pengguna (nama, judul, lokasi, tugas) di-escape sebelum masuk HTML email, supaya
    nama seperti `</p><a href=...>` tidak menjadi tautan sungguhan di email dari pengirim Kioku."""
    return html.escape(value)


def send_invitation_email(
    recipient_email: str,
    recipient_name: str,
    meeting_title: str,
    scheduled_at: datetime,
    location: str,
    checkin_token: str,
    meeting_id: uuid.UUID,
    db: Session,
) -> None:
    checkin_url = f"{settings.APP_BASE_URL}/check-in/{checkin_token}"
    scheduled_str = fmt_long_wib(scheduled_at)
    location_str = location or "-"
    qr_bytes = generate_qr_bytes(checkin_url)

    body_html = f"""<html><body>
<p>Yth. {_esc(recipient_name)},</p>
<p>Anda diundang untuk menghadiri rapat berikut:</p>
<ul>
  <li><b>Judul:</b> {_esc(meeting_title)}</li>
  <li><b>Waktu:</b> {scheduled_str}</li>
  <li><b>Lokasi:</b> {_esc(location_str)}</li>
</ul>
<p>Konfirmasi kehadiran Anda melalui tautan berikut:<br>
<a href="{checkin_url}">{checkin_url}</a></p>
<p>Atau scan QR code yang terlampir pada email ini.</p>
<p>Terima kasih.</p>
</body></html>"""

    status = EmailStatus.sent
    try:
        msg = MIMEMultipart("mixed")
        msg["Subject"] = f"Undangan Rapat: {meeting_title}"
        msg["From"] = settings.SMTP_USER or "noreply@kioku.local"
        msg["To"] = recipient_email

        msg.attach(MIMEText(body_html, "html"))

        qr_img = MIMEImage(qr_bytes, "png")
        qr_img.add_header("Content-Disposition", 'attachment; filename="qr-checkin.png"')
        msg.attach(qr_img)

        with _smtp_connection() as conn:
            conn.sendmail(msg["From"], [recipient_email], msg.as_string())
    except Exception:
        logger.exception("Failed to send invitation email to %s", recipient_email)
        status = EmailStatus.failed

    log = EmailLog(
        recipient=recipient_email,
        type=EmailType.invitation,
        meeting_id=meeting_id,
        status=status,
    )
    db.add(log)
    # Sengaja tidak commit di sini — lihat catatan di create_invitations().
    # Caller (create_meeting/update_meeting) yang commit di akhir transaksinya.


def _message_id_domain() -> str:
    return settings.SMTP_USER.partition("@")[2] or "kioku.local"


def notulen_root_message_id(meeting_id: uuid.UUID, participant_id: uuid.UUID) -> str:
    """Message-ID deterministik email notulen versi 1 per peserta.

    Versi >= 2 membalas ID ini (In-Reply-To/References) supaya klien email
    menumpuknya dalam satu thread, tanpa perlu menyimpan ID apa pun di DB.
    """
    return f"<notulen-{meeting_id}-{participant_id}@{_message_id_domain()}>"


def send_notulen_email(
    recipient_email: str,
    recipient_name: str,
    meeting_title: str,
    scheduled_at: datetime,
    checkin_url: str,
    pdf_bytes: bytes,
    meeting_id: uuid.UUID,
    db: Session,
    participant_id: uuid.UUID,
    version: int,
) -> None:
    scheduled_str = fmt_long_wib(scheduled_at)

    version_notice = (
        f"<p><b>Versi {version}</b> — versi ini menggantikan notulen sebelumnya.</p>\n"
        if version >= 2
        else ""
    )
    body_html = f"""<html><body>
{version_notice}<p>Yth. {_esc(recipient_name)},</p>
<p>Rapat <b>{_esc(meeting_title)}</b> pada {scheduled_str} telah selesai diproses.</p>
<p>Notulen lengkap (ringkasan, keputusan, dan action item Anda) tersedia di portal peserta:</p>
<p><a href="{checkin_url}" style="font-size:16px;font-weight:bold;">Buka Portal Saya &rarr;</a></p>
<p>Notulen PDF terlampir pada email ini.</p>
<p>Terima kasih.</p>
</body></html>"""

    safe_title = "".join(c if c.isalnum() or c in " _-" else "_" for c in meeting_title)

    status = EmailStatus.sent
    try:
        msg = MIMEMultipart("mixed")
        msg["Subject"] = f"Notulen Rapat: {meeting_title}"
        msg["From"] = settings.SMTP_USER or "noreply@kioku.local"
        msg["To"] = recipient_email
        root_id = notulen_root_message_id(meeting_id, participant_id)
        if version <= 1:
            msg["Message-ID"] = root_id
        else:
            msg["Message-ID"] = make_msgid(domain=_message_id_domain())
            msg["In-Reply-To"] = root_id
            msg["References"] = root_id

        msg.attach(MIMEText(body_html, "html"))

        att = MIMEBase("application", "octet-stream")
        att.set_payload(pdf_bytes)
        encoders.encode_base64(att)
        att.add_header("Content-Disposition", f'attachment; filename="notulen-{safe_title}.pdf"')
        msg.attach(att)

        with _smtp_connection() as conn:
            conn.sendmail(msg["From"], [recipient_email], msg.as_string())
    except Exception:
        logger.exception("Failed to send notulen email to %s", recipient_email)
        status = EmailStatus.failed

    log = EmailLog(
        recipient=recipient_email,
        type=EmailType.distribution,
        meeting_id=meeting_id,
        status=status,
    )
    db.add(log)
    # Sengaja tidak commit di sini — caller (send_notulen_task) commit setelah
    # semua peserta selesai dikirimi.


def send_password_reset_email(recipient_email: str, recipient_name: str, reset_token: str) -> None:
    # Sengaja tidak menelan exception, sama seperti send_action_item_reminder_email:
    # caller (trigger_password_reset) harus tahu kalau pengiriman gagal, bukan diam-diam
    # melaporkan sukses padahal user gak pernah dapat link reset-nya.
    reset_url = f"{settings.APP_BASE_URL}/reset-password/{reset_token}"

    body_html = f"""<html><body>
<p>Yth. {_esc(recipient_name)},</p>
<p>Admin telah memicu reset password untuk akun Anda. Klik tautan berikut untuk membuat password baru sendiri
— tautan ini cuma berlaku {settings.PASSWORD_RESET_TOKEN_EXPIRE_MINUTES} menit dan cuma bisa dipakai sekali:</p>
<p><a href="{reset_url}" style="font-size:16px;font-weight:bold;">Reset Password Saya &rarr;</a></p>
<p>Kalau Anda tidak meminta ini, abaikan email ini — password Anda tidak akan berubah kecuali Anda membuka
tautan di atas.</p>
<p>Terima kasih.</p>
</body></html>"""

    msg = MIMEMultipart("mixed")
    msg["Subject"] = "Reset Password Akun Kioku Anda"
    msg["From"] = settings.SMTP_USER or "noreply@kioku.local"
    msg["To"] = recipient_email
    msg.attach(MIMEText(body_html, "html"))

    with _smtp_connection() as conn:
        conn.sendmail(msg["From"], [recipient_email], msg.as_string())


_VERIFICATION_INTRO = {
    "register": "Terima kasih telah mendaftar di Kioku.",
    "change": "Ada permintaan mengganti email akun Kioku Anda ke alamat ini.",
}


def verification_validity_text(minutes: int) -> str:
    return f"{minutes // 60} jam" if minutes % 60 == 0 else f"{minutes} menit"


def send_email_verification_email(recipient_email: str, recipient_name: str, token: str, kind: str) -> None:
    # Tidak menelan exception (pola send_password_reset_email); yang memutuskan gagal kirim
    # boleh diabaikan adalah pemanggilnya (services/auth.py::send_verification).
    verify_url = f"{settings.APP_BASE_URL}/verify-email/{token}"
    validity = verification_validity_text(settings.EMAIL_VERIFICATION_TOKEN_EXPIRE_MINUTES)

    body_html = f"""<html><body>
<p>Yth. {_esc(recipient_name)},</p>
<p>{_VERIFICATION_INTRO[kind]} Klik tautan berikut untuk memverifikasi alamat email ini — tautan berlaku {validity}:</p>
<p><a href="{verify_url}" style="font-size:16px;font-weight:bold;">Verifikasi Email Saya &rarr;</a></p>
<p>Kalau Anda tidak merasa melakukan ini, abaikan email ini.</p>
<p>Terima kasih.</p>
</body></html>"""

    msg = MIMEMultipart("mixed")
    msg["Subject"] = "Verifikasi Email Akun Kioku Anda"
    msg["From"] = settings.SMTP_USER or "noreply@kioku.local"
    msg["To"] = recipient_email
    msg.attach(MIMEText(body_html, "html"))

    with _smtp_connection() as conn:
        conn.sendmail(msg["From"], [recipient_email], msg.as_string())


def send_action_item_reminder_email(
    recipient_email: str,
    recipient_name: str,
    task: str,
    due_date: date,
    meeting_title: str,
    action_url: str,
) -> None:
    # Sengaja tidak menelan exception (beda dari send_invitation_email/send_notulen_email
    # di atas) -- caller (tasks/action_item_reminders.py) memakai kegagalan ini untuk
    # memutuskan TIDAK mengisi reminder_sent_at, supaya item tetap dicoba lagi di run
    # harian berikutnya alih-alih diam-diam ditandai terkirim padahal gagal.
    due_str = due_date.strftime("%d %B %Y")

    body_html = f"""<html><body>
<p>Yth. {_esc(recipient_name)},</p>
<p>Ini pengingat bahwa tugas berikut jatuh tempo <b>besok, {due_str}</b>:</p>
<ul>
  <li><b>Tugas:</b> {_esc(task)}</li>
  <li><b>Rapat:</b> {_esc(meeting_title)}</li>
</ul>
<p><a href="{action_url}" style="font-size:16px;font-weight:bold;">Buka &rarr;</a></p>
<p>Terima kasih.</p>
</body></html>"""

    msg = MIMEMultipart("mixed")
    msg["Subject"] = f"Pengingat: Tugas Anda jatuh tempo besok - {task}"
    msg["From"] = settings.SMTP_USER or "noreply@kioku.local"
    msg["To"] = recipient_email
    msg.attach(MIMEText(body_html, "html"))

    with _smtp_connection() as conn:
        conn.sendmail(msg["From"], [recipient_email], msg.as_string())
