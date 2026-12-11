//! Evaluasi kualitas pipeline ML Kioku di Rust (port dari `ml/evaluation/evaluate.py`).
//! Metrik: WER (Word Error Rate) & Action Item F1 terhadap `golden_dataset/`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use kioku_common::env::Env;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio_util::task::TaskTracker;

use crate::config::DEFAULTS;
use crate::errors::{is_permanent, PipelineError};
use crate::gemini::Gemini;
use crate::pipeline::{extract_action_items_with_llm, transcribe_with_llm, LlmRunner, Prompts};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct EvalActionItem {
    pub task: String,
    pub assignee_name: Option<String>,
    pub due_date_text: Value,
}

#[derive(Clone, Debug, Serialize)]
pub struct SampleEvalResult {
    pub sample: String,
    pub wer: f64,
    pub action_item_f1: f64,
    pub golden_action_items: Vec<EvalActionItem>,
    pub predicted_action_items: Vec<EvalActionItem>,
}

#[derive(Clone, Debug, Serialize)]
pub struct EvalReport {
    pub samples: Vec<SampleEvalResult>,
    pub avg_wer: f64,
    pub avg_f1: f64,
}

fn round4(x: f64) -> f64 {
    (x * 10000.0).round() / 10000.0
}

/// Word Error Rate (Levenshtein pada kata lowercase whitespace-split).
pub fn compute_wer(reference: &str, hypothesis: &str) -> f64 {
    let ref_words: Vec<String> = reference.to_lowercase().split_whitespace().map(str::to_string).collect();
    let hyp_words: Vec<String> = hypothesis.to_lowercase().split_whitespace().map(str::to_string).collect();

    let rows = ref_words.len() + 1;
    let cols = hyp_words.len() + 1;
    let mut d = vec![vec![0usize; cols]; rows];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..rows {
        for j in 1..cols {
            let cost = usize::from(ref_words[i - 1] != hyp_words[j - 1]);
            d[i][j] = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + cost);
        }
    }
    d[ref_words.len()][hyp_words.len()] as f64 / ref_words.len().max(1) as f64
}

/// Fuzzy match: apakah >= `threshold` (40%) kata dari golden task muncul di predicted task.
pub fn task_match(golden_task: &str, predicted_task: &str, threshold: f64) -> bool {
    let g_words: HashSet<String> = golden_task.to_lowercase().split_whitespace().map(str::to_string).collect();
    if g_words.is_empty() {
        return true;
    }
    let p_words: HashSet<String> = predicted_task.to_lowercase().split_whitespace().map(str::to_string).collect();
    let overlap = g_words.intersection(&p_words).count() as f64 / g_words.len() as f64;
    overlap >= threshold
}

pub fn compute_action_item_f1(golden: &[EvalActionItem], predicted: &[EvalActionItem]) -> f64 {
    if golden.is_empty() {
        return if predicted.is_empty() { 1.0 } else { 0.0 };
    }
    let mut tp = 0usize;
    for g in golden {
        if predicted.iter().any(|p| task_match(&g.task, &p.task, 0.4)) {
            tp += 1;
        }
    }
    let precision = if predicted.is_empty() { 0.0 } else { tp as f64 / predicted.len() as f64 };
    let recall = tp as f64 / golden.len() as f64;
    if precision + recall > 0.0 {
        2.0 * precision * recall / (precision + recall)
    } else {
        0.0
    }
}

/// Muat `.env` sederhana (hanya mengisi variabel yang belum ada di environment proses).
pub fn load_dotenv_if_present(path: &Path) {
    let Ok(content) = std::fs::read_to_string(path) else { return };
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((k, v)) = trimmed.split_once('=') else { continue };
        let key = k.trim();
        if !key.is_empty() && std::env::var_os(key).is_none() {
            let val = v.trim().trim_matches('"').trim_matches('\'');
            std::env::set_var(key, val);
        }
    }
}

pub(crate) async fn with_eval_retry<T, F, Fut>(
    max_retries: u32,
    backoff: Duration,
    label: &str,
    mut op: F,
) -> Result<T, PipelineError>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T, PipelineError>>,
{
    let mut attempt = 0u32;
    loop {
        match op().await {
            Ok(v) => return Ok(v),
            Err(e) if is_permanent(&e.kind) || attempt >= max_retries => return Err(e),
            Err(e) => {
                attempt += 1;
                let shift = (attempt - 1).min(10);
                let wait = backoff.saturating_mul(1u32 << shift);
                tracing::warn!(
                    sample = %label,
                    attempt,
                    max_retries,
                    error = %e.message,
                    "percobaan eval gagal sementara; mencoba ulang"
                );
                eprintln!("  [retry {attempt}/{max_retries}] {label}: {}", e.message);
                if !wait.is_zero() {
                    tokio::time::sleep(wait).await;
                }
            }
        }
    }
}

