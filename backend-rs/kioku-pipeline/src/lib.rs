//! Crate `kioku-pipeline`: worker pemroses rekaman, finalize/sweep rekam langsung,
//! pengingat action item harian, dan evaluasi kualitas ML (`kioku-eval`).

pub mod config;
pub mod db;
pub mod duration;
pub mod errors;
pub mod eval;
pub mod gemini;
pub mod guards;
pub mod pipeline;
pub mod recordings;
pub mod reminders;
pub mod storage;
