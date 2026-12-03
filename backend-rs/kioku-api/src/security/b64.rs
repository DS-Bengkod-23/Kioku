//! `base64.urlsafe_b64decode` Python (binascii `a2b_base64`, mode tidak ketat) dengan padding
//! otomatis seperti python-jose `base64url_decode` dan google-auth `padded_urlsafe_b64decode`.
//! Karakter di luar alfabet dilewati, padding berlebih diabaikan — token yang "agak rusak" bisa
//! tetap diterima Python, dan harus diterima di sini juga.

fn sextet(c: u8) -> Option<u8> {
    match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    }
}

/// `None` = `binascii.Error` (ValueError) di Python.
pub fn padded_urlsafe_b64decode(seg: &[u8]) -> Option<Vec<u8>> {
    let mut input = seg.to_vec();
    let rem = input.len() % 4;
    if rem > 0 {
        input.extend(std::iter::repeat(b'=').take(4 - rem));
    }
    let mut out = Vec::with_capacity(input.len() / 4 * 3);
    let (mut quad_pos, mut leftchar, mut pads) = (0u8, 0u8, 0u8);
    for &ch in &input {
        if ch == b'=' {
            if quad_pos >= 2 {
                pads += 1;
                if quad_pos + pads >= 4 {
                    return Some(out);
                }
            }
            continue;
        }
        let Some(v) = sextet(ch) else { continue };
        pads = 0;
        match quad_pos {
            0 => {
                quad_pos = 1;
                leftchar = v;
            }
            1 => {
                quad_pos = 2;
                out.push((leftchar << 2) | (v >> 4));
                leftchar = v & 0x0F;
            }
            2 => {
                quad_pos = 3;
                out.push((leftchar << 4) | (v >> 2));
                leftchar = v & 0x03;
            }
            _ => {
                quad_pos = 0;
                out.push((leftchar << 6) | v);
                leftchar = 0;
            }
        }
    }
    (quad_pos == 0).then_some(out)
}

pub fn urlsafe_b64encode_nopad(data: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(data)
}
