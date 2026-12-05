import io
import uuid
from sqlalchemy.exc import IntegrityError
from sqlalchemy.orm import Session
from fastapi import HTTPException, UploadFile
from mutagen import File as MutagenFile
from mutagen.mp3 import MP3
from mutagen.mp4 import MP4
from mutagen.wave import WAVE

from app.config import settings
from app.models.meeting import Meeting
from app.models.participant import MeetingParticipant, ParticipantRole
from app.models.recording import Recording, ProcessingStatus
from app.models.transcript import Transcript
from app.models.summary import Summary
from app.models.action_item import ActionItem, ActionItemSource
from app.services import storage

_AUDIO_CONTENT_TYPE_BY_EXT = {
    "mp3": "audio/mpeg",
    "mp4": "audio/mp4",
    "wav": "audio/wav",
    "m4a": "audio/x-m4a",
}

_MUTAGEN_TYPE_BY_EXT = {"mp3": MP3, "mp4": MP4, "m4a": MP4, "wav": WAVE}

# Status di mana Celery task masih aktif memproses recording ini. Upload ulang
# atau hapus saat status di sini akan membuat task lama menulis ke row yang
# sudah diganti/dihapus (race condition), jadi keduanya diblokir di endpoint.
_PIPELINE_ACTIVE_STATUSES = {
    ProcessingStatus.queued,
    ProcessingStatus.transcribing,
    ProcessingStatus.diarizing,
    ProcessingStatus.extracting,
    ProcessingStatus.sending_email,
}


def _reject_if_pipeline_active(recording: Recording | None) -> None:
    if recording is not None and recording.processing_status in _PIPELINE_ACTIVE_STATUSES:
        raise HTTPException(
            status_code=409,
            detail="Rekaman sebelumnya masih diproses AI (status: "
                   f"{recording.processing_status.value}). Tunggu sampai selesai atau "
                   "gagal sebelum mengganti/menghapus rekaman ini.",
        )


def _get_meeting_or_404(db: Session, meeting_id: uuid.UUID) -> Meeting:
    meeting = db.query(Meeting).filter(Meeting.id == meeting_id).first()
    if not meeting:
        raise HTTPException(status_code=404, detail="Meeting not found")
    return meeting


def _require_organizer(db: Session, meeting_id: uuid.UUID, user_id: uuid.UUID):
    participant = (
        db.query(MeetingParticipant)
        .filter(
            MeetingParticipant.meeting_id == meeting_id,
            MeetingParticipant.user_id == user_id,
            MeetingParticipant.role == ParticipantRole.organizer,
        )
        .first()
    )
    if not participant:
        raise HTTPException(status_code=403, detail="Only organizer can perform this action")


def _require_participant(meeting: Meeting, user_id: uuid.UUID):
    if not any(p.user_id == user_id for p in meeting.participants):
        raise HTTPException(status_code=403, detail="Not authorized to access this meeting")


def _clear_previous_processing(db: Session, recording: Recording, meeting: Meeting) -> None:
    """Dipakai HANYA saat rekaman diganti (upload pengganti): buang hasil proses lama.

    Hapus audio saja (delete_recording) sengaja tidak lewat sini, supaya notulen
    resmi tidak hilang karena alasan privasi. Riwayat `notulen_versions` dipertahankan
    agar versi yang sudah terkirim tetap tercatat dan penomoran berlanjut (n+1).
    """
    # Hanya action item ber-source AI yang dihapus di sini — action item yang
    # ditambahkan manual oleh organizer harus tetap ada walau rekamannya diganti
    # (konsisten dengan reprocessing di tasks/process_recording.py).
    db.query(ActionItem).filter(
        ActionItem.meeting_id == meeting.id,
        ActionItem.source == ActionItemSource.ai,
    ).delete()
    db.query(Summary).filter(Summary.meeting_id == meeting.id).delete()
    db.query(Transcript).filter(Transcript.meeting_id == meeting.id).delete()
    db.delete(recording)
    # Flush DELETE sekarang: unit-of-work SQLAlchemy menjalankan INSERT sebelum DELETE
    # dalam satu flush, jadi Recording baru (unique meeting_id) akan bentrok dengan
    # baris lama dan penggantian selalu berakhir 409 palsu.
    db.flush()
    meeting.notulen_status = None
    meeting.notulen_edited_at = None


