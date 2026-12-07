//! CLI evaluasi kualitas pipeline ML Kioku (`kioku-eval`).

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_env("RUST_LOG").unwrap_or_else(|_| "warn".into()))
        .init();
    kioku_pipeline::eval::run_cli().await
}
