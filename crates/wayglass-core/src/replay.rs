//! Local Wayback style replay server over a single WACZ/WARC archive.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use crate::archive::Archive;
use crate::cdxj::{CdxEntry, UrlSummary};
use crate::error::Result;
use crate::url::{decode_percent, encode_url_path, is_css_mime, is_html_mime, mime_for_extension, Url};
use crate::util::{hex_lower, sha256_raw};

pub struct ReplayServer {
    pub addr: SocketAddr,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl ReplayServer {
    pub fn start(archive: Arc<Archive>, host: &str, port: u16) -> Result<ReplayServer> {
        let listener = TcpListener::bind((host, port))?;
        let addr = listener.local_addr()?;
        listener.set_nonblocking(true)?;
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = stop.clone();
        let handle = thread::spawn(move || {
            while !stop_flag.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _peer)) => {
                        let archive = archive.clone();
                        thread::spawn(move || {
                            let _ = handle_connection(stream, archive);
                        });
                    }
                    Err(ref err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(60));
                    }
                    Err(_) => break,
                }
            }
        });
        Ok(ReplayServer { addr, stop, handle: Some(handle) })
    }

    pub fn url(&self) -> String {
        format!("http://{}/", self.addr)
    }

    pub fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for ReplayServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn handle_connection(mut stream: TcpStream, archive: Arc<Archive>) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    stream.set_write_timeout(Some(Duration::from_secs(30)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line)? == 0 {
        return Ok(());
    }
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_string();
    let target = parts.next().unwrap_or("/").to_string();
    // Drain request headers.
    let mut line = String::new();
    loop {
        line.clear();
        let read = reader.read_line(&mut line)?;
        if read == 0 || line.trim().is_empty() {
            break;
        }
    }
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (target.clone(), String::new()),
    };
    let query_map = parse_query(&query);
    let head_only = method.eq_ignore_ascii_case("HEAD");

    if path == "/" || path.is_empty() {
        let body = landing_page(&archive, &query_map);
        return write_response(
            &mut stream,
            200,
            "OK",
            "text/html; charset=utf-8",
            &[("Cache-Control".into(), "no-store".into())],
            body.as_bytes(),
            head_only,
        );
    }
    if let Some(rest) = path.strip_prefix("/api/").or_else(|| path.strip_prefix("/api")) {
        let (status, body) = api_response(&archive, rest.trim_start_matches('/'), &query_map);
        return write_response(
            &mut stream,
            200,
            if status == 200 { "OK" } else { "Error" },
            "application/json; charset=utf-8",
            &[("Cache-Control".into(), "no-store".into())],
            body.as_bytes(),
            head_only,
        );
    }
    if let Some(rest) = path.strip_prefix("/replay/").or_else(|| path.strip_prefix("/replay")) {
        return serve_replay(&mut stream, &archive, rest.trim_start_matches('/'), &query_map, head_only);
    }
    if path == "/favicon.ico" {
        return write_response(&mut stream, 200, "OK", "image/svg+xml", &[], FAVICON.as_bytes(), head_only);
    }
    // Anything else that looks like a timestamp/url pair is replayed directly.
    if let Some((ts, url)) = split_timestamp_path(path.trim_start_matches('/')) {
        let combined = match ts {
            Some(ts) => format!("{}/{}", ts, encode_url_path(&url)),
            None => encode_url_path(&url),
        };
        return serve_replay(&mut stream, &archive, &combined, &query_map, head_only);
    }
    write_response(&mut stream, 404, "Not Found", "text/plain; charset=utf-8", &[], b"not found", head_only)
}

fn parse_query(query: &str) -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = match pair.split_once('=') {
            Some((k, v)) => (k, v),
            None => (pair, ""),
        };
        map.insert(decode_percent(key), decode_percent(value));
    }
    map
}

