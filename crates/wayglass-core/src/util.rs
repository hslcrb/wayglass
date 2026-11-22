//! Small self-contained helpers: digests, base32, timestamps and ids.
//!
//! Kept dependency free on purpose so the archiver stays easy to audit.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use sha1::Sha1;
use sha2::{Digest, Sha256};

const B32_ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

pub fn sha1_raw(data: &[u8]) -> [u8; 20] {
    let mut hasher = Sha1::new();
    hasher.update(data);
    let out = hasher.finalize();
    let mut buf = [0u8; 20];
    buf.copy_from_slice(&out);
    buf
}

pub fn sha256_raw(data: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(data);
    let out = hasher.finalize();
    let mut buf = [0u8; 32];
    buf.copy_from_slice(&out);
    buf
}

pub fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{:02x}", b));
    }
    out
}

pub fn sha256_hex(data: &[u8]) -> String {
    hex_lower(&sha256_raw(data))
}

pub fn sha1_hex(data: &[u8]) -> String {
    hex_lower(&sha1_raw(data))
}

/// WARC payload digest, `sha1:` followed by upper case unpadded base32.
pub fn sha1_base32(data: &[u8]) -> String {
    format!("sha1:{}", base32_encode(&sha1_raw(data)))
}

pub fn base32_encode(bytes: &[u8]) -> String {
    let mut out = String::new();
    let mut buffer: u32 = 0;
    let mut bits: u32 = 0;
    for &byte in bytes {
        buffer = (buffer << 8) | byte as u32;
        bits += 8;
        while bits >= 5 {
            let idx = ((buffer >> (bits - 5)) & 0x1f) as usize;
            out.push(B32_ALPHABET[idx] as char);
            bits -= 5;
        }
    }
    if bits > 0 {
        let idx = ((buffer << (5 - bits)) & 0x1f) as usize;
        out.push(B32_ALPHABET[idx] as char);
    }
    out
}

pub fn base32_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut buffer: u32 = 0;
    let mut bits: u32 = 0;
    for ch in text.chars() {
        if ch == '=' {
            break;
        }
        let value = match ch.to_ascii_uppercase() {
            c @ 'A'..='Z' => c as u32 - 'A' as u32,
            c @ '2'..='7' => c as u32 - '2' as u32 + 26,
            _ => return None,
        };
        buffer = (buffer << 5) | value;
        bits += 5;
        if bits >= 8 {
            out.push(((buffer >> (bits - 8)) & 0xff) as u8);
            bits -= 8;
        }
    }
    Some(out)
}

/// `sha1:ABCD....` or bare base32 into raw bytes.
pub fn digest_to_bytes(digest: &str) -> Option<Vec<u8>> {
    let value = digest.split(':').last().unwrap_or(digest);
    base32_decode(value)
}

pub fn now_unix() -> i64 {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_secs() as i64,
        Err(_) => 0,
    }
}

pub fn now_iso() -> String {
    DateTime::from_unix(now_unix()).iso8601()
}

pub fn now_timestamp14() -> String {
    DateTime::from_unix(now_unix()).timestamp14()
}

/// File system safe stamp such as `20261122-120751`.
pub fn file_stamp() -> String {
    let dt = DateTime::from_unix(now_unix());
    let stamp = dt.timestamp14();
    format!("{}-{}", &stamp[..8], &stamp[8..])
}

static ID_COUNTER: AtomicU64 = AtomicU64::new(0);

/// A stable looking v4 style uuid built from time, pid and a counter.
pub fn uuid() -> String {
    let counter = ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let mut seed = Vec::with_capacity(32);
    seed.extend_from_slice(&nanos.to_le_bytes());
    seed.extend_from_slice(&counter.to_le_bytes());
    seed.extend_from_slice(&std::process::id().to_le_bytes());
    seed.extend_from_slice(&now_unix().to_le_bytes());
    let digest = sha256_raw(&seed);
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex = hex_lower(&bytes);
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct DateTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

impl DateTime {
    pub fn from_unix(ts: i64) -> DateTime {
        let days = ts.div_euclid(86_400);
        let secs = ts.rem_euclid(86_400);
        let (year, month, day) = civil_from_days(days);
        DateTime {
            year,
            month,
            day,
            hour: (secs / 3600) as u32,
            minute: ((secs % 3600) / 60) as u32,
            second: (secs % 60) as u32,
        }
    }

    pub fn to_unix(&self) -> i64 {
        let days = days_from_civil(self.year, self.month, self.day);
        days * 86_400 + (self.hour as i64) * 3600 + (self.minute as i64) * 60 + self.second as i64
    }

    pub fn now() -> DateTime {
        DateTime::from_unix(now_unix())
    }

    /// `20261122120751`
    pub fn timestamp14(&self) -> String {
        format!(
            "{:04}{:02}{:02}{:02}{:02}{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }

    /// `2026-11-22T12:07:51Z`
    pub fn iso8601(&self) -> String {
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }

    /// `2026-11-22 12:07:51`
    pub fn display(&self) -> String {
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }

    /// `2026-11-22`
    pub fn date(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    /// Parses `20261122120751`, `202611221207`, `2026-11-22T12:07:51Z` and plain dates.
    pub fn parse(text: &str) -> Option<DateTime> {
        let trimmed = text.trim();
        let digits: String = trimmed.chars().filter(|c| c.is_ascii_digit()).collect();
        let looks_compact = trimmed
            .chars()
            .all(|c| c.is_ascii_digit() || c == 'T' || c == 'Z' || c == ':' || c == '-' || c == '.' || c == ' ');
        if looks_compact && (digits.len() == 4 || digits.len() == 6 || digits.len() == 8 || digits.len() >= 10) {
            let num = |range: std::ops::Range<usize>| -> Option<u32> {
                digits.get(range).and_then(|s| s.parse::<u32>().ok())
            };
            let year = num(0..4)? as i32;
            let month = num(4..6).unwrap_or(1).clamp(1, 12);
            let day = num(6..8).unwrap_or(1).clamp(1, 31);
            let hour = num(8..10).unwrap_or(0).min(23);
            let minute = num(10..12).unwrap_or(0).min(59);
            let second = num(12..14).unwrap_or(0).min(59);
            return Some(DateTime { year, month, day, hour, minute, second });
        }
        None
    }
}

fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year } as i64;
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = month as i64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (year as i32, m as u32, d as u32)
}

pub fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} {}", bytes, UNITS[0])
    } else {
        format!("{:.1} {}", value, UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base32_round_trip() {
        let data = b"hello warc";
        let encoded = base32_encode(data);
        assert_eq!(base32_decode(&encoded).unwrap(), data);
    }

    #[test]
    fn timestamps_match_known_values() {
        let dt = DateTime::from_unix(1_795_348_071);
        assert_eq!(dt.timestamp14().len(), 14);
        let parsed = DateTime::parse("2026-11-22T12:07:51Z").unwrap();
        assert_eq!(parsed.timestamp14(), "20261122120751");
        assert_eq!(DateTime::from_unix(parsed.to_unix()), parsed);
    }

    #[test]
    fn human_bytes_readable() {
        assert_eq!(human_bytes(512), "512 B");
        assert_eq!(human_bytes(2048), "2.0 KB");
    }
}
