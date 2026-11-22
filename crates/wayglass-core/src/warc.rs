//! WARC parsing and writing (ISO 28500), enough for replay and inspection.

use std::io::{BufRead, Write};

use crate::error::{Error, Result};
use crate::util::{now_iso, sha1_base32, sha256_hex, uuid, DateTime};

#[derive(Clone, Debug)]
pub struct WarcRecord {
    pub version: String,
    pub headers: Vec<(String, String)>,
    pub block: Vec<u8>,
    /// Bytes this record occupies in the uncompressed stream, including separators.
    pub length: u64,
    /// Offset of the first byte of this record in the uncompressed stream.
    pub offset: u64,
}

impl WarcRecord {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    pub fn record_type(&self) -> &str {
        self.header("WARC-Type").unwrap_or("")
    }

    pub fn target_uri(&self) -> &str {
        self.header("WARC-Target-URI").unwrap_or("")
    }

    pub fn content_type(&self) -> &str {
        self.header("Content-Type").unwrap_or("")
    }

    pub fn date(&self) -> Option<DateTime> {
        self.header("WARC-Date").and_then(DateTime::parse)
    }

    pub fn payload_digest(&self) -> Option<&str> {
        self.header("WARC-Payload-Digest")
    }

    pub fn is_http_response(&self) -> bool {
        let kind = self.record_type();
        (kind.eq_ignore_ascii_case("response") || kind.eq_ignore_ascii_case("revisit"))
            && self.content_type().to_ascii_lowercase().contains("application/http")
    }

    /// Parsed HTTP response carried by this record, when it carries one.
    pub fn http(&self) -> Option<HttpMessage> {
        if !self.is_http_response() {
            return None;
        }
        HttpMessage::parse(&self.block)
    }

    pub fn sha256(&self) -> String {
        sha256_hex(&self.raw_bytes())
    }

    /// Rebuilds the exact record bytes.
    pub fn raw_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.block.len() + 512);
        out.extend_from_slice(format!("WARC/{}\r\n", self.version).as_bytes());
        for (key, value) in &self.headers {
            out.extend_from_slice(format!("{}: {}\r\n", key, value).as_bytes());
        }
        out.extend_from_slice(b"\r\n");
        out.extend_from_slice(&self.block);
        out.extend_from_slice(b"\r\n\r\n");
        out
    }
}

#[derive(Clone, Debug)]
pub struct HttpMessage {
    pub status: u16,
    pub reason: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub header_len: usize,
}

impl HttpMessage {
    pub fn parse(block: &[u8]) -> Option<HttpMessage> {
        let split = find_header_end(block)?;
        let head = String::from_utf8_lossy(&block[..split.0]).to_string();
        let body = block[split.1..].to_vec();
        let mut lines = head.split("\r\n").flat_map(|l| l.split('\n'));
        let status_line = lines.next()?.trim().to_string();
        let mut parts = status_line.splitn(3, ' ');
        let proto = parts.next().unwrap_or("");
        if !proto.to_ascii_uppercase().starts_with("HTTP/") {
            return None;
        }
        let status = parts.next().unwrap_or("0").parse::<u16>().unwrap_or(0);
        let reason = parts.next().unwrap_or("").to_string();
        let mut headers = Vec::new();
        for line in lines {
            if line.trim().is_empty() {
                continue;
            }
            if line.starts_with(' ') || line.starts_with('\t') {
                if let Some(last) = headers.last_mut() {
                    let (_, value): &mut (String, String) = last;
                    value.push(' ');
                    value.push_str(line.trim());
                }
                continue;
            }
            if let Some((key, value)) = line.split_once(':') {
                headers.push((key.trim().to_string(), value.trim().to_string()));
            }
        }
        Some(HttpMessage { status, reason, headers, body, header_len: split.1 })
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    pub fn mime(&self) -> String {
        let raw = self.header("Content-Type").unwrap_or("application/octet-stream");
        raw.split(';').next().unwrap_or(raw).trim().to_string()
    }

    pub fn charset(&self) -> String {
        let raw = self.header("Content-Type").unwrap_or("");
        for part in raw.split(';') {
            let part = part.trim();
            if let Some((key, value)) = part.split_once('=') {
                if key.trim().eq_ignore_ascii_case("charset") {
                    return value.trim().trim_matches('"').to_string();
                }
            }
        }
        "utf-8".to_string()
    }

    pub fn is_redirect(&self) -> bool {
        (300..400).contains(&self.status)
    }
}

fn find_header_end(block: &[u8]) -> Option<(usize, usize)> {
    if let Some(idx) = find_subslice(block, b"\r\n\r\n") {
        return Some((idx, idx + 4));
    }
    find_subslice(block, b"\n\n").map(|idx| (idx, idx + 2))
}

pub fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// Streaming record reader over an uncompressed WARC stream.
pub struct WarcReader<R: BufRead> {
    inner: R,
    position: u64,
    finished: bool,
}

impl<R: BufRead> WarcReader<R> {
    pub fn new(inner: R) -> Self {
        WarcReader { inner, position: 0, finished: false }
    }

