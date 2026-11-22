//! Opening a WACZ/WARC archive, looking things up and reading records back.

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;
use zip::ZipArchive;

use crate::cdxj::{CdxEntry, UrlSummary};
use crate::error::{Error, Result};
use crate::url::{is_html_mime, Url};
use crate::util::{hex_lower, human_bytes, sha256_raw, DateTime};
use crate::wacz::{
    index_warc, index_warc_reader, open_warc_bytes, read_datapackage, read_digest, read_index, read_member,
    WaczResource, WACZ_VERSION,
};
use crate::warc::{HttpMessage, WarcReader, WarcRecord};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ArchiveKind {
    Wacz,
    Warc,
}

#[derive(Clone, Debug, Serialize)]
pub struct PageEntry {
    pub url: String,
    pub title: String,
    pub ts: String,
    pub timestamp: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct ArchiveInfo {
    pub path: String,
    pub kind: ArchiveKind,
    pub title: Option<String>,
    pub description: Option<String>,
    pub wacz_version: Option<String>,
    pub created: Option<String>,
    pub software: Option<String>,
    pub main_page_url: Option<String>,
    pub size_bytes: u64,
    pub pretty_size: String,
    pub snapshots: usize,
    pub urls: usize,
    pub pages: usize,
    pub resources: usize,
    pub earliest: Option<String>,
    pub latest: Option<String>,
    pub index_rebuilt: bool,
}

#[derive(Clone, Debug)]
enum MemberSource {
    Zip(String),
    File(PathBuf),
}

pub struct Archive {
    pub path: PathBuf,
    kind: ArchiveKind,
    title: Option<String>,
    description: Option<String>,
    wacz_version: Option<String>,
    created: Option<String>,
    software: Option<String>,
    main_page_url: Option<String>,
    size_bytes: u64,
    pub resources: Vec<WaczResource>,
    entries: Vec<CdxEntry>,
    pages: Vec<PageEntry>,
    members: HashMap<String, MemberSource>,
    extracted: Mutex<HashMap<String, PathBuf>>,
    temp_dir: PathBuf,
    index_rebuilt: bool,
}

impl Drop for Archive {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.temp_dir);
    }
}

