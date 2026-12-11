//! Pool Postgres & migrasi skema `sqlx`.

use anyhow::Context;
use sqlx::postgres::{PgPool, PgPoolOptions};

pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("../migrations");

pub fn pool(database_url: &str, max_connections: u32) -> anyhow::Result<PgPool> {
    Ok(PgPoolOptions::new().max_connections(max_connections).connect_lazy(database_url)?)
}

/// Jalankan seluruh migrasi di `migrations/`. Error sengaja dikembalikan ke pemanggil
/// supaya container berhenti jika skema gagal diterapkan.
pub async fn migrate(pool: &PgPool) -> anyhow::Result<()> {
    MIGRATOR.run(pool).await.context("migrasi database gagal")
}