fn api_response(archive: &Archive, endpoint: &str, query: &std::collections::HashMap<String, String>) -> (u16, String) {
    let get = |key: &str| query.get(key).cloned().unwrap_or_default();
    match endpoint {
        "info" => {
            let info = archive.info();
            (200, serde_json::to_string(&info).unwrap_or_else(|_| "{}".into()))
        }
        "pages" => {
            let pages = archive.pages();
            (200, serde_json::to_string(&pages).unwrap_or_else(|_| "[]".into()))
        }
        "urls" => {
            let limit = get("limit").parse::<usize>().unwrap_or(200);
            let urls: Vec<UrlSummary> = archive.search(&get("q"), limit);
            (200, serde_json::to_string(&urls).unwrap_or_else(|_| "[]".into()))
        }
        "timeline" => {
            let filter = get("url");
            let entries: Vec<CdxEntry> = archive.timeline(if filter.is_empty() { None } else { Some(&filter) });
            (200, serde_json::to_string(&entries).unwrap_or_else(|_| "[]".into()))
        }
        "snapshots" => {
            let entries = archive.snapshots_for(&get("url"));
            (200, serde_json::to_string(&entries).unwrap_or_else(|_| "[]".into()))
        }
        "record" => {
            let url = get("url");
            let ts = get("ts");
            match archive.find(&url, if ts.is_empty() { None } else { Some(&ts) }) {
                Some(entry) => match archive.body(&entry) {
                    Ok((record, http)) => {
                        let value = serde_json::json!({
                            "url": entry.url,
                            "timestamp": entry.timestamp,
                            "status": http.status,
                            "reason": http.reason,
                            "mime": http.mime(),
                            "size": http.body.len(),
                            "headers": http.headers.iter().map(|(k, v)| serde_json::json!({"name": k, "value": v})).collect::<Vec<_>>(),
                            "digest": entry.digest,
                            "record_digest": format!("sha256:{}", record.sha256()),
                            "payload_sha256": format!("sha256:{}", hex_lower(&sha256_raw(&http.body))),
                            "warc": entry.filename,
                            "offset": entry.offset,
                            "length": entry.length,
                        });
                        (200, serde_json::to_string(&value).unwrap_or_else(|_| "{}".into()))
                    }
                    Err(err) => (404, serde_json::json!({"error": err.to_string()}).to_string()),
                },
                None => (404, serde_json::json!({"error": format!("no capture for {}", url)}).to_string()),
            }
        }
        _ => (404, serde_json::json!({"error": "unknown endpoint"}).to_string()),
    }
}

fn split_timestamp_path(path: &str) -> Option<(Option<String>, String)> {
    let decoded = decode_percent(path);
    if decoded.starts_with("http://") || decoded.starts_with("https://") {
        return Some((None, decoded));
    }
    let (head, tail) = decoded.split_once('/')?;
    if head.len() >= 4 && head.chars().all(|c| c.is_ascii_digit()) {
        Some((Some(head.to_string()), tail.to_string()))
    } else {
        Some((None, decoded))
    }
}

