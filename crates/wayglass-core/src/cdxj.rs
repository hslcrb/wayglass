//! CDXJ index lines (SURT key, timestamp, JSON payload), the WACZ index format.

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::url::Url;
use crate::warc::WarcRecord;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CdxEntry {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub surt: Option<String>,
    #[serde(default)]
    pub timestamp: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mime: String,
    #[serde(default, deserialize_with = "loose::status", skip_serializing_if = "status_is_zero")]
    pub status: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
    #[serde(default, deserialize_with = "loose::count", skip_serializing_if = "is_zero")]
    pub length: u64,
    #[serde(default, deserialize_with = "loose::count", skip_serializing_if = "is_zero")]
    pub offset: u64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub filename: String,
    #[serde(rename = "recordDigest", default, skip_serializing_if = "Option::is_none")]
    pub record_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub referrer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

fn status_is_zero(value: &u16) -> bool {
    *value == 0
}

/// CDX writers disagree on whether numbers are strings, so accept both.
mod loose {
    use serde::{Deserialize, Deserializer};

    pub fn count<'de, D: Deserializer<'de>>(de: D) -> Result<u64, D::Error> {
        let value = serde_json::Value::deserialize(de)?;
        Ok(match value {
            serde_json::Value::Number(n) => n.as_u64().unwrap_or(0),
            serde_json::Value::String(s) => s.trim().parse().unwrap_or(0),
            _ => 0,
        })
    }

    pub fn status<'de, D: Deserializer<'de>>(de: D) -> Result<u16, D::Error> {
        let value = serde_json::Value::deserialize(de)?;
        Ok(match value {
            serde_json::Value::Number(n) => n.as_u64().unwrap_or(0) as u16,
            serde_json::Value::String(s) => s.trim().parse().unwrap_or(0),
            _ => 0,
        })
    }
}

impl CdxEntry {
    pub fn surt_key(&self) -> String {
        match &self.surt {
            Some(value) => value.clone(),
            None => Url::parse(&self.url).map(|u| u.surt()).unwrap_or_else(|_| self.url.clone()),
        }
    }

    /// One CDXJ line, newline terminated.
    pub fn to_line(&self) -> String {
        let mut payload = self.clone();
        payload.surt = None;
        let json = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string());
        format!("{} {} {}\n", self.surt_key(), self.timestamp, json)
    }

    pub fn parse(line: &str) -> Result<CdxEntry> {
        let mut parts = line.trim_end().splitn(3, ' ');
        let surt = parts.next().unwrap_or("").to_string();
        let timestamp = parts.next().unwrap_or("").to_string();
        let json = parts.next().unwrap_or("").to_string();
        if timestamp.is_empty() || json.is_empty() {
            return Err(Error::Invalid(format!("malformed cdx line: {}", line)));
        }
        let mut entry: CdxEntry = serde_json::from_str(&json)?;
        entry.surt = Some(surt);
        if entry.timestamp.is_empty() {
            entry.timestamp = timestamp;
        }
        Ok(entry)
    }

    /// Builds an index entry from a WARC record written at `offset` inside `filename`.
    pub fn from_record(filename: &str, record: &WarcRecord) -> Option<CdxEntry> {
        let uri = record.target_uri().to_string();
        if uri.is_empty() || uri.starts_with("dns:") {
            return None;
        }
        let http = record.http()?;
        let date = record.date()?;
        let digest = record.payload_digest().map(|s| s.to_string());
        Some(CdxEntry {
            surt: Url::parse(&uri).ok().map(|u| u.surt()),
            timestamp: date.timestamp14(),
            url: uri,
            mime: http.mime(),
            status: http.status,
            digest,
            length: record.length,
            offset: record.offset,
            filename: filename.to_string(),
            record_digest: Some(format!("sha256:{}", record.sha256())),
            referrer: record.header("WARC-Referrer").map(|s| s.to_string()),
            title: None,
        })
    }

    pub fn is_html(&self) -> bool {
        crate::url::is_html_mime(&self.mime)
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct UrlSummary {
    pub url: String,
    pub snapshots: usize,
    pub first: String,
    pub last: String,
    pub status: u16,
    pub mime: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_wacz_cdx_line() {
        let line = "app,ai-league)/learn 20261122120751 {\"url\": \"https://ai-league.app/learn\", \"mime\": \"text/html\", \"status\": \"200\", \"digest\": \"sha1:UEQP4HTXZAPVGD5RZUZVWP5KSL7EGSCM\", \"length\": \"2042\", \"offset\": \"0\", \"filename\": \"browser-capture-20261122.warc.gz\", \"recordDigest\": \"sha256:1f62b889e9a6c73c900cef612c5f4c5683b23ecbc2f41942585029b2d1bc4336\"}";
        let entry = CdxEntry::parse(line).unwrap();
        assert_eq!(entry.url, "https://ai-league.app/learn");
        assert_eq!(entry.status, 200);
        assert_eq!(entry.offset, 0);
        assert_eq!(entry.mime, "text/html");
        let round_trip = CdxEntry::parse(&entry.to_line()).unwrap();
        assert_eq!(round_trip.url, entry.url);
        assert_eq!(round_trip.timestamp, entry.timestamp);
    }
}
