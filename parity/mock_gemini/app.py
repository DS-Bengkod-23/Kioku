"""Server tiruan Gemini untuk test paritas pipeline rekaman (Python vs Rust).

Meniru bagian API Gemini yang dipakai Kioku, sesuai protokol SDK google-genai:
- POST /upload/v1/files              → buka upload resumable (header x-goog-upload-url)
- POST /_upload/{id}                     → potongan file; "upload, finalize" menutupnya
- GET  /v1/files/{id}                → status file (PROCESSING/ACTIVE/FAILED)
- DELETE /v1/files/{id}
- POST /v1/models/{model}:generateContent
- GET  /oauth2/v1/certs                  → sertifikat Google uji (verifikasi ID token SSO, Tahap 3)
- POST /token (refresh_token + authorization_code), POST/PATCH/DELETE /calendar/v3/calendars/primary/events[/{id}]
                                          → Google OAuth refresh + Calendar (sync, Tahap 4);
                                            skenario & log lewat /_gcal/reset dan /_gcal/requests

Skenario diatur per test lewat POST /_control/reset, semua request direkam dan
bisa dibaca lewat GET /_control/requests. Satu proses, state di memori.
"""
import json
import uuid
from pathlib import Path
from typing import Any

from fastapi import FastAPI, Request, Response
from fastapi.responses import JSONResponse

app = FastAPI()

# Sertifikat kunci uji parity/oracle/google_test_key.pem; kid sama dengan GOOGLE_KID di gen_oracle.py.
GOOGLE_KID = "parity-kid-1"
_GOOGLE_CERT = Path(__file__).with_name("google_test_cert.pem").read_text()


@app.get("/oauth2/v1/certs")
def google_certs():
    return JSONResponse({GOOGLE_KID: _GOOGLE_CERT}, headers={"cache-control": "public, max-age=3600"})

ACTION_ITEMS_MARKER = "Ekstrak semua action item dari transkrip di atas"

_state: dict[str, Any] = {}


def _reset(scenario: dict | None = None) -> None:
    scenario = scenario or {}
    _state.clear()
    _state.update(
        files={},
        requests=[],
        # status file saat upload selesai, lalu urutan status untuk tiap GET berikutnya
        upload_state=scenario.get("upload_state", "ACTIVE"),
        get_states=list(scenario.get("get_states", [])),
        # antrean respons per jenis panggilan; item terakhir dipakai ulang kalau habis
        generate={k: list(v) for k, v in scenario.get("generate", {}).items()},
    )


_reset()


def _file_json(request: Request, file_id: str) -> dict:
    f = _state["files"][file_id]
    base = str(request.base_url)
    return {
        "name": f"files/{file_id}",
        "uri": f"{base}v1/files/{file_id}",
        "mimeType": f["mime_type"],
        "sizeBytes": str(f["received"]),
        "state": f["state"],
    }


def _record(request: Request, **extra) -> None:
    _state["requests"].append(
        {"method": request.method, "path": request.url.path, **extra}
    )


@app.post("/_control/reset")
async def control_reset(request: Request):
    body = await request.body()
    _reset(json.loads(body) if body else None)
    return {"ok": True}


@app.get("/_control/requests")
async def control_requests():
    return _state["requests"]


@app.post("/upload/v1/files")
async def upload_start(request: Request):
    body = await request.json()
    file_id = uuid.uuid4().hex[:12]
    mime = request.headers.get("x-goog-upload-header-content-type") or body.get("file", {}).get("mimeType")
    _state["files"][file_id] = {"mime_type": mime, "received": 0, "state": "PROCESSING"}
    _record(
        request,
        kind="upload_start",
        mime_type=mime,
        declared_size=request.headers.get("x-goog-upload-header-content-length"),
        protocol=request.headers.get("x-goog-upload-protocol"),
        command=request.headers.get("x-goog-upload-command"),
        api_key=request.headers.get("x-goog-api-key"),
        body=body,
        content_type=request.headers.get("content-type"),
    )
    upload_url = f"{request.base_url}_upload/{file_id}"
    return JSONResponse({}, headers={"x-goog-upload-url": upload_url})


@app.post("/_upload/{file_id}")
async def upload_chunk(file_id: str, request: Request):
    data = await request.body()
    f = _state["files"][file_id]
    f["received"] += len(data)
    command = request.headers.get("x-goog-upload-command", "")
    _record(request, kind="upload_chunk", command=command, offset=request.headers.get("x-goog-upload-offset"), size=len(data))
    if "finalize" not in command:
        return Response(status_code=200, headers={"x-goog-upload-status": "active"})
    f["state"] = _state["upload_state"]
    return JSONResponse({"file": _file_json(request, file_id)}, headers={"x-goog-upload-status": "final"})


@app.get("/v1/files/{file_id}")
async def get_file(file_id: str, request: Request):
    _record(request, kind="get_file")
    f = _state["files"][file_id]
    if _state["get_states"]:
        f["state"] = _state["get_states"].pop(0)
    return _file_json(request, file_id)


