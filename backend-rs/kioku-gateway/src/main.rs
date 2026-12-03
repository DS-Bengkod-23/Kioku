use anyhow::Result;
use kioku_gateway::config::Config;

fn main() -> Result<()> {
    let cfg = Config::from_env()?;
    println!("GATEWAY_RUST_ROUTES={:?} upstream={}", cfg.rust_routes, cfg.upstream_url);
    Ok(())
}