impl Archive {
    pub fn open(path: impl AsRef<Path>) -> Result<Archive> {
        let path = path.as_ref().to_path_buf();
        if !path.exists() {
            return Err(Error::NotFound(format!("archive not found: {}", path.display())));
        }
        let size_bytes = std::fs::metadata(&path)?.len();
        let temp_dir = std::env::temp_dir().join(format!(
            "wayglass-{}-{}",
            std::process::id(),
            crate::util::file_stamp()
        ));
        std::fs::create_dir_all(&temp_dir)?;

        let mut probe = [0u8; 4];
        {
            let mut file = File::open(&path)?;
            let read = file.read(&mut probe)?;
            if read < 2 {
                return Err(Error::Invalid(format!("archive is too small: {}", path.display())));
            }
        }
        let looks_zip = probe[0] == b'P' && probe[1] == b'K';
        if looks_zip {
            let mut archive = Archive {
                path: path.clone(),
                kind: ArchiveKind::Wacz,
                title: None,
                description: None,
                wacz_version: None,
                created: None,
                software: None,
                main_page_url: None,
                size_bytes,
                resources: Vec::new(),
                entries: Vec::new(),
                pages: Vec::new(),
                members: HashMap::new(),
                extracted: Mutex::new(HashMap::new()),
                temp_dir,
                index_rebuilt: false,
            };
            archive.load_wacz()?;
            Ok(archive)
        } else {
            let mut archive = Archive {
                path: path.clone(),
                kind: ArchiveKind::Warc,
                title: Some(
                    path.file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "WARC".into()),
                ),
                description: None,
                wacz_version: None,
                created: None,
                software: None,
                main_page_url: None,
                size_bytes,
                resources: Vec::new(),
                entries: Vec::new(),
                pages: Vec::new(),
                members: HashMap::new(),
                extracted: Mutex::new(HashMap::new()),
                temp_dir,
                index_rebuilt: false,
            };
            archive.load_warc()?;
            Ok(archive)
        }
    }

    fn load_wacz(&mut self) -> Result<()> {
        let mut zip = ZipArchive::new(File::open(&self.path)?)?;
        let package = read_datapackage(&mut zip)?;
        if let Some(package) = &package {
            self.title = package.title.clone();
            self.description = package.description.clone();
            self.wacz_version = package.wacz_version.clone();
            self.created = package.created.clone();
            self.software = package.software.clone();
            self.main_page_url = package.main_page_url.clone();
            self.resources = package.resources.clone();
            for resource in &package.resources {
                let lower = resource.path.to_ascii_lowercase();
                if lower.starts_with("archive/") && (lower.ends_with(".warc") || lower.ends_with(".warc.gz")) {
                    let name = resource
                        .path
                        .rsplit('/')
                        .next()
                        .unwrap_or(&resource.path)
                        .to_string();
                    self.members.insert(name, MemberSource::Zip(resource.path.clone()));
                }
            }
        }
        self.entries = read_index(&mut zip)?;
        if let Ok(pages) = read_member(&mut zip, "pages/pages.jsonl") {
            let text = String::from_utf8_lossy(&pages);
            for line in text.lines().skip(1) {
                let line = line.trim();
                if line.is_empty() {
                    continue;
                }
                if let Ok(value) = serde_json::from_str::<serde_json::Value>(line) {
                    let url = value.get("url").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    if url.is_empty() {
                        continue;
                    }
                    let title = value.get("title").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    let ts = value.get("ts").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    let timestamp = DateTime::parse(&ts).map(|d| d.timestamp14()).unwrap_or_default();
                    self.pages.push(PageEntry { url, title, ts, timestamp });
                }
            }
        }
        if self.pages.is_empty() {
            self.pages = self.entries.iter().filter(|e| e.is_html() && e.status == 200).map(|e| PageEntry {
                url: e.url.clone(),
                title: e.title.clone().unwrap_or_else(|| e.url.clone()),
                ts: DateTime::parse(&e.timestamp).map(|d| d.iso8601()).unwrap_or_default(),
                timestamp: e.timestamp.clone(),
            }).collect();
        }
        if self.entries.is_empty() {
            return Err(Error::Invalid("archive index is empty".into()));
        }
        if !self.index_lines_up() {
            self.rebuild_index()?;
        }
        Ok(())
    }

    fn load_warc(&mut self) -> Result<()> {
        let filename = self
            .path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "archive.warc".into());
        let plain = self.temp_dir.join("warc-plain");
        extract_plain(&self.path, &plain)?;
        self.members.insert(filename.clone(), MemberSource::File(plain.clone()));
        let (entries, titles) = index_warc(&plain, &filename)?;
        let mut pages: Vec<PageEntry> = Vec::new();
        for entry in &entries {
            if entry.is_html() && entry.status == 200 {
                let title = titles
                    .get(&format!("{}|{}", entry.timestamp, entry.url))
                    .cloned()
                    .unwrap_or_else(|| entry.url.clone());
                pages.push(PageEntry {
                    url: entry.url.clone(),
                    title,
                    ts: DateTime::parse(&entry.timestamp).map(|d| d.iso8601()).unwrap_or_default(),
                    timestamp: entry.timestamp.clone(),
                });
            }
        }
        self.pages = pages;
        self.entries = entries;
        if self.entries.is_empty() {
            return Err(Error::Invalid("no replayable records found in this WARC".into()));
        }
        Ok(())
    }

    pub fn kind(&self) -> ArchiveKind {
        self.kind
    }

    /// True when the packaged index was regenerated because it did not line up.
    pub fn index_rebuilt(&self) -> bool {
        self.index_rebuilt
    }

    /// Samples index entries to see whether the recorded offsets really hold records.
    fn index_lines_up(&self) -> bool {
        if self.entries.is_empty() {
            return false;
        }
        let step = (self.entries.len() / 12).max(1);
        let mut checked = 0usize;
        let mut good = 0usize;
        for entry in self.entries.iter().step_by(step) {
            checked += 1;
            match self.record(entry) {
                Ok(record) => {
                    if record.target_uri() == entry.url {
                        good += 1;
                    }
                }
                Err(_) => {}
            }
            if checked >= 12 {
                break;
            }
        }
        checked > 0 && good * 10 >= checked * 9
    }

    /// Rebuilds the index by walking the WARC members, for archives whose
    /// packaged index has bad offsets.
    fn rebuild_index(&mut self) -> Result<()> {
        let members: Vec<(String, MemberSource)> = self.members.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        if members.is_empty() {
            return Ok(());
        }
        let mut entries: Vec<CdxEntry> = Vec::new();
        let mut titles: HashMap<String, String> = HashMap::new();
        for (filename, _) in members {
            let path = self.warc_file(&filename)?;
            let (found, found_titles) = index_warc(&path, &filename)?;
            entries.extend(found);
            titles.extend(found_titles);
        }
        if entries.is_empty() {
            return Ok(());
        }
        entries.sort_by(|a, b| a.timestamp.cmp(&b.timestamp).then_with(|| a.url.cmp(&b.url)));
        if !self.pages.is_empty() {
            for page in self.pages.iter_mut() {
                if let Some(title) = titles.get(&format!("{}|{}", page.timestamp, page.url)) {
                    page.title = title.clone();
                }
            }
        }
        self.entries = entries;
        self.index_rebuilt = true;
        Ok(())
    }

    pub fn entries(&self) -> &[CdxEntry] {
        &self.entries
    }

    pub fn pages(&self) -> &[PageEntry] {
        &self.pages
    }

    pub fn info(&self) -> ArchiveInfo {
        let mut urls: Vec<&str> = self.entries.iter().map(|e| e.url.as_str()).collect();
        urls.sort_unstable();
        urls.dedup();
        let earliest = self.entries.iter().map(|e| e.timestamp.clone()).min();
        let latest = self.entries.iter().map(|e| e.timestamp.clone()).max();
        ArchiveInfo {
            path: self.path.display().to_string(),
            kind: self.kind,
            title: self.title.clone(),
            description: self.description.clone(),
            wacz_version: self.wacz_version.clone().or_else(|| {
                if self.kind == ArchiveKind::Wacz {
                    Some(WACZ_VERSION.to_string())
                } else {
                    None
                }
            }),
            created: self.created.clone(),
            software: self.software.clone(),
            main_page_url: self.main_page_url.clone(),
            size_bytes: self.size_bytes,
            pretty_size: human_bytes(self.size_bytes),
            snapshots: self.entries.len(),
            urls: urls.len(),
            pages: self.pages.len(),
            resources: self.resources.len(),
            earliest,
            latest,
            index_rebuilt: self.index_rebuilt,
        }
    }

    pub fn main_page(&self) -> Option<&PageEntry> {
        if let Some(url) = &self.main_page_url {
            if let Some(page) = self.pages.iter().find(|p| &p.url == url) {
                return Some(page);
            }
        }
        self.pages.first()
    }

    /// All snapshots recorded for exactly this url, oldest first.
    pub fn snapshots_for(&self, url: &str) -> Vec<CdxEntry> {
        let target = Url::parse(url).map(|u| u.as_str()).unwrap_or_else(|_| url.to_string());
        let mut out: Vec<CdxEntry> = self
            .entries
            .iter()
            .filter(|e| e.url == target || e.url == url)
            .cloned()
            .collect();
        out.sort_by(|a, b| a.timestamp.cmp(&b.timestamp));
        out
    }

    /// Captures for a url, optionally at a specific time (closest at or before it).
    pub fn find(&self, url: &str, timestamp: Option<&str>) -> Option<CdxEntry> {
        let candidates = self.snapshots_for(url);
        if candidates.is_empty() {
            return None;
        }
        match timestamp {
            None => candidates.last().cloned(),
            Some(ts) => {
                let wanted = DateTime::parse(ts).map(|d| d.timestamp14()).unwrap_or_else(|| ts.to_string());
                let exact = candidates.iter().find(|e| e.timestamp == wanted);
                if let Some(hit) = exact {
                    return Some(hit.clone());
                }
                let before = candidates
                    .iter()
                    .filter(|e| e.timestamp <= wanted)
                    .max_by(|a, b| a.timestamp.cmp(&b.timestamp));
                before.cloned().or_else(|| candidates.first().cloned())
            }
        }
    }

    pub fn search(&self, query: &str, limit: usize) -> Vec<UrlSummary> {
        let needle = query.trim().to_ascii_lowercase();
        let mut grouped: HashMap<String, UrlSummary> = HashMap::new();
        for entry in &self.entries {
            if !needle.is_empty() && !entry.url.to_ascii_lowercase().contains(&needle) {
                continue;
            }
            let summary = grouped.entry(entry.url.clone()).or_insert_with(|| UrlSummary {
                url: entry.url.clone(),
                snapshots: 0,
                first: entry.timestamp.clone(),
                last: entry.timestamp.clone(),
                status: entry.status,
                mime: entry.mime.clone(),
            });
            summary.snapshots += 1;
            if entry.timestamp < summary.first {
                summary.first = entry.timestamp.clone();
            }
            if entry.timestamp >= summary.last {
                summary.last = entry.timestamp.clone();
                summary.status = entry.status;
                summary.mime = entry.mime.clone();
            }
        }
        let mut out: Vec<UrlSummary> = grouped.into_values().collect();
        out.sort_by(|a, b| b.last.cmp(&a.last));
        if limit > 0 && out.len() > limit {
            out.truncate(limit);
        }
        out
    }

    pub fn urls(&self) -> Vec<UrlSummary> {
        self.search("", 0)
    }

    pub fn timeline(&self, filter: Option<&str>) -> Vec<CdxEntry> {
        let mut out: Vec<CdxEntry> = match filter {
            Some(text) if !text.trim().is_empty() => {
                let needle = text.trim().to_ascii_lowercase();
                self.entries
                    .iter()
                    .filter(|e| e.url.to_ascii_lowercase().contains(&needle))
                    .cloned()
                    .collect()
            }
            _ => self.entries.clone(),
        };
        out.sort_by(|a, b| a.timestamp.cmp(&b.timestamp).then_with(|| a.url.cmp(&b.url)));
        out
    }

    fn warc_file(&self, filename: &str) -> Result<PathBuf> {
        if filename.is_empty() {
            return Err(Error::Invalid("index entry has no warc filename".into()));
        }
        if let Ok(cache) = self.extracted.lock() {
            if let Some(path) = cache.get(filename) {
                return Ok(path.clone());
            }
        }
        let source = self
            .members
            .get(filename)
            .cloned()
            .or_else(|| {
                // Index entries sometimes carry a bare name while resources use a path.
                self.members
                    .iter()
                    .find(|(name, _)| name.ends_with(filename) || filename.ends_with(name.as_str()))
                    .map(|(_, source)| source.clone())
            })
            .ok_or_else(|| Error::Invalid(format!("warc `{}` is missing from the archive", filename)))?;
        let plain = self.temp_dir.join(format!("{}.plain", sanitize_filename(filename)));
        match source {
            MemberSource::File(path) => {
                if path != plain {
                    extract_plain(&path, &plain)?;
                }
            }
            MemberSource::Zip(member) => {
                let mut zip = ZipArchive::new(File::open(&self.path)?)?;
                let mut file = zip.by_name(&member)?;
                let mut out = OpenOptions::new().create(true).write(true).truncate(true).open(&plain)?;
                if member.ends_with(".gz") {
                    let mut raw = Vec::new();
                    file.read_to_end(&mut raw)?;
                    let mut decoder = flate2::read::MultiGzDecoder::new(&raw[..]);
                    std::io::copy(&mut decoder, &mut out)?;
                } else {
                    std::io::copy(&mut file, &mut out)?;
                }
                out.flush()?;
            }
        }
        if let Ok(mut cache) = self.extracted.lock() {
            cache.insert(filename.to_string(), plain.clone());
        }
        Ok(plain)
    }

    pub fn record(&self, entry: &CdxEntry) -> Result<WarcRecord> {
        let path = self.warc_file(&entry.filename)?;
        let mut file = File::open(&path)?;
        file.seek(SeekFrom::Start(entry.offset))?;
        let mut reader = WarcReader::new(BufReader::new(file));
        let record = reader
            .next_record()?
            .ok_or_else(|| Error::Invalid(format!("no record at offset {} in {}", entry.offset, entry.filename)))?;
        Ok(record)
    }

    pub fn body(&self, entry: &CdxEntry) -> Result<(WarcRecord, HttpMessage)> {
        let record = self.record(entry)?;
        let http = record
            .http()
            .ok_or_else(|| Error::Invalid(format!("`{}` is not an HTTP response record", entry.url)))?;
        Ok((record, http))
    }

    pub fn read_member_named(&self, name: &str) -> Result<Vec<u8>> {
        let mut zip = ZipArchive::new(File::open(&self.path)?)?;
        read_member(&mut zip, name)
    }

    pub fn validate(&self) -> Result<ValidationReport> {
        let mut checks: Vec<Check> = Vec::new();
        let mut issues: Vec<String> = Vec::new();

        if self.kind == ArchiveKind::Wacz {
            let mut zip = ZipArchive::new(File::open(&self.path)?)?;
            let has_package = zip.by_name("datapackage.json").is_ok();
            checks.push(Check {
                name: "datapackage.json".into(),
                ok: has_package,
                detail: if has_package { "present".into() } else { "missing".into() },
            });
            if !has_package {
                issues.push("datapackage.json is missing".into());
            }
            let version = read_datapackage(&mut zip)?.and_then(|p| p.wacz_version);
            let version_ok = version.as_deref() == Some(WACZ_VERSION) || version.as_deref().map(|v| v.starts_with("1.1")).unwrap_or(false);
            checks.push(Check {
                name: "wacz_version".into(),
                ok: version_ok,
                detail: version.clone().unwrap_or_else(|| "missing".into()),
            });
            if !version_ok {
                issues.push(format!("unexpected wacz version: {:?}", version));
            }
            let digest = read_digest(&mut zip)?;
            if let Some(digest) = digest {
                let data = read_member(&mut zip, "datapackage.json")?;
                let actual = format!("sha256:{}", hex_lower(&sha256_raw(&data)));
                let ok = actual == digest.hash;
                checks.push(Check {
                    name: "datapackage digest".into(),
                    ok,
                    detail: if ok { "matches".into() } else { format!("expected {}, got {}", digest.hash, actual) },
                });
                if !ok {
                    issues.push("datapackage-digest.json does not match datapackage.json".into());
                }
            } else {
                checks.push(Check { name: "datapackage digest".into(), ok: false, detail: "missing".into() });
                issues.push("datapackage-digest.json is missing".into());
            }
            for resource in &self.resources {
                match zip.by_name(&resource.path) {
                    Ok(mut file) => {
                        let mut data = Vec::new();
                        file.read_to_end(&mut data)?;
                        let hash = format!("sha256:{}", hex_lower(&sha256_raw(&data)));
                        let ok = hash == resource.hash && data.len() as u64 == resource.bytes;
                        if !ok {
                            issues.push(format!("resource {} does not match its recorded hash or size", resource.path));
                        }
                        checks.push(Check {
                            name: format!("resource {}", resource.path),
                            ok,
                            detail: format!("{} / {}", human_bytes(data.len() as u64), hash),
                        });
                    }
                    Err(_) => {
                        issues.push(format!("resource {} is missing from the zip", resource.path));
                        checks.push(Check { name: format!("resource {}", resource.path), ok: false, detail: "missing".into() });
                    }
                }
            }
        }

        let index_ok = !self.entries.is_empty();
        checks.push(Check {
            name: "cdx index".into(),
            ok: index_ok,
            detail: format!("{} entries", self.entries.len()),
        });
        if !index_ok {
            issues.push("index contains no entries".into());
        }

        let mut records_checked = 0usize;
        let mut missing = 0usize;
        for entry in &self.entries {
            match self.record(entry) {
                Ok(record) => {
                    records_checked += 1;
                    if record.target_uri() != entry.url {
                        issues.push(format!("record at {} points at `{}` instead of `{}`", entry.offset, record.target_uri(), entry.url));
                    }
                }
                Err(err) => {
                    missing += 1;
                    if issues.len() < 40 {
                        issues.push(format!("{}: {}", entry.url, err));
                    }
                }
            }
        }
        checks.push(Check {
            name: "records readable".into(),
            ok: missing == 0 && records_checked == self.entries.len(),
            detail: format!("{} readable, {} unreadable", records_checked, missing),
        });

        let pages_ok = !self.pages.is_empty();
        checks.push(Check {
            name: "pages".into(),
            ok: pages_ok,
            detail: format!("{} pages", self.pages.len()),
        });

        let ok = checks.iter().all(|c| c.ok);
        Ok(ValidationReport {
            path: self.path.display().to_string(),
            ok,
            checks,
            issues,
            entries: self.entries.len(),
        })
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Check {
    pub name: String,
    pub ok: bool,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct ValidationReport {
    pub path: String,
    pub ok: bool,
    pub checks: Vec<Check>,
    pub issues: Vec<String>,
    pub entries: usize,
}

fn sanitize_filename(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' { c } else { '_' })
        .collect()
}

/// Copies a WARC (gzip or plain) into a plain file.
pub fn extract_plain(source: &Path, target: &Path) -> Result<()> {
    let mut reader = open_warc_bytes(source)?;
    let mut out = OpenOptions::new().create(true).write(true).truncate(true).open(target)?;
    std::io::copy(&mut reader, &mut out)?;
    out.flush()?;
    Ok(())
}

/// Convenience helper for tests and the CLI: index a warc without opening an Archive.
pub fn quick_index(path: &Path) -> Result<Vec<CdxEntry>> {
    let reader = open_warc_bytes(path)?;
    let filename = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    Ok(index_warc_reader(reader, &filename)?.0)
}

/// True when the path looks like a WACZ/WARC we can open.
pub fn is_supported(path: &Path) -> bool {
    let name = path.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    name.ends_with(".wacz") || name.ends_with(".warc") || name.ends_with(".warc.gz") || name.ends_with(".warcs")
}

pub fn html_pages_only(entries: &[CdxEntry]) -> Vec<&CdxEntry> {
    entries.iter().filter(|e| is_html_mime(&e.mime)).collect()
}
