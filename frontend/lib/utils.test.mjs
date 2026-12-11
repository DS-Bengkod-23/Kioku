import test from "node:test";
import assert from "node:assert/strict";
import { extractApiError, formatLocalDateTimeInput, getApiErrorStatus } from "./utils.ts";

test("formatLocalDateTimeInput mengonversi ISO UTC ke waktu lokal tanpa memotong UTC mentah", () => {
  // Pengujian dijalankan dengan TZ=Asia/Jakarta (UTC+7)
  assert.equal(formatLocalDateTimeInput("2026-12-12T10:00:00Z"), "2026-12-12T17:00");
  assert.equal(formatLocalDateTimeInput("2026-12-12T20:30:00Z"), "2026-12-13T03:30");
  assert.equal(formatLocalDateTimeInput(null), "");
  assert.equal(formatLocalDateTimeInput(undefined), "");
  assert.equal(formatLocalDateTimeInput("bukan-tanggal"), "");
});

test("extractApiError mengekstrak string, list Pydantic, dan fallback tanpa melempar error", () => {
  assert.equal(
    extractApiError({ response: { data: { detail: "Email belum diverifikasi" } } }, "fallback"),
    "Email belum diverifikasi"
  );
  assert.equal(
    extractApiError(
      { response: { data: { detail: [{ msg: "Field required" }, { msg: "Invalid value" }] } } },
      "fallback"
    ),
    "Field required · Invalid value"
  );
  assert.equal(extractApiError(new Error("boom"), "fallback"), "fallback");
  assert.equal(extractApiError(null, "fallback"), "fallback");
});

test("getApiErrorStatus mengambil HTTP status secara aman dari error Axios/unknown", () => {
  assert.equal(getApiErrorStatus({ response: { status: 403 } }), 403);
  assert.equal(getApiErrorStatus({ response: {} }), undefined);
  assert.equal(getApiErrorStatus("oops"), undefined);
});