@app.delete("/v1/files/{file_id}")
async def delete_file(file_id: str, request: Request):
    _record(request, kind="delete_file")
    _state["files"].pop(file_id, None)
    return {}


def _classify(body: dict) -> tuple[str, str]:
    parts = body["contents"][0]["parts"]
    prompt = "".join(p.get("text", "") for p in parts)
    if any("fileData" in p or "file_data" in p for p in parts):
        return "transcribe", prompt
    if ACTION_ITEMS_MARKER in prompt:
        return "action_items", prompt
    return "summary", prompt


def _next_response(kind: str) -> dict:
    queue = _state["generate"].get(kind)
    if not queue:
        return {"status": 500, "error": {"code": 500, "message": f"skenario tidak mengatur {kind}", "status": "INTERNAL"}}
    return queue.pop(0) if len(queue) > 1 else queue[0]


@app.post("/v1/models/{model_action:path}")
async def generate_content(model_action: str, request: Request):
    body = await request.json()
    kind, prompt = _classify(body)
    _record(
        request,
        kind=f"generate_{kind}",
        model_action=model_action,
        prompt=prompt,
        generation_config=body.get("generationConfig"),
        parts=[{k: v for k, v in p.items() if k != "text"} for p in body["contents"][0]["parts"]],
    )
    spec = _next_response(kind)
    if "status" in spec:
        return JSONResponse({"error": spec["error"]}, status_code=spec["status"])
    if spec.get("no_candidates"):
        return {"candidates": [], "promptFeedback": {"blockReason": spec.get("block_reason", "SAFETY")}}
    if spec.get("empty"):
        return {
            "candidates": [
                {"content": {"parts": [], "role": "model"}, "finishReason": spec.get("finish_reason", "SAFETY")}
            ]
        }
    return {
        "candidates": [
            {"content": {"parts": [{"text": spec["text"]}], "role": "model"}, "finishReason": "STOP"}
        ]
    }


# ---- Google OAuth token + Calendar (Tahap 4) --------------------------------------------------
# State terpisah dari skenario Gemini. ID event diturunkan dari access token (bukan urutan request),
# supaya hasilnya sama walau urutan peserta yang disinkron berbeda antar-engine.
import hashlib  # noqa: E402
from urllib.parse import parse_qsl  # noqa: E402

_gcal: dict[str, Any] = {"requests": [], "invalid_grant": False, "patch_404": False}


@app.post("/_gcal/reset")
async def gcal_reset(request: Request):
    body = await request.body()
    scenario = json.loads(body) if body else {}
    _gcal.update(requests=[], invalid_grant=scenario.get("invalid_grant", False), patch_404=scenario.get("patch_404", False))
    return {"ok": True}


@app.get("/_gcal/requests")
async def gcal_requests():
    return _gcal["requests"]


async def _gcal_record(request: Request, **extra) -> None:
    raw = await request.body()
    try:
        body = json.loads(raw) if raw else None
    except ValueError:
        body = dict(parse_qsl(raw.decode()))
    _gcal["requests"].append({"method": request.method, "path": request.url.path,
                              "auth": request.headers.get("authorization"), "body": body, **extra})


@app.post("/token")
async def oauth_token(request: Request):
    await _gcal_record(request)
    if _gcal["invalid_grant"]:
        return JSONResponse({"error": "invalid_grant", "error_description": "Token has been expired or revoked."}, 400)
    form = dict(parse_qsl((await request.body()).decode()))
    if form.get("grant_type") == "authorization_code":
        # Tahap 7 (callback OAuth): kode "bad…" → 400, "norefresh…" → tanpa refresh_token.
        code = form.get("code", "")
        if code.startswith("bad"):
            return JSONResponse({"error": "invalid_grant", "error_description": "Bad Request"}, 400)
        out = {"access_token": f"acc-{code}", "expires_in": 3599, "token_type": "Bearer"}
        if not code.startswith("norefresh"):
            out["refresh_token"] = f"ref-{code}"
        return out
    return {"access_token": f"acc-{form.get('refresh_token')}", "expires_in": 3599, "token_type": "Bearer"}


def _event_id(request: Request) -> str:
    return "evt-" + hashlib.sha1((request.headers.get("authorization") or "").encode()).hexdigest()[:10]


@app.post("/calendar/v3/calendars/primary/events")
async def event_insert(request: Request):
    await _gcal_record(request)
    return {"id": _event_id(request), "status": "confirmed"}


@app.patch("/calendar/v3/calendars/primary/events/{event_id}")
async def event_patch(event_id: str, request: Request):
    await _gcal_record(request)
    if _gcal["patch_404"]:
        return JSONResponse({"error": {"code": 404, "message": "Not Found"}}, 404)
    return {"id": event_id, "status": "confirmed"}


@app.delete("/calendar/v3/calendars/primary/events/{event_id}")
async def event_delete(event_id: str, request: Request):
    await _gcal_record(request)
    return Response(status_code=204)
