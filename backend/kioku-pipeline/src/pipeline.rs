//! Satu percobaan memproses satu rekaman, langkah demi langkah seperti
//! backend/app/tasks/process_recording.py + ml/transcribe.py + ml/extract.py
//! + notulen_service.save_ai_results. Awalan pesan error disusun sama dengan Python
//! (ekor dari library — error SDK, parser JSON, Pydantic — tidak ditiru persis).

use crate::config::Config;
use crate::db::{self, ActionItemRow, Job, Results};
use crate::duration::audio_duration;
use crate::errors::{py_prefix, ErrorKind, PipelineError};
use crate::guards::Cleanup;
use crate::gemini::{file_part, http_kind, text_part, CallError, FileInfo, Gemini, Generated};
use kioku_common::pycompat::{fromisoformat, normalize_newlines, py_format, py_strip, round2, FormatError};
use crate::storage::{temp_path_for, Storage};
use serde_json::{json, Map, Value};
use sqlx::PgPool;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio_util::task::TaskTracker;
use uuid::Uuid;

const SUPPORTED: [&str; 7] = [".mp3", ".mp4", ".wav", ".m4a", ".flac", ".ogg", ".webm"];

pub struct Prompts {
    pub transcribe: String,
    pub summary: String,
    pub action_items: String,
}

impl Prompts {
    /// Dibaca seperti `Path.read_text(encoding="utf-8")` Python (CRLF/CR → LF).
    pub fn load(dir: &str) -> anyhow::Result<Self> {
        let read = |name: &str| -> anyhow::Result<String> {
            let raw = std::fs::read_to_string(Path::new(dir).join(name))?;
            Ok(normalize_newlines(&raw))
        };
        Ok(Self { transcribe: read("transcribe.txt")?, summary: read("summary.txt")?, action_items: read("action_items.txt")? })
    }
}

pub struct Ctx {
    pub cfg: Config,
    pub pool: PgPool,
    pub storage: Storage,
    pub gemini: Gemini,
    pub prompts: Prompts,
    /// Pembersihan latar yang ditinggalkan percobaan yang dibatalkan (lihat `guards::Cleanup`).
    pub cleanup: TaskTracker,
}

/// Menghapus file sementara saat keluar dari scope — juga kalau percobaan dibatalkan timeout.
struct TempFile(PathBuf);

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn mime_for(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).map(str::to_lowercase).as_deref() {
        Some("mp3") => "audio/mpeg",
        Some("mp4") | Some("m4a") => "audio/mp4",
        Some("wav") => "audio/wav",
        Some("flac") => "audio/flac",
        Some("ogg") => "audio/ogg",
        Some("webm") => "audio/webm",
        _ => "audio/mpeg",
    }
}

/// Nama tipe Python untuk nilai JSON (dipakai menyusun pesan AttributeError/TypeError).
fn py_type(v: &Value) -> &'static str {
    match v {
        Value::Null => "NoneType",
        Value::Bool(_) => "bool",
        Value::Number(n) if n.is_f64() => "float",
        Value::Number(_) => "int",
        Value::String(_) => "str",
        Value::Array(_) => "list",
        Value::Object(_) => "dict",
    }
}

/// Truthiness Python untuk nilai JSON.
fn py_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|f| f != 0.0).unwrap_or(true),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

fn bad(msg: impl Into<String>) -> PipelineError {
    PipelineError::new(ErrorKind::BadOutput, msg)
}

fn format_err(e: FormatError) -> PipelineError {
    let msg = match e {
        FormatError::KeyError(name) => format!("'{name}'"),
        FormatError::IndexError => "Replacement index 0 out of range for positional args tuple".into(),
        FormatError::ValueError => "Single '}' encountered in format string".into(),
    };
    PipelineError::new(ErrorKind::Infra, msg)
}

// ------------------------------------------------------------------ transcribe

/// Error di dalam blok `try` `_transcribe_gemini`: 4xx → "(permanen)", selain itu "Gemini STT gagal: …".
fn stt_error(e: CallError) -> PipelineError {
    let kind = http_kind(&e);
    let msg = match kind {
        ErrorKind::ProviderRejected { .. } => format!("Gemini STT gagal (permanen): {}", e.text()),
        _ => format!("Gemini STT gagal: {}", e.text()),
    };
    PipelineError::new(kind, msg)
}