pub async fn run_evaluation(llm: &LlmRunner, golden_dir: &Path, results_file: &Path) -> Result<EvalReport> {
    let max_retries = Env { defaults: DEFAULTS }.parse::<u32>("PIPELINE_MAX_RETRIES").unwrap_or(3);
    let eval_backoff = Duration::from_secs(2);
    println!("Menggunakan Gemini STT untuk evaluasi.\n");

    let mut dirs: Vec<PathBuf> = std::fs::read_dir(golden_dir)
        .with_context(|| format!("membaca direktori golden dataset {}", golden_dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();

    let mut samples = Vec::new();
    for sample_dir in dirs {
        let Some(name) = sample_dir.file_name().and_then(|n| n.to_str()).map(str::to_string) else { continue };
        if name.starts_with('.') || name == "sample_01" {
            continue;
        }
        let audio_file = sample_dir.join("audio.wav");
        let golden_transcript = std::fs::read_to_string(sample_dir.join("transcript.txt"))
            .with_context(|| format!("{name}/transcript.txt"))?
            .trim()
            .to_string();
        let golden_actions: Vec<EvalActionItem> = serde_json::from_str(
            &std::fs::read_to_string(sample_dir.join("action_items.json"))
                .with_context(|| format!("{name}/action_items.json"))?,
        )?;
        let participants_file = sample_dir.join("participants.json");
        let participant_names: Vec<String> = if participants_file.exists() {
            serde_json::from_str(&std::fs::read_to_string(&participants_file)?)?
        } else {
            Vec::new()
        };

        println!("  Transkripsi {name}...");
        let segs_val = with_eval_retry(max_retries, eval_backoff, &format!("{name}/transcribe"), || {
            transcribe_with_llm(llm, &audio_file)
        })
        .await
        .map_err(|e| anyhow!("{name} transcribe gagal: {}", e.message))?;
        let segs = segs_val.as_array().cloned().unwrap_or_default();

        let hypothesis = segs
            .iter()
            .map(|s| s["text"].as_str().unwrap_or_default())
            .collect::<Vec<_>>()
            .join(" ");
        let wer = compute_wer(&golden_transcript, &hypothesis);

        let transcript_text = segs
            .iter()
            .map(|s| format!("{}: {}", s["speaker"].as_str().unwrap_or_default(), s["text"].as_str().unwrap_or_default()))
            .collect::<Vec<_>>()
            .join("\n");
        let predicted_raw = with_eval_retry(max_retries, eval_backoff, &format!("{name}/extract_action_items"), || {
            extract_action_items_with_llm(llm, &transcript_text, &participant_names)
        })
        .await
        .map_err(|e| anyhow!("{name} extract_action_items gagal: {}", e.message))?;
        let predicted_dump: Vec<EvalActionItem> = predicted_raw
            .into_iter()
            .map(|a| EvalActionItem {
                task: a.task,
                assignee_name: a.assignee_name,
                due_date_text: a.due_date_text,
            })
            .collect();
        let f1 = compute_action_item_f1(&golden_actions, &predicted_dump);

        samples.push(SampleEvalResult {
            sample: name.clone(),
            wer: round4(wer),
            action_item_f1: round4(f1),
            golden_action_items: golden_actions,
            predicted_action_items: predicted_dump,
        });
        println!("{name}: WER={:.2}%, F1={f1:.4}", wer * 100.0);
    }

    let avg_wer = if samples.is_empty() {
        0.0
    } else {
        samples.iter().map(|r| r.wer).sum::<f64>() / samples.len() as f64
    };
    let avg_f1 = if samples.is_empty() {
        0.0
    } else {
        samples.iter().map(|r| r.action_item_f1).sum::<f64>() / samples.len() as f64
    };
    println!("\nAverage WER: {:.2}% (target < 20%)", avg_wer * 100.0);
    println!("Average F1:  {avg_f1:.4} (target >= 0.6)");

    let report = EvalReport { samples, avg_wer, avg_f1 };
    if let Some(parent) = results_file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(results_file, serde_json::to_string_pretty(&report)?)?;
    Ok(report)
}

pub async fn run_cli() -> Result<()> {
    for candidate in [Path::new(".env"), Path::new("../.env")] {
        load_dotenv_if_present(candidate);
    }
    const ENV: Env = Env { defaults: DEFAULTS };
    let api_key = ENV.required("GEMINI_API_KEY")?;
    if api_key.is_empty() {
        return Err(anyhow!("GEMINI_API_KEY belum diisi di .env / environment"));
    }
    let model = ENV.required("GEMINI_MODEL")?;
    let base_url = ENV.required("GEMINI_BASE_URL")?;
    let upload_retries = ENV.parse::<u32>("GEMINI_UPLOAD_STATUS_RETRIES")?.max(1);
    let prompts_dir = std::env::var("PROMPTS_DIR").unwrap_or_else(|_| "prompts".into());
    let golden_dir = PathBuf::from(std::env::var("EVAL_GOLDEN_DIR").unwrap_or_else(|_| "evaluation/golden_dataset".into()));
    let results_file = PathBuf::from(std::env::var("EVAL_RESULTS_FILE").unwrap_or_else(|_| "evaluation/results.json".into()));

    let cleanup = TaskTracker::new();
    let llm = LlmRunner {
        gemini: Gemini::new(&base_url, &api_key, &model, upload_retries),
        prompts: Prompts::load(&prompts_dir)?,
        gemini_api_key: api_key,
        file_processing_timeout: Duration::from_secs(ENV.parse("GEMINI_FILE_PROCESSING_TIMEOUT_SECONDS")?),
        file_poll_interval: Duration::from_secs(ENV.parse::<u64>("GEMINI_FILE_POLL_INTERVAL_SECONDS")?.max(1)),
        transcribe_timeout: Duration::from_secs(ENV.parse("LLM_TRANSCRIBE_TIMEOUT_SECONDS")?),
        extract_timeout: Duration::from_secs(ENV.parse("LLM_EXTRACT_TIMEOUT_SECONDS")?),
        cleanup: cleanup.clone(),
    };
    let res = run_evaluation(&llm, &golden_dir, &results_file).await;
    cleanup.close();
    cleanup.wait().await;
    res.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::errors::ErrorKind;
    use serde_json::json;

    #[test]
    fn wer_exact_and_substitutions() {
        assert_eq!(compute_wer("Selamat pagi semua", "selamat   pagi semua"), 0.0);
        // 1 substitusi dari 4 kata = 0.25
        assert_eq!(compute_wer("satu dua tiga empat", "satu lima tiga empat"), 0.25);
        // hipotesis kosong pada 3 kata = 1.0
        assert_eq!(compute_wer("a b c", ""), 1.0);
    }

    #[test]
    fn task_match_and_action_item_f1_match_evaluate_py() {
        let item = |t: &str| EvalActionItem { task: t.into(), assignee_name: None, due_date_text: json!(null) };
        assert!(task_match(
            "buat laporan tertulis soal vendor alternatif",
            "Membuat laporan tertulis mengenai vendor logistik alternatif",
            0.4
        ));
        assert!(!task_match("kirim dokumen pajak tahunan", "jadwalkan rapat mingguan tim", 0.4));

        assert_eq!(compute_action_item_f1(&[], &[]), 1.0);
        assert_eq!(compute_action_item_f1(&[], &[item("ekstra")]), 0.0);

        let golden = vec![
            item("buat laporan tertulis soal vendor alternatif"),
            item("revisi anggaran logistik dengan buffer tambahan 10%"),
            item("kirimkan daftar vendor baru"),
        ];
        let pred = vec![
            item("Membuat laporan tertulis mengenai vendor logistik alternatif"),
            item("revisi anggaran logistik dengan buffer 10%"),
        ];
        // tp=2, precision=2/2=1.0, recall=2/3 -> F1 = 2*(2/3)/(5/3) = 0.8
        assert!((compute_action_item_f1(&golden, &pred) - 0.8).abs() < 1e-9);
    }

    #[tokio::test]
    async fn with_eval_retry_retries_transient_errors_and_bad_output() {
        let mut attempts = 0u32;
        let out = with_eval_retry(3, Duration::ZERO, "sample_test", || {
            attempts += 1;
            async move {
                match attempts {
                    1 => Err(PipelineError::new(ErrorKind::ProviderFailed, "503")),
                    2 => Err(PipelineError::new(ErrorKind::BadOutput, "trailing characters")),
                    _ => Ok("ok"),
                }
            }
        })
        .await
        .expect("harus berhasil setelah retry");
        assert_eq!(out, "ok");
        assert_eq!(attempts, 3);
    }

    #[tokio::test]
    async fn with_eval_retry_stops_immediately_on_permanent_error() {
        let mut attempts = 0u32;
        let err = with_eval_retry(3, Duration::ZERO, "sample_perm", || {
            attempts += 1;
            async move { Err::<(), _>(PipelineError::new(ErrorKind::ProviderRejected { status: 400 }, "bad req")) }
        })
        .await
        .unwrap_err();
        assert_eq!(err.kind, ErrorKind::ProviderRejected { status: 400 });
        assert_eq!(attempts, 1);
    }

    #[tokio::test]
    async fn with_eval_retry_stops_after_max_retries() {
        let mut attempts = 0u32;
        let err = with_eval_retry(2, Duration::ZERO, "sample_exhaust", || {
            attempts += 1;
            async move { Err::<(), _>(PipelineError::new(ErrorKind::RateLimited, "429")) }
        })
        .await
        .unwrap_err();
        assert_eq!(err.kind, ErrorKind::RateLimited);
        assert_eq!(attempts, 3);
    }
}
