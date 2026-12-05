"""Tanggal/jam yang dicetak untuk manusia (email, PDF notulen) selalu dalam WIB.

Kolom `timestamptz` dibaca dalam UTC (zona sesi Postgres Kioku), jadi tanpa konversi ini
rapat jam 21:00 WIB tercetak "14:00". WIB = UTC+7 tetap (Indonesia tidak memakai DST);
sengaja bukan `ZoneInfo("Asia/Jakarta")` supaya tidak bergantung tzdata di image.
"""
from datetime import datetime, timedelta, timezone

WIB = timezone(timedelta(hours=7))

BULAN = [
    "", "Januari", "Februari", "Maret", "April", "Mei", "Juni",
    "Juli", "Agustus", "September", "Oktober", "November", "Desember",
]


def to_wib(dt: datetime) -> datetime:
    """Datetime naive dianggap UTC (sama dengan cara Kioku menyimpannya)."""
    if dt.tzinfo is None:
        dt = dt.replace(tzinfo=timezone.utc)
    return dt.astimezone(WIB)


def fmt_long_wib(dt: datetime) -> str:
    """`05 Desember 2026 21:00 WIB` — format jam rapat di email."""
    d = to_wib(dt)
    return f"{d.day:02d} {BULAN[d.month]} {d.year} {d.hour:02d}:{d.minute:02d} WIB"
