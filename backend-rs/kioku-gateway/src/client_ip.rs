//! Menentukan IP dan skema (http/https) klien asli yang diteruskan ke FastAPI lewat
//! `X-Forwarded-For` / `X-Forwarded-Proto`.
//!
//! FastAPI (uvicorn, `FORWARDED_ALLOW_IPS=*`) percaya penuh pada header itu dan rate
//! limit-nya (slowapi) memakai IP hasilnya. Karena itu gateway tidak boleh meneruskan
//! header buatan klien begitu saja: header hanya dipercaya kalau datang dari proxy
//! yang terdaftar di `GATEWAY_TRUSTED_PROXIES` (mis. Caddy di VPS).

use http::HeaderMap;
use ipnet::IpNet;
use std::net::IpAddr;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientInfo {
    pub ip: IpAddr,
    /// "http" atau "https".
    pub proto: String,
}

/// `::ffff:a.b.c.d` (IPv4 lewat socket IPv6) → `a.b.c.d`, supaya cocok dengan CIDR IPv4.
pub fn normalize(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(ip),
        v4 => v4,
    }
}

pub fn is_trusted(ip: IpAddr, trusted: &[IpNet]) -> bool {
    let ip = normalize(ip);
    trusted.iter().any(|net| net.contains(&ip))
}

/// Semua alamat di `X-Forwarded-For` (beberapa baris header digabung, urut kiri→kanan).
/// `None` kalau header tidak ada, kosong, atau ada satu saja entri yang bukan IP.
pub fn forwarded_for(headers: &HeaderMap) -> Option<Vec<IpAddr>> {
    let mut hops = Vec::new();
    for value in headers.get_all("x-forwarded-for") {
        for part in value.to_str().ok()?.split(',') {
            hops.push(normalize(part.trim().parse::<IpAddr>().ok()?));
        }
    }
    (!hops.is_empty()).then_some(hops)
}

/// `X-Forwarded-Proto` kalau nilainya persis `http` atau `https`.
pub fn forwarded_proto(headers: &HeaderMap) -> Option<String> {
    let v = headers.get("x-forwarded-proto")?.to_str().ok()?.trim().to_ascii_lowercase();
    matches!(v.as_str(), "http" | "https").then_some(v)
}

pub fn resolve_client(peer: IpAddr, headers: &HeaderMap, trusted: &[IpNet]) -> ClientInfo {
    let peer = normalize(peer);
    if !is_trusted(peer, trusted) {
        // Klien tersambung langsung: header buatannya tidak dipercaya.
        return ClientInfo { ip: peer, proto: "http".into() };
    }
    // Tiap proxy menambah alamat di kanan; telusuri dari kanan dan berhenti di alamat
    // pertama yang bukan proxy tepercaya (alamat di kirinya bisa dipalsukan klien).
    let ip = match forwarded_for(headers) {
        Some(hops) => hops.iter().rev().copied().find(|h| !is_trusted(*h, trusted)).unwrap_or(hops[0]),
        None => peer,
    };
    ClientInfo { ip, proto: forwarded_proto(headers).unwrap_or_else(|| "http".into()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.append(http::HeaderName::from_bytes(k.as_bytes()).unwrap(), v.parse().unwrap());
        }
        h
    }

    fn nets(list: &[&str]) -> Vec<IpNet> {
        list.iter().map(|s| s.parse().unwrap()).collect()
    }

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn untrusted_peer_ignores_spoofed_header() {
        let h = headers(&[("x-forwarded-for", "1.2.3.4"), ("x-forwarded-proto", "https")]);
        let got = resolve_client(ip("203.0.113.9"), &h, &[]);
        assert_eq!(got, ClientInfo { ip: ip("203.0.113.9"), proto: "http".into() });
    }

    #[test]
    fn trusted_peer_takes_rightmost_untrusted() {
        let h = headers(&[("x-forwarded-for", "1.2.3.4, 198.51.100.7, 10.0.0.3")]);
        let got = resolve_client(ip("10.0.0.2"), &h, &nets(&["10.0.0.0/8"]));
        assert_eq!(got.ip, ip("198.51.100.7"));
    }

    #[test]
    fn all_trusted_takes_leftmost() {
        let h = headers(&[("x-forwarded-for", "10.0.0.7, 10.0.0.3")]);
        let got = resolve_client(ip("10.0.0.2"), &h, &nets(&["10.0.0.0/8"]));
        assert_eq!(got.ip, ip("10.0.0.7"));
    }

    #[test]
    fn garbage_xff_falls_back_to_peer() {
        let trusted = nets(&["10.0.0.0/8"]);
        for bad in ["bukan-ip", "", "1.2.3.4, bukan-ip"] {
            let got = resolve_client(ip("10.0.0.2"), &headers(&[("x-forwarded-for", bad)]), &trusted);
            assert_eq!(got.ip, ip("10.0.0.2"), "XFF {bad:?}");
        }
        assert_eq!(resolve_client(ip("10.0.0.2"), &HeaderMap::new(), &trusted).ip, ip("10.0.0.2"));
    }

    #[test]
    fn multiple_xff_headers_are_joined() {
        let h = headers(&[("x-forwarded-for", "198.51.100.7"), ("x-forwarded-for", "10.0.0.3")]);
        let got = resolve_client(ip("10.0.0.2"), &h, &nets(&["10.0.0.0/8"]));
        assert_eq!(got.ip, ip("198.51.100.7"));
    }

    #[test]
    fn proto_only_from_trusted_peer() {
        let h = headers(&[("x-forwarded-for", "198.51.100.7"), ("x-forwarded-proto", "https")]);
        assert_eq!(resolve_client(ip("10.0.0.2"), &h, &nets(&["10.0.0.0/8"])).proto, "https");
        assert_eq!(resolve_client(ip("203.0.113.9"), &h, &nets(&["10.0.0.0/8"])).proto, "http");
        let odd = headers(&[("x-forwarded-proto", "ftp")]);
        assert_eq!(resolve_client(ip("10.0.0.2"), &odd, &nets(&["10.0.0.0/8"])).proto, "http");
    }

    #[test]
    fn mapped_ipv6_peer_matches_ipv4_cidr() {
        let h = headers(&[("x-forwarded-for", "198.51.100.7")]);
        let got = resolve_client(ip("::ffff:10.0.0.2"), &h, &nets(&["10.0.0.0/8"]));
        assert_eq!(got.ip, ip("198.51.100.7"));
        let direct = resolve_client(ip("::ffff:203.0.113.9"), &HeaderMap::new(), &[]);
        assert_eq!(direct.ip, ip("203.0.113.9"));
    }
}