async fn gemini_transcribe_raw(llm: &LlmRunner, audio: &Path) -> Result<String, PipelineError> {
    let timeout = llm.transcribe_timeout;
    let file: FileInfo = llm.gemini.upload_file(audio, mime_for(audio), timeout).await.map_err(stt_error)?;
    // finally: file Gemini selalu dihapus setelah upload berhasil, apa pun hasilnya. Lewat
    // Cleanup supaya tetap terhapus walau percobaan dibatalkan (batas waktu, worker
    // berhenti) atau panik sebelum sampai ke baris `run()`.
    let delete = {
        let (gemini, name) = (llm.gemini.clone(), file.name.clone());
        async move {
            if let Err(e) = gemini.delete_file(&name, timeout).await {
                tracing::warn!(file = %name, error = %e.text(), "Gagal menghapus file Gemini setelah transcribe");
            }
        }
    };
    let delete = Cleanup::new(&llm.cleanup, delete);
    let outcome = transcribe_uploaded(llm, file, timeout).await;
    delete.run().await;
    outcome
}

async fn transcribe_uploaded(llm: &LlmRunner, mut file: FileInfo, timeout: Duration) -> Result<String, PipelineError> {
    let mut waited = Duration::ZERO;
    while file.state == "PROCESSING" {
        if waited >= llm.file_processing_timeout {
            return Err(PipelineError::new(
                ErrorKind::ProviderFailed,
                "Gemini STT gagal: Timeout menunggu file selesai diproses Gemini",
            ));
        }
        tokio::time::sleep(llm.file_poll_interval).await;
        waited += llm.file_poll_interval;
        file = llm.gemini.get_file(&file.name, timeout).await.map_err(stt_error)?;
    }
    if file.state == "FAILED" {
        let detail = file.error.as_ref().map(Value::to_string).unwrap_or_else(|| "None".into());
        return Err(PipelineError::new(
            ErrorKind::ProviderFailed,
            format!("Gemini STT gagal: Gemini gagal memproses file audio yang diupload: {detail}"),
        ));
    }
    let parts = vec![file_part(&file), text_part(&llm.prompts.transcribe)];
    match llm.gemini.generate(parts, timeout).await.map_err(stt_error)? {
        Generated::Text(t) => Ok(t),
        Generated::Blocked(reason) => Err(PipelineError::new(
            ErrorKind::ProviderNoText,
            format!("Gemini tidak mengembalikan hasil (prompt diblokir: {reason})"),
        )),
        Generated::NoText(fr, fm) => Err(PipelineError::new(
            ErrorKind::ProviderNoText,
            format!("Gemini tidak mengembalikan teks transkrip (finish_reason={fr}, finish_message={fm})"),
        )),
    }
}

/// `raw_segments` → daftar (speaker, text) seperti list comprehension di `_transcribe_gemini`.
fn speaker_texts(raw: &Value) -> Result<Vec<(String, String)>, PipelineError> {
    let items: Vec<Value> = match raw {
        Value::Array(a) => a.clone(),
        // iterasi dict/str Python menghasilkan str → `.get` gagal; kosong = tanpa iterasi
        Value::Object(o) if o.is_empty() => vec![],
        Value::String(s) if s.is_empty() => vec![],
        Value::Object(_) | Value::String(_) => return Err(bad("'str' object has no attribute 'get'")),
        other => return Err(bad(format!("'{}' object is not iterable", py_type(other)))),
    };
    // Langkah 1 (list comprehension): `(seg.get("speaker") or "SPEAKER_00", seg.get("text", "").strip())`.
    let mut pairs: Vec<(Value, String)> = Vec::with_capacity(items.len());
    for seg in &items {
        let Value::Object(obj) = seg else {
            return Err(bad(format!("'{}' object has no attribute 'get'", py_type(seg))));
        };
        let speaker = match obj.get("speaker") {
            Some(v) if py_truthy(v) => v.clone(),
            _ => Value::String("SPEAKER_00".into()),
        };
        let text = match obj.get("text") {
            None => String::new(),
            Some(Value::String(s)) => py_strip(s).to_string(),
            Some(other) => return Err(bad(format!("'{}' object has no attribute 'strip'", py_type(other)))),
        };
        pairs.push((speaker, text));
    }
    // Langkah 2: buang text kosong. Langkah 3: TranscriptSegment memvalidasi speaker
    // hanya untuk segmen yang tersisa.
    pairs
        .into_iter()
        .filter(|(_, text)| !text.is_empty())
        .map(|(speaker, text)| match speaker {
            Value::String(s) => Ok((s, text)),
            _ => Err(bad("1 validation error for TranscriptSegment\nspeaker\n  Input should be a valid string")),
        })
        .collect()
}