fn serve_replay(
    stream: &mut TcpStream,
    archive: &Archive,
    rest: &str,
    _query: &std::collections::HashMap<String, String>,
    head_only: bool,
) -> std::io::Result<()> {
    let (timestamp, url) = match split_timestamp_path(rest) {
        Some(value) => value,
        None => {
            return write_response(stream, 400, "Bad Request", "text/plain; charset=utf-8", &[], b"bad replay path", head_only);
        }
    };
    if url.is_empty() {
        return write_response(stream, 400, "Bad Request", "text/plain; charset=utf-8", &[], b"missing url", head_only);
    }
    let url = match Url::parse(&url) {
        Ok(parsed) => parsed.as_str(),
        Err(_) => {
            let message = format!("not a replayable url: {}", url);
            return write_response(stream, 400, "Bad Request", "text/plain; charset=utf-8", &[], message.as_bytes(), head_only);
        }
    };
    let entry = match archive.find(&url, timestamp.as_deref()) {
        Some(entry) => entry,
        None => {
            let html = missing_page(&url, &timestamp);
            return write_response(
                stream,
                404,
                "Not Found",
                "text/html; charset=utf-8",
                &[("X-Wayglass-Missing".into(), "1".into())],
                html.as_bytes(),
                head_only,
            );
        }
    };
    let (record, http) = match archive.body(&entry) {
        Ok(value) => value,
        Err(err) => {
            let message = format!("cannot read capture: {}", err);
            return write_response(stream, 500, "Internal Server Error", "text/plain; charset=utf-8", &[], message.as_bytes(), head_only);
        }
    };

    let mut headers: Vec<(String, String)> = Vec::new();
    let ts = entry.timestamp.clone();
    headers.push(("X-Wayglass-Url".into(), entry.url.clone()));
    headers.push(("X-Wayglass-Timestamp".into(), ts.clone()));
    headers.push(("X-Wayglass-Status".into(), http.status.to_string()));
    headers.push(("X-Wayglass-Record-Sha256".into(), format!("sha256:{}", record.sha256())));
    if let Some(digest) = &entry.digest {
        headers.push(("X-Wayglass-Digest".into(), digest.clone()));
    }
    headers.push(("Access-Control-Allow-Origin".into(), "*".into()));

    let mut mime = http.mime();
    if mime.is_empty() || mime == "application/octet-stream" {
        mime = mime_for_extension(&url).to_string();
    }
    let mut body = http.body.clone();
    let encoding = http.header("Content-Encoding").unwrap_or("").to_ascii_lowercase();
    if encoding.contains("gzip") {
        let mut decoder = flate2::read::MultiGzDecoder::new(&body[..]);
        let mut decoded = Vec::new();
        if decoder.read_to_end(&mut decoded).is_ok() {
            body = decoded;
        }
    }
    let mut content_type = mime.clone();
    if content_type.starts_with("text/") || content_type.contains("json") || content_type.contains("javascript") || content_type.contains("xml") {
        if !http.header("Content-Type").unwrap_or("").to_ascii_lowercase().contains("charset") {
            content_type = format!("{}; charset={}", mime, http.charset());
        }
    }

    if is_html_mime(&mime) {
        let text = String::from_utf8_lossy(&body).to_string();
        let rewritten = rewrite_html(&text, &entry.url, &ts);
        body = rewritten.into_bytes();
        content_type = format!("text/html; charset={}", http.charset());
    } else if is_css_mime(&mime) {
        let text = String::from_utf8_lossy(&body).to_string();
        let rewritten = rewrite_css(&text, &entry.url, &ts);
        body = rewritten.into_bytes();
    }

    if http.is_redirect() {
        if let Some(location) = http.header("Location") {
            if let Some(resolved) = Url::parse(&url).ok().and_then(|base| base.join(location)) {
                headers.push(("Location".into(), format!("/replay/{}/{}", ts, encode_url_path(&resolved))));
            }
        }
        return write_response(stream, http.status, &http.reason, &content_type, &headers, &[], head_only);
    }

    let status = if http.status == 0 { 200 } else { http.status };
    write_response(stream, status, &http.reason, &content_type, &headers, &body, head_only)
}

