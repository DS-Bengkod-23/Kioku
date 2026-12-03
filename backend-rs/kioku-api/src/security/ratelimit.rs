//! Rate limit gaya slowapi 0.1.9 + `limits` (strategi fixed-window, penyimpanan memori):
//! hitungan per (endpoint, IP) dalam jendela 60 detik yang dimulai pada hit pertama; hit ditolak
//! tetap menambah hitungan (jendela tidak diperpanjang).

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const WINDOW: Duration = Duration::from_secs(60);
/// Entri kedaluwarsa dibersihkan saat map sebesar ini, supaya memori tidak tumbuh tanpa batas
/// karena banyak IP berbeda.
const SWEEP_AT: usize = 10_000;

pub struct FixedWindow {
    per_minute: u32,
    hits: Mutex<HashMap<(&'static str, IpAddr), (u32, Instant)>>,
}

impl FixedWindow {
    pub fn new(per_minute: u32) -> Self {
        FixedWindow { per_minute, hits: Mutex::new(HashMap::new()) }
    }

    /// `true` = boleh lanjut, `false` = 429.
    pub fn hit(&self, endpoint: &'static str, ip: IpAddr, now: Instant) -> bool {
        let mut hits = self.hits.lock().unwrap();
        if hits.len() >= SWEEP_AT {
            hits.retain(|_, (_, expires)| *expires > now);
        }
        let entry = hits.entry((endpoint, ip)).or_insert((0, now + WINDOW));
        if entry.1 <= now {
            *entry = (0, now + WINDOW);
        }
        entry.0 += 1;
        entry.0 <= self.per_minute
    }

    /// `str(RateLimitItemPerMinute(n))` dari pustaka `limits`.
    pub fn limit_text(&self) -> String {
        format!("{} per 1 minute", self.per_minute)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_window_allows_10_then_blocks() {
        let rl = FixedWindow::new(10);
        let ip: IpAddr = "192.0.2.1".parse().unwrap();
        let t0 = Instant::now();
        let got: Vec<bool> = (0..11).map(|i| rl.hit("login", ip, t0 + Duration::from_secs(i))).collect();
        assert_eq!(got, [vec![true; 10], vec![false]].concat());
        // hit ditolak tetap dihitung, jendela tidak bergeser: tetap ditolak sampai 60 dtk dari hit pertama
        assert!(!rl.hit("login", ip, t0 + Duration::from_secs(59)));
        assert!(rl.hit("login", ip, t0 + Duration::from_secs(60)));
    }

    #[test]
    fn endpoints_and_ips_are_counted_separately() {
        let rl = FixedWindow::new(1);
        let t0 = Instant::now();
        let a: IpAddr = "192.0.2.1".parse().unwrap();
        let b: IpAddr = "192.0.2.2".parse().unwrap();
        assert!(rl.hit("login", a, t0));
        assert!(rl.hit("register", a, t0));
        assert!(rl.hit("login", b, t0));
        assert!(!rl.hit("login", a, t0));
    }

    #[test]
    fn limit_text_matches_limits_library() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../parity/oracle/oracle.json");
        let o: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(FixedWindow::new(10).limit_text(), o["limits_text"].as_str().unwrap());
    }
}
