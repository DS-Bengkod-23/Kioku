//! Crate utama HTTP REST API Kioku (`kioku-api`).

pub mod client_ip;
pub mod config;
pub mod cors;
pub mod docs;
pub mod fastapi;
pub mod handlers;
pub mod http;
pub mod infra;
pub mod pdf;
pub mod routes;
pub mod security;
pub mod state;

pub use config::ApiConfig;
pub use handlers::handle;
pub use routes::{allowed_methods, match_route, Matched};
pub use state::ApiState;
