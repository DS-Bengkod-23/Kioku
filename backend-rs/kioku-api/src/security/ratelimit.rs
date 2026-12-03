//! Rate limit gaya slowapi 0.1.9 + `limits` (strategi fixed-window, penyimpanan memori):
//! hitungan per (endpoint, IP) dalam jendela 60 detik yang dimulai pada hit pertama; hit ditolak
//! tetap menambah hitungan (jendela tidak diperpanjang).

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Panjang jendela "per menit" (bagian dari aturan `N/minute`, bukan setting).
const WINDOW: Duration = Duration::from_secs(60);

#[derive(Default)]
struct State {
    hits: HashMap<(&'static str, IpAddr), (u32, Instant)>,
    /// Entri kedaluwarsa dibuang paling sering sekali per jendela: memori dibatasi jumlah
    /// IP yang aktif dalam satu menit, dan tidak ada pemindaian penuh di setiap request.
    next_sweep: Option<Instant>,
}

pub struct FixedWindow {
    per_minute: u32,
    hits: Mutex<State>,
}

impl FixedWindow {
    pub fn new(per_minute: u32) -> Self {
        FixedWindow { per_minute, hits: Mutex::new(State::default()) }
    }

    /// `true` = boleh lanjut, `false` = 429.
    pub fn hit(&self, endpoint: &'static str, ip: IpAddr, now: Instant) -> bool {
        let mut state = self.hits.lock().unwrap();
        match state.next_sweep {
            Some(at) if now >= at => {
                state.hits.retain(|_, (_, expires)| *expires > now);
                state.next_sweep = Some(now + WINDOW);
            }
            None => state.next_sweep = Some(now + WINDOW),
            _ => {}
        }
        let entry = state.hits.entry((endpoint, ip)).or_insert((0, now + WINDOW));
        if entry.1 <= now {
            *entry = (0, now + WINDOW);
        }
        entry.0 += 1;
        entry.0 <= self.per_minute
    }

    #[cfg(test)]
    fn entries(&self) -> usize {
        self.hits.lock().unwrap().hits.len()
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
    fn expired_entries_are_swept_once_per_window() {
        let rl = FixedWindow::new(10);
        let t0 = Instant::now();
        for i in 0..3u8 {
            rl.hit("login", IpAddr::from([192, 0, 2, i]), t0);
        }
        rl.hit("login", IpAddr::from([192, 0, 2, 9]), t0 + Duration::from_secs(30));
        assert_eq!(rl.entries(), 4, "belum ada yang kedaluwarsa");
        rl.hit("login", IpAddr::from([192, 0, 2, 10]), t0 + Duration::from_secs(61));
        assert_eq!(rl.entries(), 2, "tiga entri dari t0 sudah lewat jendelanya");
    }

    #[test]
    fn limit_text_matches_limits_library() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../parity/oracle/oracle.json");
        let o: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(FixedWindow::new(10).limit_text(), o["limits_text"].as_str().unwrap());
    }
}