async def upload_recording(
    db: Session, meeting_id: uuid.UUID, user_id: uuid.UUID, file: UploadFile
) -> Recording:
    meeting = _get_meeting_or_404(db, meeting_id)
    _require_organizer(db, meeting_id, user_id)

    existing = db.query(Recording).filter(Recording.meeting_id == meeting_id).first()
    _reject_if_pipeline_active(existing)

    allowed = settings.allowed_audio_formats_list
    ext = (file.filename or "").rsplit(".", 1)[-1].lower() if file.filename and "." in file.filename else ""
    if ext not in allowed:
        raise HTTPException(
            status_code=400,
            detail=f"Invalid file format. Allowed: {', '.join(allowed)}",
        )

    file_bytes = await file.read()
    return store_recording_result(db, meeting, file_bytes, file.filename, ext=ext)


def store_recording_result(
    db: Session, meeting: Meeting, file_bytes: bytes, filename: str | None, *, ext: str
) -> Recording:
    """Jalur penyimpanan hasil rekaman yang dipakai bersama upload manual dan rekam langsung.

    Memvalidasi ukuran/provider/isi/durasi, menyimpan ke storage, mengganti hasil proses
    lama, mengunci absensi, membuat baris Recording `queued`, menangani dua permintaan
    serentak, lalu mengantre `process_recording`. Pemeriksaan organizer, ekstensi, dan
    status pipeline awal tetap di pemanggil karena urutannya bagian dari kontrak upload.
    """
    meeting_id = meeting.id
    size = len(file_bytes)
    max_bytes = settings.MAX_UPLOAD_SIZE_MB * 1024 * 1024
    if size > max_bytes:
        raise HTTPException(
            status_code=413,
            detail=f"File exceeds maximum size of {settings.MAX_UPLOAD_SIZE_MB}MB",
        )

    # Dicek di sini supaya gagalnya kelihatan saat upload (backend-api), bukan
    # menit kemudian di dalam Celery.
    if settings.LLM_PROVIDER == "openai" and size > settings.OPENAI_TRANSCRIBE_MAX_UPLOAD_MB * 1024 * 1024:
        raise HTTPException(
            status_code=413,
            detail=f"File terlalu besar untuk provider OpenAI (maks. "
                    f"{settings.OPENAI_TRANSCRIBE_MAX_UPLOAD_MB}MB). Gunakan file "
                    f"yang lebih kecil, atau hubungi admin untuk beralih ke provider Gemini.",
        )

    try:
        audio = MutagenFile(io.BytesIO(file_bytes))
    except Exception:
        audio = None
    if audio is None or audio.info is None:
        raise HTTPException(status_code=400, detail="File tidak dapat dibaca sebagai audio yang valid.")

    expected_type = _MUTAGEN_TYPE_BY_EXT.get(ext)
    if expected_type and not isinstance(audio, expected_type):
        raise HTTPException(status_code=400, detail="Isi file tidak sesuai dengan ekstensi yang diklaim.")

    duration_seconds = audio.info.length
    if duration_seconds > settings.max_audio_duration_seconds:
        raise HTTPException(
            status_code=400,
            detail=f"Durasi audio ({duration_seconds / 3600:.1f} jam) melebihi batas "
                    f"maksimum {settings.MAX_AUDIO_DURATION_HOURS} jam.",
        )

    object_key = storage.upload_file(file_bytes, filename or f"audio.{ext}", str(meeting_id))

    # Re-cek: upload ke storage di atas bisa makan waktu untuk file besar, jadi
    # status recording lama bisa saja berubah (mis. Celery baru mulai memproses)
    # sejak pengecekan di awal fungsi.
    # populate_existing: muat ulang dari DB walau objeknya sudah ada di sesi ini
    # (upload manual sudah memuatnya di pemeriksaan awal).
    existing = (
        db.query(Recording).filter(Recording.meeting_id == meeting_id).populate_existing().first()
    )
    try:
        _reject_if_pipeline_active(existing)
    except HTTPException:
        storage.delete_file(object_key)
        raise

    old_file_url = existing.file_url if existing else None
    if existing:
        _clear_previous_processing(db, existing, meeting)

    recording = Recording(
        meeting_id=meeting_id,
        file_url=object_key,
        size=size,
        duration=duration_seconds,
        processing_status=ProcessingStatus.queued,
    )
    db.add(recording)

    # Lock attendance segera saat recording diupload — sinyal meeting sudah selesai
    meeting.attendance_locked = True

    try:
        db.commit()
    except IntegrityError:
        # Dua upload konkuren ke meeting yang sama bisa lolos pengecekan _reject_if_
        # pipeline_active/`existing` sebelum salah satunya commit lebih dulu (unique
        # constraint di Recording.meeting_id). Yang kalah tidak boleh menyisakan file
        # yang sudah kadung diupload ke storage sebagai objek yatim.
        db.rollback()
        storage.delete_file(object_key)
        raise HTTPException(
            status_code=409,
            detail="Rekaman lain untuk meeting ini baru saja diupload secara bersamaan. Coba lagi.",
        )
    db.refresh(recording)

    if old_file_url:
        storage.delete_file(old_file_url)  # best-effort, sudah menelan ClientError di dalamnya

    # PIPELINE_ENGINE=rust: worker Rust mengambil rekaman `queued` langsung dari tabel
    # recordings, jadi Celery tidak boleh ikut memprosesnya.
    if settings.PIPELINE_ENGINE == "python":
        from app.tasks.process_recording import process_recording_task  # noqa: PLC0415
        process_recording_task.delay(str(recording.id), str(meeting_id))

    return recording


