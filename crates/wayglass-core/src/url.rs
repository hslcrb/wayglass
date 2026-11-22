//! Minimal URL handling: parsing, resolution against a base, SURT keys and
//! percent encoding for replay paths.

use crate::error::{Error, Result};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Url {
    pub scheme: String,
    pub host: String,
    pub port: Option<u16>,
    pub path: String,
    pub query: Option<String>,
}

impl Url {
    pub fn parse(input: &str) -> Result<Url> {
        let text = input.trim();
        if text.is_empty() {
            return Err(Error::Usage("empty url".into()));
        }
        let text = text.split('#').next().unwrap_or("").to_string();
        let (scheme, rest) = match text.find("://") {
            Some(idx) => (text[..idx].to_ascii_lowercase(), text[idx + 3..].to_string()),
            None => ("https".to_string(), text),
        };
        if !matches!(scheme.as_str(), "http" | "https") {
            return Err(Error::Usage(format!("unsupported url scheme `{}`", scheme)));
        }
        let (authority, rest) = match rest.find(['/', '?']) {
            Some(idx) => (rest[..idx].to_string(), rest[idx..].to_string()),
            None => (rest.clone(), String::new()),
        };
        let authority = authority.rsplit('@').next().unwrap_or("").to_string();
        if authority.is_empty() {
            return Err(Error::Usage(format!("url has no host: {}", input)));
        }
        let (host, port) = match authority.rsplit_once(':') {
            Some((h, p)) if p.chars().all(|c| c.is_ascii_digit()) && !p.is_empty() => {
                (h.to_string(), p.parse::<u16>().ok())
            }
            _ => (authority.clone(), None),
        };
        let (path, query) = match rest.find('?') {
            Some(idx) => (rest[..idx].to_string(), Some(rest[idx + 1..].to_string())),
            None => (rest, None),
        };
        let path = if path.is_empty() { "/".to_string() } else { path };
        Ok(Url {
            scheme,
            host: host.to_ascii_lowercase(),
            port,
            path: normalize_path(&path),
            query,
        })
    }

    pub fn origin(&self) -> String {
        match self.port {
            Some(port) => format!("{}://{}:{}", self.scheme, self.host, port),
            None => format!("{}://{}", self.scheme, self.host),
        }
    }

    /// Full url without a fragment.
    pub fn as_str(&self) -> String {
        match &self.query {
            Some(q) => format!("{}{}?{}", self.origin(), self.path, q),
            None => format!("{}{}", self.origin(), self.path),
        }
    }

    /// `key,reversed)/path?query` form used by the CDX index.
    pub fn surt(&self) -> String {
        let mut host = self
            .host
            .split('.')
            .rev()
            .collect::<Vec<_>>()
            .join(",");
        if let Some(port) = self.port {
            let default = (self.scheme == "http" && port == 80) || (self.scheme == "https" && port == 443);
            if !default {
                host = format!("{}:{}", host, port);
            }
        }
        match &self.query {
            Some(q) => format!("{}){}?{}", host, self.path, q),
            None => format!("{}){}", host, self.path),
        }
    }

    /// Resolves a possibly relative reference against this url.
    pub fn join(&self, href: &str) -> Option<String> {
        let href = href.trim();
        if href.is_empty() {
            return Some(self.as_str());
        }
        let lower = href.to_ascii_lowercase();
        if lower.starts_with("data:")
            || lower.starts_with("javascript:")
            || lower.starts_with("mailto:")
            || lower.starts_with("about:")
            || lower.starts_with("blob:")
            || lower.starts_with("tel:")
        {
            return None;
        }
        if let Some(idx) = href.find("://") {
            let scheme = href[..idx].to_ascii_lowercase();
            if scheme == "http" || scheme == "https" {
                return Url::parse(href).ok().map(|u| u.as_str());
            }
            return None;
        }
        if let Some(rest) = href.strip_prefix("//") {
            return Url::parse(&format!("{}://{}", self.scheme, rest))
                .ok()
                .map(|u| u.as_str());
        }
        if href.starts_with('#') {
            return Some(self.as_str());
        }
        if href.starts_with('?') {
            return Url::parse(&format!("{}{}{}", self.origin(), self.path, href))
                .ok()
                .map(|u| u.as_str());
        }
        if href.starts_with('/') {
            return Url::parse(&format!("{}{}", self.origin(), href))
                .ok()
                .map(|u| u.as_str());
        }
        let dir = match self.path.rfind('/') {
            Some(idx) => &self.path[..=idx],
            None => "/",
        };
        Url::parse(&format!("{}{}{}", self.origin(), dir, href))
            .ok()
            .map(|u| u.as_str())
    }
}