fn write_response(
    stream: &mut TcpStream,
    status: u16,
    reason: &str,
    content_type: &str,
    extra: &[(String, String)],
    body: &[u8],
    head_only: bool,
) -> std::io::Result<()> {
    let mut head = String::new();
    head.push_str(&format!("HTTP/1.1 {} {}\r\n", status, if reason.is_empty() { "OK" } else { reason }));
    head.push_str(&format!("Content-Type: {}\r\n", content_type));
    head.push_str(&format!("Content-Length: {}\r\n", body.len()));
    head.push_str("Connection: close\r\n");
    for (key, value) in extra {
        head.push_str(&format!("{}: {}\r\n", key, value));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    if !head_only {
        stream.write_all(body)?;
    }
    stream.flush()?;
    Ok(())
}

fn replay_href(timestamp: &str, absolute: &str) -> String {
    format!("/replay/{}/{}", timestamp, encode_url_path(absolute))
}

const URL_ATTRS: [&str; 17] = [
    "href", "src", "action", "poster", "data-src", "data-href", "formaction", "cite", "background", "longdesc",
    "data-srcset", "xlink:href", "manifest", "codebase", "imagesrcset", "data-url", "data-background",
];

/// Rewrites links inside an HTML document so they stay inside the replay.
pub fn rewrite_html(html: &str, base_url: &str, timestamp: &str) -> String {
    let base = Url::parse(base_url).ok();
    let mut out = String::with_capacity(html.len() + 256);
    let bytes = html.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            let next = html[i..].find('<').map(|idx| i + idx).unwrap_or(bytes.len());
            out.push_str(&html[i..next]);
            i = next;
            continue;
        }
        // Comments and doctypes are copied through untouched.
        if html[i..].starts_with("<!--") {
            let end = html[i..].find("-->").map(|idx| i + idx + 3).unwrap_or(bytes.len());
            out.push_str(&html[i..end]);
            i = end;
            continue;
        }
        let tag_end = find_tag_end(bytes, i);
        let tag = &html[i..tag_end.min(bytes.len())];
        let tag_name = tag
            .trim_start_matches('<')
            .trim_start_matches('/')
            .split(|c: char| c.is_whitespace() || c == '>' || c == '/')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        let rewritten = rewrite_tag(tag, &tag_name, base.as_ref(), timestamp);
        out.push_str(&rewritten);
        i = tag_end.min(bytes.len());
        // Style blocks need CSS link rewriting.
        if tag_name == "style" && !tag.starts_with("</") {
            if let Some(end) = find_ci(&html[i..], "</style") {
                let css = &html[i..i + end];
                out.push_str(&rewrite_css(css, base_url, timestamp));
                i += end;
            }
        }
    }
    out
}

fn find_tag_end(bytes: &[u8], start: usize) -> usize {
    let mut i = start;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let byte = bytes[i];
        match quote {
            Some(q) => {
                if byte == q {
                    quote = None;
                }
            }
            None => match byte {
                b'"' | b'\'' => quote = Some(byte),
                b'>' => return i + 1,
                _ => {}
            },
        }
        i += 1;
    }
    bytes.len()
}

fn find_ci(haystack: &str, needle: &str) -> Option<usize> {
    let haystack_lower = haystack.to_ascii_lowercase();
    haystack_lower.find(&needle.to_ascii_lowercase())
}

fn rewrite_tag(tag: &str, tag_name: &str, base: Option<&Url>, timestamp: &str) -> String {
    if tag.starts_with("<!") || tag_name.is_empty() {
        return tag.to_string();
    }
    if tag_name == "base" {
        // Point the document base at the replay itself.
        if let Some(base) = base {
            return format!("<base href=\"{}\">", replay_href(timestamp, &base.as_str()));
        }
    }
    let mut out = String::with_capacity(tag.len() + 32);
    let bytes = tag.as_bytes();
    let mut i = 0usize;
    // Copy `<tagname`
    while i < bytes.len() && bytes[i] != b' ' && bytes[i] != b'>' && bytes[i] != b'/' {
        out.push(bytes[i] as char);
        i += 1;
    }
    while i < bytes.len() {
        let ch = bytes[i] as char;
        if ch == '>' || ch == '/' {
            out.push(ch);
            i += 1;
            continue;
        }
        if ch.is_whitespace() {
            out.push(ch);
            i += 1;
            continue;
        }
        // Attribute name
        let name_start = i;
        while i < bytes.len() && bytes[i] != b'=' && bytes[i] != b'>' && bytes[i] != b' ' && bytes[i] != b'/' {
            i += 1;
        }
        let name = tag[name_start..i].to_string();
        let lower_name = name.to_ascii_lowercase();
        if i < bytes.len() && bytes[i] == b'=' {
            out.push_str(&name);
            out.push('=');
            i += 1;
            let quote = if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let q = bytes[i] as char;
                i += 1;
                Some(q)
            } else {
                None
            };
            let value_start = i;
            match quote {
                Some(q) => {
                    while i < bytes.len() && bytes[i] as char != q {
                        i += 1;
                    }
                }
                None => {
                    while i < bytes.len() && bytes[i] != b'>' && bytes[i] != b' ' {
                        i += 1;
                    }
                }
            }
            let value = &tag[value_start..i];
            let rewritten = rewrite_attribute(&lower_name, value, base, timestamp);
            if let Some(q) = quote {
                out.push(q);
                out.push_str(&rewritten);
                out.push(q);
            } else {
                out.push('"');
                out.push_str(&rewritten);
                out.push('"');
            }
            if quote.is_some() && i < bytes.len() {
                i += 1;
            }
        } else {
            out.push_str(&name);
        }
    }
    out
}