def audio_deleted_detail() -> str:
    return (
        f"Audio rekaman dihapus otomatis setelah {settings.RECORDING_AUDIO_RETENTION_DAYS} hari. "
        "Transkrip dan notulen tetap tersedia."
    )


def get_recording_status(db: Session, meeting_id: uuid.UUID, user_id: uuid.UUID) -> Recording:
    meeting = _get_meeting_or_404(db, meeting_id)
    _require_participant(meeting, user_id)

    recording = db.query(Recording).filter(Recording.meeting_id == meeting_id).first()
    if not recording:
        raise HTTPException(status_code=404, detail="Recording not found")
    return recording


def _iter_and_close(body):
    try:
        for chunk in body.iter_chunks(chunk_size=64 * 1024):
            yield chunk
    finally:
        body.close()


def get_recording_audio(db: Session, meeting_id: uuid.UUID, user_id: uuid.UUID):
    """Auth sama seperti get_recording_status: organizer ATAU participant boleh
    akses. Return (byte_iterator, content_type, content_length) untuk di-stream
    balik lewat StreamingResponse di router -- proxy authenticated, bukan
    presigned URL, supaya MinIO tidak perlu diekspos ke browser."""
    meeting = _get_meeting_or_404(db, meeting_id)
    _require_participant(meeting, user_id)

    recording = db.query(Recording).filter(Recording.meeting_id == meeting_id).first()
    if not recording:
        raise HTTPException(status_code=404, detail="Recording not found")
    if recording.audio_deleted_at is not None:
        raise HTTPException(status_code=410, detail=audio_deleted_detail())

    ext = recording.file_url.rsplit(".", 1)[-1].lower() if "." in recording.file_url else ""
    content_type = _AUDIO_CONTENT_TYPE_BY_EXT.get(ext, "application/octet-stream")

    try:
        body = storage.get_file_stream(recording.file_url)
    except FileNotFoundError:
        raise HTTPException(status_code=404, detail="Recording file not found in storage")

    return _iter_and_close(body), content_type, recording.size


def delete_recording(db: Session, meeting_id: uuid.UUID, user_id: uuid.UUID):
    _get_meeting_or_404(db, meeting_id)
    _require_organizer(db, meeting_id, user_id)

    recording = db.query(Recording).filter(Recording.meeting_id == meeting_id).first()
    if not recording:
        raise HTTPException(status_code=404, detail="Recording not found")
    _reject_if_pipeline_active(recording)

    storage.delete_file(recording.file_url)

    # Hanya file audio dan baris Recording: transkrip, ringkasan, action item, dan
    # status notulen tetap ada (notulen resmi tidak boleh hilang karena hapus audio).
    db.delete(recording)
    db.commit()