/// Timestamp sintetis: proporsional jumlah karakter, minimal 0,5 dtk, `round(x, 2)` Python.
fn build_segments(texts: &[(String, String)], duration: f64) -> Value {
    let total_chars: usize = texts.iter().map(|(_, t)| t.chars().count()).sum();
    let mut current = 0.0_f64;
    let mut segs = Vec::with_capacity(texts.len());
    for (speaker, text) in texts {
        let ratio = if total_chars > 0 {
            text.chars().count() as f64 / total_chars as f64
        } else {
            1.0 / texts.len() as f64
        };
        let seg_duration = (duration * ratio).max(0.5);
        segs.push(json!({
            "speaker": speaker,
            "start": round2(current),
            "end": round2(current + seg_duration),
            "text": text,
        }));
        current += seg_duration;
    }
    Value::Array(segs)
}

fn strip_markdown_fence(raw: &str) -> &str {
    let trimmed = py_strip(raw);
    let Some(rest) = trimmed.strip_prefix("```") else {
        return trimmed;
    };
    let Some(nl) = rest.find('\n') else {
        return trimmed;
    };
    let body = py_strip(&rest[nl + 1..]);
    body.strip_suffix("```").map(py_strip).unwrap_or(body)
}

/// Parse JSON output LLM dengan toleransi fence markdown dan trailing characters setelah objek/array JSON valid.
pub(crate) fn parse_llm_json(raw: &str) -> serde_json::Result<Value> {
    let candidate = strip_markdown_fence(raw);
    match serde_json::from_str(candidate) {
        Ok(val) => Ok(val),
        Err(err) => {
            if candidate.starts_with('{') || candidate.starts_with('[') {
                let mut stream = serde_json::Deserializer::from_str(candidate).into_iter::<Value>();
                if let Some(Ok(val)) = stream.next() {
                    if val.is_object() || val.is_array() {
                        let trailing = candidate.len().saturating_sub(stream.byte_offset());
                        if trailing > 0 {
                            tracing::warn!(
                                trailing_bytes = trailing,
                                "Output JSON LLM mengandung trailing characters; menggunakan objek/array JSON pertama"
                            );
                        }
                        return Ok(val);
                    }
                }
            }
            Err(err)
        }
    }
}

pub async fn transcribe_with_llm(llm: &LlmRunner, audio: &Path) -> Result<Value, PipelineError> {
    if !audio.exists() {
        return Err(PipelineError::new(ErrorKind::InputInvalid, format!("File audio tidak ditemukan: {}", audio.display())));
    }
    let lower = audio.to_string_lossy().to_lowercase();
    if !SUPPORTED.iter().any(|ext| lower.ends_with(ext)) {
        return Err(PipelineError::new(ErrorKind::InputInvalid, format!("Format file tidak didukung: {}", audio.display())));
    }
    if llm.gemini_api_key.is_empty() {
        return Err(PipelineError::new(ErrorKind::Infra, "GEMINI_API_KEY tidak ditemukan di environment"));
    }
    let raw_text = gemini_transcribe_raw(llm, audio).await?;
    let raw: Value = parse_llm_json(&raw_text)
        .map_err(|e| bad(format!("Output Gemini bukan JSON valid: {e}")))?;
    let duration = audio_duration(audio).await;
    let texts = speaker_texts(&raw)?;
    if texts.is_empty() {
        return Err(bad("Gemini tidak mengembalikan segmen transkrip"));
    }
    Ok(build_segments(&texts, duration))
}

async fn complete(llm: &LlmRunner, prompt: &str) -> Result<String, PipelineError> {
    let res = llm.gemini.generate(vec![text_part(prompt)], llm.extract_timeout).await.map_err(|e| {
        let kind = http_kind(&e);
        let msg = match kind {
            ErrorKind::ProviderRejected { .. } => format!("Gemini tidak bisa diakses (permanen): {}", e.text()),
            _ => format!("Gemini tidak bisa diakses: {}", e.text()),
        };
        PipelineError::new(kind, msg)
    })?;
    match res {
        Generated::Text(t) => Ok(py_strip(&t).to_string()),
        Generated::Blocked(reason) => Err(PipelineError::new(
            ErrorKind::ProviderNoText,
            format!("Gemini tidak mengembalikan hasil (prompt diblokir: {reason})"),
        )),
        Generated::NoText(fr, fm) => Err(PipelineError::new(
            ErrorKind::ProviderNoText,
            format!("Gemini tidak mengembalikan teks (finish_reason={fr}, finish_message={fm})"),
        )),
    }
}

