from celery import Celery
from celery.schedules import crontab
from app.config import settings

celery_app = Celery(
    "kioku",
    broker=settings.REDIS_URL,
    backend=settings.REDIS_URL,
    include=[
        "app.tasks.process_recording",
        "app.tasks.calendar_sync",
        "app.tasks.action_item_reminders",
        "app.tasks.send_notulen",
        "app.tasks.recording_session",
    ],
)

celery_app.conf.timezone = "UTC"
# Tanpa ini prefork membuat satu proses per CPU (8 proses di laptop 8 core).
celery_app.conf.worker_concurrency = settings.CELERY_WORKER_CONCURRENCY
celery_app.conf.beat_schedule = {
    "send-action-item-reminders-daily": {
        "task": "app.tasks.action_item_reminders.send_action_item_reminders_task",
        # Jam dari .env (default 8 pagi UTC). Kalau REMINDER_ENGINE=rust task ini no-op.
        "schedule": crontab(hour=settings.ACTION_ITEM_REMINDER_HOUR_UTC, minute=0),
    },
    "sweep-recording-sessions": {
        "task": "app.tasks.recording_session.sweep_recording_sessions_task",
        # Detik; interval dari .env supaya bisa disetel tanpa mengubah kode.
        "schedule": settings.RECORDING_SWEEP_INTERVAL_MINUTES * 60.0,
    },
}