fn rewrite_attribute(name: &str, value: &str, base: Option<&Url>, timestamp: &str) -> String {
    if name == "style" {
        return rewrite_css_inline(value, base, timestamp);
    }
    if name == "srcset" || name == "imagesrcset" || name == "data-srcset" {
        return rewrite_srcset(value, base, timestamp);
    }
    if !URL_ATTRS.contains(&name) {
        return value.to_string();
    }
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return value.to_string();
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("data:")
        || lower.starts_with("javascript:")
        || lower.starts_with("mailto:")
        || lower.starts_with("about:")
        || lower.starts_with("blob:")
        || lower.starts_with("#")
    {
        return value.to_string();
    }
    match base {
        Some(base) => match base.join(trimmed) {
            Some(absolute) => replay_href(timestamp, &absolute),
            None => value.to_string(),
        },
        None => value.to_string(),
    }
}

fn rewrite_srcset(value: &str, base: Option<&Url>, timestamp: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for candidate in value.split(',') {
        let candidate = candidate.trim();
        if candidate.is_empty() {
            continue;
        }
        let mut pieces = candidate.split_whitespace();
        let url = pieces.next().unwrap_or("");
        let descriptor = pieces.collect::<Vec<_>>().join(" ");
        let mapped = match base.and_then(|b| b.join(url)) {
            Some(absolute) => replay_href(timestamp, &absolute),
            None => url.to_string(),
        };
        if descriptor.is_empty() {
            out.push(mapped);
        } else {
            out.push(format!("{} {}", mapped, descriptor));
        }
    }
    out.join(", ")
}

fn rewrite_css_inline(value: &str, base: Option<&Url>, timestamp: &str) -> String {
    let base_url = base.map(|b| b.as_str()).unwrap_or_default();
    rewrite_css(value, &base_url, timestamp)
}