fn str_list(v: Option<&Value>) -> Option<Vec<String>> {
    v?.as_array()?.iter().map(|x| x.as_str().map(str::to_string)).collect()
}

struct Summary {
    tldr: String,
    decisions: Vec<String>,
    topics: Vec<String>,
}

async fn extract_summary(llm: &LlmRunner, transcript_text: &str) -> Result<Summary, PipelineError> {
    let prompt = py_format(&llm.prompts.summary, &HashMap::from([("transcript", transcript_text)])).map_err(format_err)?;
    let raw = complete(llm, &prompt).await?;
    let data: Value = parse_llm_json(&raw).map_err(|e| bad(format!("Output LLM bukan JSON valid: {e}")))?;
    let schema_err = |why: &str| bad(format!("Output LLM tidak sesuai skema SummaryResult: {why}\nRaw: {}", py_prefix(&raw, 500)));
    let Value::Object(obj) = &data else {
        return Err(schema_err(&format!("argument after ** must be a mapping, not {}", py_type(&data))));
    };
    let tldr = obj.get("tldr").and_then(Value::as_str).ok_or_else(|| schema_err("tldr: Input should be a valid string"))?;
    let decisions = str_list(obj.get("decisions")).ok_or_else(|| schema_err("decisions: Input should be a valid list of strings"))?;
    let topics = str_list(obj.get("topics")).ok_or_else(|| schema_err("topics: Input should be a valid list of strings"))?;
    Ok(Summary { tldr: tldr.to_string(), decisions, topics })
}

