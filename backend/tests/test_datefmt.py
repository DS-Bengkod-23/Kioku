from datetime import datetime, timedelta, timezone

from app.services.datefmt import BULAN, fmt_long_wib, to_wib


def test_fmt_long_wib_rolls_over_to_the_wib_day():
    assert fmt_long_wib(datetime(2026, 12, 4, 17, 30, tzinfo=timezone.utc)) == "05 Desember 2026 00:30 WIB"


def test_naive_datetime_is_treated_as_utc():
    assert fmt_long_wib(datetime(2026, 1, 2, 3, 4)) == "02 Januari 2026 10:04 WIB"


def test_aware_wib_input_keeps_its_wall_clock():
    wib = timezone(timedelta(hours=7))
    assert fmt_long_wib(datetime(2026, 5, 9, 21, 0, tzinfo=wib)) == "09 Mei 2026 21:00 WIB"


def test_to_wib_shifts_utc_by_seven_hours():
    got = to_wib(datetime(2026, 11, 15, 14, 0, tzinfo=timezone.utc))
    assert (got.day, got.hour, got.utcoffset()) == (15, 21, timedelta(hours=7))


def test_bulan_is_indexed_by_month_number():
    assert (BULAN[1], BULAN[8], BULAN[12]) == ("Januari", "Agustus", "Desember")
