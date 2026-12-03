//! Pool Postgres gateway. `connect_lazy`: koneksi baru dibuka saat request pertama, jadi gateway
//! tetap bisa start (dan meneruskan rute lain ke FastAPI) walau Postgres belum siap.

use sqlx::postgres::{PgPool, PgPoolOptions};

pub fn pool(database_url: &str, max_connections: u32) -> anyhow::Result<PgPool> {
    Ok(PgPoolOptions::new().max_connections(max_connections).connect_lazy(database_url)?)
}
