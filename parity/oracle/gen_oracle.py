"""Hasilkan oracle.json: perilaku Python 3.11 asli yang harus ditiru worker Rust persis.

Jalankan di image celery-worker (Python yang sama dengan production):
    docker compose run --rm --no-deps -v ./parity:/app/parity celery-worker \
        python /app/parity/oracle/gen_oracle.py
Hasilnya di-commit; test Rust (pycompat) membacanya.
"""
import json
import random
import tempfile
from datetime import date
from pathlib import Path

OUT = Path(__file__).with_name("oracle.json")


def round2_cases() -> list:
    xs = [0.0, 0.5, 0.125, 0.375, 0.625, 2.675, 1.005, 1.015, 1.025, 0.045, 123.455, 1e-9, 0.004999999,
          0.005, 0.015, 0.025, 0.035, 2.0257731958762886, 0.6391752577319587, 1.5257731958762886,
          7199.995, 3599.125, 0.1 + 0.2, 1 / 3, 2 / 3, 10.0 / 6]
    rng = random.Random(20261202)
    xs += [rng.uniform(0, 7200) for _ in range(400)]
    xs += [round(rng.uniform(0, 100), 3) for _ in range(200)]  # banyak kasus tepat-setengah di desimal ke-3
    xs += [k / 1000 for k in range(0, 2000, 5)]
    return [[repr(x), repr(round(x, 2))] for x in xs]


def fromisoformat_cases() -> list:
    strings = [
        "2026-12-10", "20261211", "2026-W50", "2026W50", "2026-W50-3", "2026W503", "2026-W53-1", "2020-W53-7",
        "2026-02-29", "2024-02-29", "2026-13-01", "2026-00-10", "2026-12-32", "0000-01-01", "0001-01-01",
        "9999-12-31", "2026-1-1", "2026-12-1", "2026/12/10", "2026-12-10T10:00", "10-12-2026", "minggu depan",
        "", "2026", "202612", "2026-12", "2026-1210", "202612-10", "2026-W5-1", "2026-W00-1", "2026-W01-0",
        "2026-W01-8", "2026W01-1", "2026-W011", "２０２６-12-10", "2026-12-1a", "+026-12-10", " 026-12-10",
        "2026-12-10 ", "2_26-12-10", "2026-ab-10", "2026-W1a-1", "2026-12-10Z", "1999-W52-7",
    ]
    out = []
    for s in strings:
        try:
            out.append([s, date.fromisoformat(s).isoformat()])
        except ValueError:
            out.append([s, None])
    return out


def strip_cases() -> list:
    chars = ["\t", "\n", "\x0b", "\x0c", "\r", "\x1c", "\x1d", "\x1e", "\x1f", " ", "\x85", "\xa0", " ",
             " ", " ", " ", "​", " ", " ", " ", " ", "　", "﻿", "\x00"]
    out = [[f"{c}x{c}", f"{c}x{c}".strip()] for c in chars]
    out += [["  a b  ", "  a b  ".strip()], ["", ""], ["   ", ""], ["é—ok", "é—ok"]]
    return out


def format_cases() -> list:
    templates = ["{a}", "{{a}}", "x{a}y{b}z", "{a}{{", "}}{a}", "{{{a}}}", "no fields", "{a}{a}",
                 "{ a}", "{c}", "{", "}", "a{b", "{a}}", "{{}}", "{}"]
    kwargs = {"a": "A{b}", "b": "B}}"}
    out = []
    for t in templates:
        try:
            out.append([t, t.format(**kwargs)])
        except (KeyError, IndexError, ValueError) as e:
            out.append([t, {"error": type(e).__name__}])
    return out


def newline_cases() -> list:
    raw = ["a\r\nb", "a\rb", "a\nb", "a\r\n\r\nb\r", "\r\n", "x\n\ry"]
    out = []
    with tempfile.TemporaryDirectory() as d:
        for i, r in enumerate(raw):
            p = Path(d) / f"{i}.txt"
            p.write_bytes(r.encode())
            out.append([r, p.read_text(encoding="utf-8")])
    return out


RUST_SETTINGS = [
    "MINIO_SECURE", "LLM_PROVIDER", "GEMINI_API_KEY", "GEMINI_MODEL", "GEMINI_BASE_URL",
    "GEMINI_FILE_PROCESSING_TIMEOUT_SECONDS", "GEMINI_FILE_POLL_INTERVAL_SECONDS",
    "LLM_TRANSCRIBE_TIMEOUT_SECONDS", "LLM_EXTRACT_TIMEOUT_SECONDS", "PIPELINE_MAX_RETRIES",
    "PIPELINE_RETRY_BACKOFF_SECONDS", "PIPELINE_RETRY_BACKOFF_MAX_SECONDS", "PIPELINE_SOFT_TIME_LIMIT_SECONDS",
    "PIPELINE_ENGINE", "PIPELINE_MAX_CONCURRENT", "PIPELINE_LEASE_SECONDS", "PIPELINE_POLL_INTERVAL_SECONDS",
    # kioku-gateway (Tahap 2)
    "GATEWAY_RUST_ROUTES", "GATEWAY_UPSTREAM_URL", "GATEWAY_UPSTREAM_CONNECT_TIMEOUT_SECONDS",
    "GATEWAY_UPSTREAM_POOL_IDLE_SECONDS", "GATEWAY_TRUSTED_PROXIES", "APP_ENV", "CORS_ORIGINS",
    "MAX_UPLOAD_SIZE_MB", "ALLOWED_AUDIO_FORMATS", "AVATAR_MAX_SIZE_MB", "RECORDING_POLL_INTERVAL_SECONDS",
    "RECORDING_POLL_MAX_MINUTES", "RECORDING_CHUNK_SECONDS", "MAX_AUDIO_DURATION_HOURS",
]


def settings_defaults() -> dict:
    # Default HARUS satu sumber dengan backend/app/config.py; test Rust membandingkan tabel defaultnya dengan ini.
    from app.config import Settings

    return {name: Settings.model_fields[name].default for name in RUST_SETTINGS}


if __name__ == "__main__":
    OUT.write_text(
        json.dumps(
            {
                "round2": round2_cases(),
                "fromisoformat": fromisoformat_cases(),
                "strip": strip_cases(),
                "format": format_cases(),
                "format_kwargs": {"a": "A{b}", "b": "B}}"},
                "read_text_newlines": newline_cases(),
                "settings_defaults": settings_defaults(),
            },
            ensure_ascii=True,
            indent=1,
        ),
        encoding="utf-8",
        newline="\n",
    )
    print("written", OUT)