/// Rewrites `url(...)` and `@import` references inside CSS.
pub fn rewrite_css(css: &str, base_url: &str, timestamp: &str) -> String {
    let base = Url::parse(base_url).ok();
    let mut out = String::with_capacity(css.len() + 64);
    let mut i = 0usize;
    let lower = css.to_ascii_lowercase();
    while i < css.len() {
        let url_at = lower[i..].find("url(").map(|idx| i + idx);
        let import_at = lower[i..].find("@import").map(|idx| i + idx);
        let take_url = match (url_at, import_at) {
            (Some(u), Some(m)) => u <= m,
            (Some(_), None) => true,
            _ => false,
        };
        if let (Some(start), true) = (url_at, take_url) {
            let start = start;
            out.push_str(&css[i..start]);
            let mut j = start + 4;
            while j < css.len() && css.as_bytes()[j] == b' ' {
                j += 1;
            }
            let quote = if j < css.len() && (css.as_bytes()[j] == b'"' || css.as_bytes()[j] == b'\'') {
                let q = css.as_bytes()[j];
                j += 1;
                Some(q)
            } else {
                None
            };
            let value_start = j;
            match quote {
                Some(q) => {
                    while j < css.len() && css.as_bytes()[j] != q {
                        j += 1;
                    }
                }
                None => {
                    while j < css.len() && css.as_bytes()[j] != b')' {
                        j += 1;
                    }
                }
            }
            let value = &css[value_start..j];
            let mapped = match (base.as_ref(), value.trim()) {
                (Some(base), v) if !v.is_empty() && !v.starts_with("data:") && !v.starts_with('#') => {
                    base.join(v).map(|absolute| replay_href(timestamp, &absolute)).unwrap_or_else(|| v.to_string())
                }
                (_, v) => v.to_string(),
            };
            out.push_str("url(");
            if let Some(q) = quote {
                out.push('"');
                out.push_str(&mapped);
                out.push('"');
                j += 1;
            } else {
                out.push_str(&mapped);
            }
            out.push(')');
            if j < css.len() && css.as_bytes()[j] == b')' {
                j += 1;
            }
            i = j;
            continue;
        }
        if let (Some(start), false) = (import_at, take_url) {
            out.push_str(&css[i..start]);
            let mut j = start + 7;
            while j < css.len() && css.as_bytes()[j] == b' ' {
                j += 1;
            }
            let quote = if j < css.len() && (css.as_bytes()[j] == b'"' || css.as_bytes()[j] == b'\'') {
                let q = css.as_bytes()[j];
                j += 1;
                Some(q)
            } else {
                None
            };
            let value_start = j;
            match quote {
                Some(q) => {
                    while j < css.len() && css.as_bytes()[j] != q {
                        j += 1;
                    }
                }
                None => {
                    while j < css.len() && css.as_bytes()[j] != b')' && css.as_bytes()[j] != b';' {
                        j += 1;
                    }
                }
            }
            let value = &css[value_start..j];
            let mapped = match base.as_ref() {
                Some(base) if !value.trim().is_empty() => base
                    .join(value.trim())
                    .map(|absolute| replay_href(timestamp, &absolute))
                    .unwrap_or_else(|| value.to_string()),
                _ => value.to_string(),
            };
            out.push_str("@import \"");
            out.push_str(&mapped);
            out.push('"');
            if quote.is_some() {
                j += 1;
            }
            i = j;
            continue;
        }
        let next = lower[i..].find("url(").or_else(|| lower[i..].find("@import")).map(|idx| i + idx).unwrap_or(css.len());
        out.push_str(&css[i..next]);
        i = next;
        if i == css.len() {
            break;
        }
    }
    out
}

fn missing_page(url: &str, timestamp: &Option<String>) -> String {
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>Not in archive</title></head>\
         <body style=\"font-family:system-ui;background:#0c0c0c;color:#fff;display:flex;align-items:center;justify-content:center;height:100vh;margin:0\">\
         <div style=\"max-width:560px;padding:2rem;border:1px solid #333;border-radius:8px\">\
         <h1 style=\"font-size:1.2rem;letter-spacing:-0.02em;margin:0 0 .8rem\">Not captured</h1>\
         <p style=\"color:#a0a0a0;font-size:.85rem;line-height:1.6;margin:0 0 .6rem;word-break:break-all\">{}</p>\
         <p style=\"color:#555;font-size:.75rem;margin:0\">timestamp {}</p></div></body></html>",
        html_escape(url),
        html_escape(&timestamp.clone().unwrap_or_else(|| "latest".into()))
    )
}