    pub fn position(&self) -> u64 {
        self.position
    }

    fn read_line(&mut self, buf: &mut Vec<u8>) -> Result<usize> {
        buf.clear();
        let read = self.inner.read_until(b'\n', buf)?;
        self.position += read as u64;
        Ok(read)
    }

    pub fn next_record(&mut self) -> Result<Option<WarcRecord>> {
        if self.finished {
            return Ok(None);
        }
        let mut line: Vec<u8> = Vec::new();
        // Skip blank separators left between records.
        loop {
            let start = self.position;
            let read = self.read_line(&mut line)?;
            if read == 0 {
                self.finished = true;
                return Ok(None);
            }
            let trimmed = trim_line(&line);
            if trimmed.is_empty() {
                if self.position == start {
                    self.finished = true;
                    return Ok(None);
                }
                continue;
            }
            let record_offset = start;
            let mut header_bytes = line.len();
            let mut headers: Vec<(String, String)> = Vec::new();
            let version = if trimmed.to_ascii_uppercase().starts_with("WARC/") {
                trimmed[5..].to_string()
            } else {
                if !headers_from_line(&trimmed, &mut headers) {
                    return Err(Error::Invalid(format!(
                        "unexpected WARC header line at offset {}: {}",
                        record_offset, trimmed
                    )));
                }
                String::from("1.0")
            };
            loop {
                let read = self.read_line(&mut line)?;
                if read == 0 {
                    self.finished = true;
                    break;
                }
                header_bytes += line.len();
                let trimmed = trim_line(&line);
                if trimmed.is_empty() {
                    break;
                }
                if !headers_from_line(&trimmed, &mut headers) {
                    return Err(Error::Invalid(format!(
                        "malformed WARC header at offset {}: {}",
                        self.position, trimmed
                    )));
                }
            }
            let content_length = headers
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case("Content-Length"))
                .and_then(|(_, value)| value.trim().parse::<usize>().ok())
                .unwrap_or(0);
            let mut block = vec![0u8; content_length];
            if content_length > 0 {
                self.inner.read_exact(&mut block)?;
                self.position += content_length as u64;
            }
            // Consume the separator lines after the block without eating the
            // first line of the next record.
            let _ = header_bytes;
            loop {
                let (skip, eof) = {
                    let buf = self.inner.fill_buf()?;
                    if buf.is_empty() {
                        (0usize, true)
                    } else if buf.starts_with(b"\r\n") {
                        (2usize, false)
                    } else if buf.starts_with(b"\n") {
                        (1usize, false)
                    } else {
                        (0usize, false)
                    }
                };
                if eof {
                    self.finished = true;
                    break;
                }
                if skip == 0 {
                    break;
                }
                self.inner.consume(skip);
                self.position += skip as u64;
            }
            let length = self.position - record_offset;
            return Ok(Some(WarcRecord { version, headers, block, length, offset: record_offset }));
        }
    }
}

fn trim_line(line: &[u8]) -> String {
    String::from_utf8_lossy(line)
        .trim_end_matches(['\r', '\n'])
        .trim_end()
        .to_string()
}

fn headers_from_line(line: &str, out: &mut Vec<(String, String)>) -> bool {
    match line.split_once(':') {
        Some((key, value)) => {
            out.push((key.trim().to_string(), value.trim().to_string()));
            true
        }
        None => false,
    }
}

/// A record ready to be written into a WARC file.
pub struct WarcRecordOut {
    pub record_type: String,
    pub target_uri: Option<String>,
    pub date: String,
    pub extra_headers: Vec<(String, String)>,
    pub block: Vec<u8>,
    pub content_type: String,
}