pub struct LlmRunner {
    pub gemini: Gemini,
    pub prompts: Prompts,
    pub gemini_api_key: String,
    pub file_processing_timeout: Duration,
    pub file_poll_interval: Duration,
    pub transcribe_timeout: Duration,
    pub extract_timeout: Duration,
    pub cleanup: TaskTracker,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AiItem {
    pub task: String,
    pub assignee_name: Option<String>,
    /// nilai mentah (bisa null/bukan string) — disimpan apa adanya di NotulenVersion
    pub due_date_text: Value,
}

pub async fn extract_action_items_with_llm(llm: &LlmRunner, transcript_text: &str, names: &[String]) -> Result<Vec<AiItem>, PipelineError> {
    let names_str = if names.is_empty() { "tidak diketahui".to_string() } else { names.join(", ") };
    let prompt = py_format(
        &llm.prompts.action_items,
        &HashMap::from([("transcript", transcript_text), ("participant_names", names_str.as_str())]),
    )
    .map_err(format_err)?;
    let raw = complete(llm, &prompt).await?;
    let data: Value = parse_llm_json(&raw).map_err(|e| bad(format!("Output LLM bukan JSON valid: {e}")))?;
    let items = match &data {
        Value::Object(obj) => obj
            .get("action_items")
            .cloned()
            .ok_or_else(|| bad(format!("Output LLM tidak punya key 'action_items': {}", py_prefix(&raw, 500))))?,
        other => other.clone(),
    };
    let schema_err = |why: String| bad(format!("Output LLM tidak sesuai skema ActionItem: {why}\nRaw: {}", py_prefix(&raw, 500)));
    let list = match &items {
        Value::Array(a) => a.clone(),
        Value::Object(o) if o.is_empty() => vec![],
        Value::String(s) if s.is_empty() => vec![],
        Value::Object(_) | Value::String(_) => return Err(schema_err("argument after ** must be a mapping, not str".into())),
        other => return Err(schema_err(format!("'{}' object is not iterable", py_type(other)))),
    };
    let mut out = Vec::with_capacity(list.len());
    for item in &list {
        let Value::Object(obj) = item else {
            return Err(schema_err(format!("argument after ** must be a mapping, not {}", py_type(item))));
        };
        let task = obj.get("task").and_then(Value::as_str).ok_or_else(|| schema_err("task: Input should be a valid string".into()))?;
        let opt_str = |key: &str| -> Result<Value, PipelineError> {
            match obj.get(key) {
                None | Some(Value::Null) => Ok(Value::Null),
                Some(Value::String(s)) => Ok(Value::String(s.clone())),
                Some(_) => Err(schema_err(format!("{key}: Input should be a valid string"))),
            }
        };
        let assignee = opt_str("assignee_name")?;
        let due = opt_str("due_date_text")?;
        out.push(AiItem {
            task: task.to_string(),
            // `item.assignee_name or getattr(item, "assignee", None)` → "" jadi None
            assignee_name: assignee.as_str().filter(|s| !s.is_empty()).map(str::to_string),
            due_date_text: due,
        });
    }
    Ok(out)
}

// ------------------------------------------------------------------ simpan

fn build_results(segments: Value, summary: Summary, items: Vec<AiItem>, participants: &[db::Participant]) -> Results {
    // dict comprehension Python: nama dobel → yang terakhir menang
    let mut by_name: HashMap<&str, Uuid> = HashMap::new();
    for p in participants {
        by_name.insert(p.display_name.as_str(), p.id);
    }
    let mut rows = Vec::with_capacity(items.len());
    let mut ai_items = Vec::with_capacity(items.len());
    for item in &items {
        let participant = item.assignee_name.as_deref().and_then(|n| by_name.get(n).copied());
        let ai_assignee_text = match (&item.assignee_name, participant) {
            (Some(name), None) => Some(name.clone()),
            _ => None,
        };
        let (mut due_date, mut ai_due_date_text) = (None, None);
        if let Value::String(raw) = &item.due_date_text {
            let stripped = py_strip(raw);
            if !stripped.is_empty() {
                match fromisoformat(stripped) {
                    Some(d) => due_date = Some(d),
                    None => ai_due_date_text = Some(raw.clone()),
                }
            }
        }
        rows.push(ActionItemRow {
            task: item.task.clone(),
            assignee_participant_id: participant,
            due_date,
            ai_assignee_text,
            ai_due_date_text,
        });
        let mut ai = Map::new();
        ai.insert("task".into(), json!(item.task));
        ai.insert("assignee_name".into(), json!(item.assignee_name));
        ai.insert("due_date_text".into(), item.due_date_text.clone());
        ai_items.push(Value::Object(ai));
    }
    let ai_version_content = json!({
        "tldr": summary.tldr,
        "decisions": summary.decisions,
        "topics": summary.topics,
        "action_items": ai_items,
    });
    Results {
        segments,
        tldr: summary.tldr,
        decisions: json!(summary.decisions),
        topics: json!(summary.topics),
        action_items: rows,
        ai_version_content,
    }
}

// ------------------------------------------------------------------ satu percobaan

pub async fn run_attempt(ctx: &Ctx, job: &Job) -> Result<(), PipelineError> {
    db::set_step(&ctx.pool, job, "upload", "transcribing").await?;

    let llm = LlmRunner {
        gemini: ctx.gemini.clone(),
        prompts: Prompts {
            transcribe: ctx.prompts.transcribe.clone(),
            summary: ctx.prompts.summary.clone(),
            action_items: ctx.prompts.action_items.clone(),
        },
        gemini_api_key: ctx.cfg.gemini_api_key.clone(),
        file_processing_timeout: ctx.cfg.file_processing_timeout,
        file_poll_interval: ctx.cfg.file_poll_interval,
        transcribe_timeout: ctx.cfg.transcribe_timeout,
        extract_timeout: ctx.cfg.extract_timeout,
        cleanup: ctx.cleanup.clone(),
    };

    let tmp = TempFile(temp_path_for(&job.file_url));
    ctx.storage.download(&job.file_url, &tmp.0).await?;
    let segments = transcribe_with_llm(&llm, &tmp.0).await?;
    db::set_step(&ctx.pool, job, "transcribe", "diarizing").await?;
    db::set_step(&ctx.pool, job, "diarize", "extracting").await?;

    let participants = db::participants(&ctx.pool, job.meeting_id).await?;
    let names: Vec<String> = participants.iter().map(|p| p.display_name.clone()).collect();
    let transcript_text = segments
        .as_array()
        .map(|segs| {
            segs.iter()
                .map(|s| format!("{}: {}", s["speaker"].as_str().unwrap_or_default(), s["text"].as_str().unwrap_or_default()))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();
    let summary = extract_summary(&llm, &transcript_text).await?;
    let items = extract_action_items_with_llm(&llm, &transcript_text, &names).await?;

    let results = build_results(segments, summary, items, &participants);
    // save_results juga menandai langkah `extract` selesai dan status `completed` (satu transaksi).
    db::save_results(&ctx.pool, job, &results).await?;
    drop(tmp);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_match_python_example() {
        // contoh dari parity/tests/test_pipeline.py (dihitung manual)
        let texts = vec![
            ("SPEAKER_00".to_string(), "Selamat pagi semua, kita mulai.".to_string()),
            ("SPEAKER_00".to_string(), "Saya setuju dengan rencana {anggaran} é—ok.".to_string()),
            ("SPEAKER_02".to_string(), "Ani akan kirim laporan.".to_string()),
        ];
        let segs = build_segments(&texts, 2.0);
        let se: Vec<(f64, f64)> = segs.as_array().unwrap().iter().map(|s| (s["start"].as_f64().unwrap(), s["end"].as_f64().unwrap())).collect();
        assert_eq!(se, vec![(0.0, 0.64), (0.64, 1.53), (1.53, 2.03)]);
    }

    #[test]
    fn speaker_falls_back_and_blank_text_is_dropped() {
        let raw = json!([{"speaker": "", "text": " a "}, {"text": "   "}, {"speaker": null, "text": "b"}]);
        assert_eq!(
            speaker_texts(&raw).unwrap(),
            vec![("SPEAKER_00".to_string(), "a".to_string()), ("SPEAKER_00".to_string(), "b".to_string())]
        );
    }

    #[test]
    fn non_string_speaker_on_blank_text_is_dropped_before_validation() {
        // Python membuang segmen bertext kosong dulu; TranscriptSegment (validasi speaker)
        // hanya dibuat untuk segmen yang tersisa.
        let raw = json!([{"speaker": 1, "text": "  "}, {"speaker": "SPEAKER_00", "text": "halo"}]);
        assert_eq!(speaker_texts(&raw).unwrap(), vec![("SPEAKER_00".to_string(), "halo".to_string())]);
    }

    #[test]
    fn non_string_speaker_on_kept_text_is_rejected() {
        let raw = json!([{"speaker": 1, "text": "halo"}]);
        let err = speaker_texts(&raw).unwrap_err();
        assert!(err.message.starts_with("1 validation error for TranscriptSegment"), "{}", err.message);
    }

    #[test]
    fn empty_string_assignee_is_treated_as_none() {
        let p = vec![db::Participant { id: Uuid::nil(), display_name: String::new() }];
        let items = vec![AiItem { task: "t".into(), assignee_name: None, due_date_text: json!("  ") }];
        let r = build_results(json!([]), Summary { tldr: "x".into(), decisions: vec![], topics: vec![] }, items, &p);
        assert_eq!(r.action_items[0].assignee_participant_id, None);
        assert_eq!(r.action_items[0].ai_due_date_text, None);
    }

    #[test]
    fn parse_llm_json_extracts_object_or_array_with_trailing_characters() {
        let arr = r#"[{"speaker":"SPEAKER_00","text":"Halo"}]"#.to_string() + "\ntrailing characters from model";
        let parsed = parse_llm_json(&arr).expect("array dengan trailing text harus bisa diparse");
        assert_eq!(parsed.as_array().unwrap().len(), 1);
        assert_eq!(parsed[0]["text"], "Halo");

        let obj = r#"{"tldr":"Ringkasan","decisions":[],"topics":[]}{"duplicate":true}"#;
        let parsed_obj = parse_llm_json(obj).expect("object dengan blok JSON susulan harus mengambil blok pertama");
        assert_eq!(parsed_obj["tldr"], "Ringkasan");
    }

    #[test]
    fn parse_llm_json_strips_markdown_code_fences() {
        let fenced = "```json\n[{\"speaker\":\"SPEAKER_00\",\"text\":\"Ok\"}]\n```";
        let parsed = parse_llm_json(fenced).expect("markdown json fence harus bisa diparse");
        assert_eq!(parsed[0]["speaker"], "SPEAKER_00");

        let fenced_plain = "```\n{\"tldr\":\"Ringkas\",\"decisions\":[],\"topics\":[]}\n```\nCatatan tambahan";
        let parsed_plain = parse_llm_json(fenced_plain).expect("fence polos + catatan tambahan harus bisa diparse");
        assert_eq!(parsed_plain["tldr"], "Ringkas");
    }

    #[test]
    fn parse_llm_json_rejects_non_json_and_unclosed_input() {
        assert!(parse_llm_json("Maaf, saya tidak bisa memproses audio").is_err());
        assert!(parse_llm_json("[{\"speaker\":\"SPEAKER_00\"").is_err());
        assert!(parse_llm_json("123 trailing").is_err());
    }
}