pub fn normalize_path(path: &str) -> String {
    let has_trailing = path.ends_with('/') || path.ends_with("/.") || path.ends_with("/..");
    let mut parts: Vec<&str> = Vec::new();
    for segment in path.split('/') {
        match segment {
            "" | "." => continue,
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    let mut out = String::from("/");
    out.push_str(&parts.join("/"));
    if has_trailing && !out.ends_with('/') {
        out.push('/');
    }
    out
}

/// Percent encodes a url so it can sit safely inside a replay path segment.
pub fn encode_url_path(url: &str) -> String {
    let mut out = String::with_capacity(url.len());
    for byte in url.bytes() {
        let keep = byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'~' | b':' | b'/' | b'?' | b'&' | b'=' | b'%' | b'+' | b',' | b';' | b'@' | b'!' | b'$' | b'\'' | b'(' | b')' | b'*'
            );
        if keep {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{:02X}", byte));
        }
    }
    out
}

pub fn decode_percent(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
            if let Ok(value) = u8::from_str_radix(hex, 16) {
                out.push(value);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

pub fn mime_for_extension(path: &str) -> &'static str {
    let clean = path.split(['?', '#']).next().unwrap_or(path);
    let ext = clean.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "js" | "mjs" => "application/javascript",
        "json" => "application/json",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "eot" => "application/vnd.ms-fontobject",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "pdf" => "application/pdf",
        "xml" => "application/xml",
        "txt" => "text/plain",
        "wasm" => "application/wasm",
        "map" => "application/json",
        _ => "application/octet-stream",
    }
}

pub fn is_html_mime(mime: &str) -> bool {
    let mime = mime.to_ascii_lowercase();
    mime.contains("text/html") || mime.contains("application/xhtml")
}

pub fn is_css_mime(mime: &str) -> bool {
    mime.to_ascii_lowercase().contains("text/css")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_builds() {
        let url = Url::parse("https://ai-league.app/learn?x=1#top").unwrap();
        assert_eq!(url.host, "ai-league.app");
        assert_eq!(url.path, "/learn");
        assert_eq!(url.query.as_deref(), Some("x=1"));
        assert_eq!(url.as_str(), "https://ai-league.app/learn?x=1");
    }

    #[test]
    fn surt_shape() {
        let url = Url::parse("https://ai-league.app/learn").unwrap();
        assert_eq!(url.surt(), "app,ai-league)/learn");
    }

    #[test]
    fn resolves_relative_links() {
        let base = Url::parse("https://example.com/a/b/page.html").unwrap();
        assert_eq!(base.join("../c.png").unwrap(), "https://example.com/a/c.png");
        assert_eq!(base.join("/root.png").unwrap(), "https://example.com/root.png");
        assert_eq!(base.join("https://cdn.example.net/x.js").unwrap(), "https://cdn.example.net/x.js");
        assert_eq!(base.join("#frag").unwrap(), "https://example.com/a/b/page.html");
        assert_eq!(base.join("?q=2").unwrap(), "https://example.com/a/b/page.html?q=2");
        assert!(base.join("mailto:a@b.c").is_none());
    }

    #[test]
    fn percent_round_trip() {
        let url = "https://example.com/한글?q=1 2";
        let encoded = encode_url_path(url);
        assert_eq!(decode_percent(&encoded), url);
    }
}