impl WarcRecordOut {
    pub fn new(record_type: &str, target_uri: Option<&str>, content_type: &str, block: Vec<u8>) -> Self {
        WarcRecordOut {
            record_type: record_type.to_string(),
            target_uri: target_uri.map(|s| s.to_string()),
            date: now_iso(),
            extra_headers: Vec::new(),
            block,
            content_type: content_type.to_string(),
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let digest = sha1_base32(&self.block);
        let mut out = Vec::new();
        out.extend_from_slice(b"WARC/1.0\r\n");
        out.extend_from_slice(format!("WARC-Type: {}\r\n", self.record_type).as_bytes());
        if let Some(uri) = &self.target_uri {
            out.extend_from_slice(format!("WARC-Target-URI: {}\r\n", uri).as_bytes());
        }
        out.extend_from_slice(format!("WARC-Date: {}\r\n", self.date).as_bytes());
        out.extend_from_slice(format!("WARC-Record-ID: <urn:uuid:{}>\r\n", uuid()).as_bytes());
        out.extend_from_slice(format!("WARC-Payload-Digest: {}\r\n", digest).as_bytes());
        out.extend_from_slice(format!("Content-Type: {}\r\n", self.content_type).as_bytes());
        for (key, value) in &self.extra_headers {
            out.extend_from_slice(format!("{}: {}\r\n", key, value).as_bytes());
        }
        out.extend_from_slice(format!("Content-Length: {}\r\n", self.block.len()).as_bytes());
        out.extend_from_slice(b"\r\n");
        out.extend_from_slice(&self.block);
        out.extend_from_slice(b"\r\n\r\n");
        out
    }
}

/// Writes WARC records into any sink.
pub struct WarcWriter<W: Write> {
    inner: W,
    records: u64,
}

impl<W: Write> WarcWriter<W> {
    pub fn new(inner: W) -> Self {
        WarcWriter { inner, records: 0 }
    }

    pub fn write_record(&mut self, record: &WarcRecordOut) -> Result<u64> {
        let bytes = record.to_bytes();
        self.inner.write_all(&bytes)?;
        self.records += 1;
        Ok(bytes.len() as u64)
    }

    pub fn write_warcinfo(&mut self, filename: &str, software: &str, is_part_of: &str, description: &str) -> Result<u64> {
        let body = format!(
            "software: {}\r\nformat: WARC File Format 1.0\r\nisPartOf: {}\r\ndescription: {}\r\n",
            software, is_part_of, description
        );
        let mut record = WarcRecordOut::new("warcinfo", None, "application/warc-fields", body.into_bytes());
        record.extra_headers.push(("WARC-Filename".into(), filename.to_string()));
        self.write_record(&record)
    }

    pub fn records(&self) -> u64 {
        self.records
    }

    pub fn into_inner(self) -> W {
        self.inner
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_warc() -> Vec<u8> {
        let body = b"HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: 5\r\n\r\nhello".to_vec();
        let record = WarcRecordOut::new("response", Some("https://example.com/"), "application/http; msgtype=response", body);
        let mut out = record.to_bytes();
        let second = WarcRecordOut::new(
            "response",
            Some("https://example.com/a.css"),
            "application/http; msgtype=response",
            b"HTTP/1.1 200 OK\r\nContent-Type: text/css\r\nContent-Length: 3\r\n\r\nabc".to_vec(),
        );
        out.extend_from_slice(&second.to_bytes());
        out
    }

    #[test]
    fn reads_records_with_offsets() {
        let bytes = sample_warc();
        let mut reader = WarcReader::new(std::io::Cursor::new(bytes.clone()));
        let first = reader.next_record().unwrap().unwrap();
        assert_eq!(first.target_uri(), "https://example.com/");
        assert_eq!(first.offset, 0);
        let http = first.http().unwrap();
        assert_eq!(http.status, 200);
        assert_eq!(http.body, b"hello");
        assert_eq!(http.mime(), "text/html");
        let second = reader.next_record().unwrap().unwrap();
        assert_eq!(second.offset, first.length);
        assert_eq!(second.http().unwrap().mime(), "text/css");
        assert!(reader.next_record().unwrap().is_none());
    }
}