fn html_escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn landing_page(archive: &Archive, query: &std::collections::HashMap<String, String>) -> String {
    let info = archive.info();
    let needle = query.get("q").cloned().unwrap_or_default();
    let pages = if needle.is_empty() {
        archive.pages().iter().take(300).cloned().collect::<Vec<_>>()
    } else {
        archive
            .search(&needle, 200)
            .into_iter()
            .filter_map(|summary| archive.pages().iter().find(|p| p.url == summary.url).cloned())
            .collect::<Vec<_>>()
    };
    let mut rows = String::new();
    for page in pages {
        let href = format!("/replay/{}/{}", if page.timestamp.is_empty() { "latest" } else { &page.timestamp }, encode_url_path(&page.url));
        rows.push_str(&format!(
            "<a class=\"row\" href=\"{}\"><span class=\"t\">{}</span><span class=\"u\">{}</span></a>",
            href,
            html_escape(if page.title.is_empty() { &page.url } else { &page.title }),
            html_escape(&page.url)
        ));
    }
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>{title} - Wayglass</title>\
        <style>\
        :root{{color-scheme:dark}}body{{margin:0;background:#0c0c0c;color:#fff;font-family:'Noto Sans KR',system-ui,sans-serif}}\
        .wrap{{max-width:860px;margin:0 auto;padding:4rem 1.5rem}}\
        h1{{font-size:2.6rem;letter-spacing:-0.05em;background:linear-gradient(to right,#fff,#999);-webkit-background-clip:text;background-clip:text;color:transparent;margin:0 0 .4rem}}\
        .sub{{color:#a0a0a0;font-size:.9rem;margin:0 0 2.4rem}}\
        form{{display:flex;gap:.6rem;margin-bottom:1.6rem}}\
        input{{flex:1;background:rgba(255,255,255,.03);border:1px solid rgba(255,255,255,.12);color:#fff;padding:.8rem 1rem;border-radius:4px;font-family:inherit}}\
        button{{background:#fff;color:#000;border:0;padding:.8rem 1.4rem;border-radius:4px;font-weight:600;cursor:pointer}}\
        .row{{display:flex;flex-direction:column;gap:.2rem;padding:.8rem .9rem;border:1px solid rgba(255,255,255,.08);border-radius:4px;margin-bottom:.5rem;text-decoration:none;color:inherit}}\
        .row:hover{{border-color:rgba(255,255,255,.3);background:rgba(255,255,255,.03)}}\
        .t{{font-size:.95rem}}.u{{font-size:.72rem;color:#a0a0a0;font-family:'JetBrains Mono',monospace;word-break:break-all}}\
        .meta{{color:#555;font-size:.72rem;margin-top:2rem;font-family:monospace}}\
        </style></head><body><div class=\"wrap\">\
        <h1>{title}</h1><p class=\"sub\">Wayglass replay server, {pages} pages, {snapshots} captures of {urls} urls</p>\
        <form method=\"get\" action=\"/\"><input name=\"q\" placeholder=\"search a captured url\" value=\"{needle}\"><button>Search</button></form>\
        {rows}\
        <p class=\"meta\">{path}</p>\
        </div></body></html>",
        title = html_escape(info.title.as_deref().unwrap_or("Wayglass archive")),
        pages = info.pages,
        snapshots = info.snapshots,
        urls = info.urls,
        needle = html_escape(&needle),
        rows = rows,
        path = html_escape(&info.path),
    )
}

const FAVICON: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 32 32\"><rect width=\"32\" height=\"32\" fill=\"#000\"/><path d=\"M8 6h16l-6 9v5l-4 2v-7z\" fill=\"#fff\"/></svg>";

/// Blocks forever, used by `wayglass serve`.
pub fn serve_blocking(archive: Archive, host: &str, port: u16) -> Result<()> {
    let server = ReplayServer::start(Arc::new(archive), host, port)?;
    println!("wayglass replay listening on {}", server.url());
    loop {
        thread::sleep(Duration::from_secs(3600));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_links_to_replay_paths() {
        let html = "<html><head><link rel=\"stylesheet\" href=\"/style.css\"></head><body><a href=\"page2.html\">next</a><img src=\"https://cdn.example.com/a.png\"><script>var a = 1;</script></body></html>";
        let out = rewrite_html(html, "https://example.com/docs/index.html", "20261122120000");
        assert!(out.contains("/replay/20261122120000/https://example.com/style.css"), "{}", out);
        assert!(out.contains("/replay/20261122120000/https://example.com/docs/page2.html"), "{}", out);
        assert!(out.contains("/replay/20261122120000/https://cdn.example.com/a.png"), "{}", out);
        assert!(out.contains("var a = 1"));
    }

    #[test]
    fn rewrites_css_urls() {
        let css = "@import \"base.css\";\nbody{background:url(../img/bg.png)}";
        let out = rewrite_css(css, "https://example.com/css/site.css", "20260101000000");
        assert!(out.contains("/replay/20260101000000/https://example.com/css/base.css"), "{}", out);
        assert!(out.contains("/replay/20260101000000/https://example.com/img/bg.png"), "{}", out);
    }
}
