//! Small platform-neutral helpers.

use std::net::{IpAddr, SocketAddr};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use uuid::Uuid;

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn fingerprint_der(der: &[u8]) -> String {
    let digest = Sha256::digest(der);
    hex::encode(digest)
}

pub fn display_fingerprint(fp: &str) -> String {
    let upper = fp.to_ascii_uppercase();
    upper
        .as_bytes()
        .chunks(4)
        .map(|chunk| String::from_utf8_lossy(chunk).to_string())
        .collect::<Vec<_>>()
        .join(":")
}

pub fn random_token() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

pub fn constant_time_eq(a: &str, b: &str) -> bool {
    a.as_bytes().ct_eq(b.as_bytes()).into()
}

pub fn normalize_alias(input: &str) -> String {
    let trimmed: String = input.chars().filter(|c| !c.is_control()).take(48).collect();
    let trimmed = trimmed.trim();
    if trimmed.is_empty() {
        "未命名设备".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Make one path component safe on Windows, macOS and Linux. The receiver never
/// trusts the path sent by a peer, so this is the only place names are accepted.
pub fn sanitize_component(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '/' | '\\' | '<' | '>' | ':' | '"' | '|' | '?' | '*' => out.push('_'),
            c if c.is_control() => out.push('_'),
            c => out.push(c),
        }
    }
    let mut out = out.trim_matches([' ', '.']).to_string();
    if out.is_empty() {
        out = "unnamed".to_string();
    }

    let stem_upper = out
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    let reserved = matches!(
        stem_upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );
    if reserved {
        out.insert(0, '_');
    }

    // Keep well below common 255-byte filesystem limits. Count both characters
    // and UTF-8 bytes because CJK/emoji names are much wider than Latin ones.
    if out.chars().count() > 120 || out.len() > 180 {
        let mut truncated = String::new();
        for (count, ch) in out.chars().enumerate() {
            if count >= 120 || truncated.len() + ch.len_utf8() > 180 {
                break;
            }
            truncated.push(ch);
        }
        out = truncated.trim_end_matches([' ', '.']).to_string();
        if out.is_empty() {
            out = "unnamed".to_string();
        }
    }
    out
}

/// Validate and sanitize a peer supplied relative path. Absolute paths, drive
/// letters and any `..` component are rejected outright.
pub fn sanitize_relative_path(raw: &str) -> Option<String> {
    let normalized = raw.replace('\\', "/");
    if normalized.len() > crate::model::MAX_RELATIVE_PATH {
        return None;
    }
    if normalized.starts_with('/') {
        return None;
    }
    // Reject Windows drive/UNC-ish prefixes even though the rest is sanitized.
    let bytes = normalized.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' {
        return None;
    }

    let mut parts = Vec::new();
    for part in normalized.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return None;
        }
        parts.push(sanitize_component(part));
        if parts.len() > 64 {
            return None;
        }
    }
    if parts.is_empty() {
        return None;
    }
    Some(parts.join("/"))
}

/// Split `host`, `host:port`, `[v6]:port` or a URL-ish `https://host:port`.
pub fn parse_target(input: &str, default_port: u16) -> Option<(String, u16)> {
    let mut value = input.trim();
    if value.is_empty() {
        return None;
    }
    for prefix in ["https://", "http://"] {
        if let Some(stripped) = value.strip_prefix(prefix) {
            value = stripped;
            break;
        }
    }
    let value = value.split('/').next().unwrap_or(value);
    if value.is_empty() {
        return None;
    }

    if let Ok(sock) = value.parse::<SocketAddr>() {
        return Some((sock.ip().to_string(), sock.port()));
    }

    if value.starts_with('[') {
        let end = value.find(']')?;
        let host = &value[1..end];
        let rest = &value[end + 1..];
        let port = rest.strip_prefix(':').unwrap_or("");
        let port = if port.is_empty() {
            default_port
        } else {
            port.parse().ok()?
        };
        return Some((host.to_string(), port));
    }

    if value.matches(':').count() == 1 {
        if let Some((host, port)) = value.rsplit_once(':') {
            if !host.is_empty() {
                if let Ok(port) = port.parse::<u16>() {
                    return Some((host.to_string(), port));
                }
            }
        }
    }

    Some((value.to_string(), default_port))
}

pub fn format_address(ip: &IpAddr, port: u16) -> String {
    match ip {
        IpAddr::V4(_) => format!("{ip}:{port}"),
        IpAddr::V6(_) => format!("[{ip}]:{port}"),
    }
}

pub fn authority(ip: &IpAddr, port: u16) -> String {
    match ip {
        IpAddr::V4(_) => format!("{ip}:{port}"),
        IpAddr::V6(_) => format!("[{ip}]:{port}"),
    }
}

pub fn human_bytes(n: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = n as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{n} B")
    } else if value >= 100.0 {
        format!("{value:.0} {}", UNITS[unit])
    } else if value >= 10.0 {
        format!("{value:.1} {}", UNITS[unit])
    } else {
        format!("{value:.2} {}", UNITS[unit])
    }
}

pub fn human_speed(bytes_per_sec: f64) -> String {
    format!("{}/s", human_bytes(bytes_per_sec.max(0.0) as u64))
}

pub fn unique_suffix_path(path: &Path, used: &mut std::collections::HashSet<String>) -> String {
    let rel = path.to_string_lossy().replace('\\', "/");
    if used.insert(rel.clone()) {
        return rel;
    }
    for n in 1..10_000 {
        let candidate = format!("{rel} ({n})");
        if used.insert(candidate.clone()) {
            return candidate;
        }
    }
    format!("{rel} ({})", Uuid::new_v4().simple())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_path_components() {
        assert_eq!(sanitize_component("a/b\\c:d"), "a_b_c_d");
        assert_eq!(sanitize_component("  ...  "), "unnamed");
        assert_eq!(sanitize_component("CON.txt"), "_CON.txt");
        assert_eq!(sanitize_component("normal.txt"), "normal.txt");
    }

    #[test]
    fn rejects_traversal() {
        assert!(sanitize_relative_path("../../etc/passwd").is_none());
        assert!(sanitize_relative_path("/etc/passwd").is_none());
        assert!(sanitize_relative_path("C:\\Windows\\win.ini").is_none());
        assert_eq!(
            sanitize_relative_path("photos/2026/a.jpg").as_deref(),
            Some("photos/2026/a.jpg")
        );
    }

    #[test]
    fn parses_targets() {
        assert_eq!(
            parse_target("192.168.1.5", 53317),
            Some(("192.168.1.5".into(), 53317))
        );
        assert_eq!(
            parse_target("192.168.1.5:9000", 53317),
            Some(("192.168.1.5".into(), 9000))
        );
        assert_eq!(
            parse_target("[::1]:9000", 53317),
            Some(("::1".into(), 9000))
        );
        assert_eq!(
            parse_target("https://host.local:1234/path", 53317),
            Some(("host.local".into(), 1234))
        );
    }
}
