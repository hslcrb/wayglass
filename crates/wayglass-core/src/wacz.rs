//! WACZ 1.1.1 packaging: datapackage, CDXJ index, pages metadata and digests.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::cdxj::CdxEntry;
use crate::error::{Error, Result};
use crate::util::{hex_lower, human_bytes, now_iso, sha256_raw, uuid, DateTime};
use crate::warc::{WarcReader, WarcRecord};

pub const WACZ_VERSION: &str = "1.1.1";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WaczResource {
    pub name: String,
    pub path: String,
    pub hash: String,
    pub bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DataPackage {
    pub profile: String,
    #[serde(default)]
    pub wacz_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub main_page_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub software: Option<String>,
    #[serde(default)]
    pub resources: Vec<WaczResource>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DataPackageDigest {
    pub path: String,
    pub hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signed_data: Option<serde_json::Value>,
}

#[derive(Clone, Debug, Serialize)]
pub struct BuildReport {
    pub path: String,
    pub bytes: u64,
    pub pretty_bytes: String,
    pub pages: usize,
    pub resources: usize,
    pub warc_files: Vec<String>,
    pub sha256: String,
    pub created: String,
}

/// Streams a WARC file (gzip or plain) record by record.
pub fn open_warc_bytes(path: &Path) -> Result<Box<dyn BufRead>> {
    let file = File::open(path)?;
    let mut probe = BufReader::new(file);
    let magic = {
        use std::io::BufRead as _;
        probe.fill_buf()?;
        let buf = probe.buffer();
        if buf.len() >= 2 {
            [buf[0], buf[1]]
        } else {
            [0, 0]
        }
    };
    if magic == [0x1f, 0x8b] {
        Ok(Box::new(BufReader::new(flate2::read::MultiGzDecoder::new(probe))))
    } else {
        Ok(Box::new(probe))
    }
}

/// Indexes a WARC file: gives back the entries and the page titles it found.
pub fn index_warc(path: &Path, filename: &str) -> Result<(Vec<CdxEntry>, BTreeMap<String, String>)> {
    let reader = open_warc_bytes(path)?;
    index_warc_reader(reader, filename)
}

pub fn index_warc_reader(reader: Box<dyn BufRead>, filename: &str) -> Result<(Vec<CdxEntry>, BTreeMap<String, String>)> {
    let mut warc = WarcReader::new(reader);
    let mut entries = Vec::new();
    let mut titles: BTreeMap<String, String> = BTreeMap::new();
    while let Some(record) = warc.next_record()? {
        if let Some(entry) = CdxEntry::from_record(filename, &record) {
            if entry.is_html() && entry.status == 200 {
                if let Some(title) = extract_title(&record) {
                    if !title.is_empty() {
                        titles.insert(format!("{}|{}", entry.timestamp, entry.url), title.clone());
                    }
                }
            }
            entries.push(entry);
        }
    }
    Ok((entries, titles))
}

fn extract_title(record: &WarcRecord) -> Option<String> {
    let http = record.http()?;
    if !crate::url::is_html_mime(&http.mime()) {
        return None;
    }
    let text = String::from_utf8_lossy(&http.body).to_string();
    let lower = text.to_ascii_lowercase();
    let start = lower.find("<title")?;
    let after = lower[start..].find('>')? + start + 1;
    let end = lower[after..].find("</title>")? + after;
    let title = text[after..end].trim().replace(['\n', '\r', '\t'], " ");
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty() {
        None
    } else if title.chars().count() > 200 {
        Some(title.chars().take(200).collect())
    } else {
        Some(title)
    }
}

#[derive(Default)]
pub struct WaczBuilder {
    pub title: Option<String>,
    pub description: Option<String>,
    pub main_page_url: Option<String>,
    warcs: Vec<PathBuf>,
}

impl WaczBuilder {
    pub fn new(title: impl Into<String>, description: impl Into<String>) -> Self {
        WaczBuilder {
            title: Some(title.into()),
            description: Some(description.into()),
            main_page_url: None,
            warcs: Vec::new(),
        }
    }

    pub fn add_warc(mut self, path: impl Into<PathBuf>) -> Self {
        self.warcs.push(path.into());
        self
    }

    pub fn main_page(mut self, url: impl Into<String>) -> Self {
        self.main_page_url = Some(url.into());
        self
    }

    /// Packages the added WARC files into a WACZ at `out`.
    pub fn build(self, out: &Path, software: &str) -> Result<BuildReport> {
        if self.warcs.is_empty() {
            return Err(Error::Invalid("nothing to package: no WARC files were captured".into()));
        }
        if let Some(parent) = out.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let tmp_path = out.with_extension("wacz.part");
        let file = File::create(&tmp_path)?;
        let mut zip = ZipWriter::new(file);
        let stored = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Stored)
            .large_file(true);
        let deflated = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .large_file(true);

        let mut resources: Vec<WaczResource> = Vec::new();
        let mut all_entries: Vec<CdxEntry> = Vec::new();
        let mut titles: BTreeMap<String, String> = BTreeMap::new();
        let mut warc_names: Vec<String> = Vec::new();

        for path in &self.warcs {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .ok_or_else(|| Error::Invalid(format!("bad warc path: {}", path.display())))?;
            let mut bytes = Vec::new();
            File::open(path)?.read_to_end(&mut bytes)?;
            let hash = format!("sha256:{}", hex_lower(&sha256_raw(&bytes)));
            zip.start_file(format!("archive/{}", name), stored)?;
            zip.write_all(&bytes)?;
            resources.push(WaczResource {
                name: name.clone(),
                path: format!("archive/{}", name),
                hash,
                bytes: bytes.len() as u64,
                title: None,
            });
            let (entries, page_titles) = index_warc(path, &name)?;
            titles.extend(page_titles);
            all_entries.extend(entries);
            warc_names.push(name);
        }

        all_entries.sort_by(|a, b| {
            a.timestamp
                .cmp(&b.timestamp)
                .then_with(|| a.url.cmp(&b.url))
        });
        let wacz_version = WACZ_VERSION.to_string();
        let out_dir = out.parent().map(|p| p.to_path_buf()).unwrap_or_default();
        let index_path = out_dir.join(format!(".wayglass-index-{}.cdx.gz", uuid()));
        {
            let index_file = File::create(&index_path)?;
            let mut encoder = flate2::write::GzEncoder::new(index_file, flate2::Compression::fast());
            for entry in &all_entries {
                encoder.write_all(entry.to_line().as_bytes())?;
            }
            encoder.finish()?;
        }
        let index_bytes = std::fs::read(&index_path)?;
        zip.start_file("indexes/index.cdx.gz", stored)?;
        zip.write_all(&index_bytes)?;
        resources.push(WaczResource {
            name: "index.cdx.gz".into(),
            path: "indexes/index.cdx.gz".into(),
            hash: format!("sha256:{}", hex_lower(&sha256_raw(&index_bytes))),
            bytes: index_bytes.len() as u64,
            title: None,
        });
        let _ = std::fs::remove_file(&index_path);

        let mut pages = String::new();
        let pages_header = serde_json::json!({
            "format": "json-pages-1.0",
            "id": "pages",
            "title": self.title.clone().unwrap_or_else(|| "Pages".into()),
        });
        pages.push_str(&serde_json::to_string(&pages_header)?);
        pages.push('\n');
        let mut page_count = 0usize;
        let mut seen: BTreeMap<(String, String), ()> = BTreeMap::new();
        for entry in &all_entries {
            if !entry.is_html() || entry.status != 200 {
                continue;
            }
            if seen.insert((entry.timestamp.clone(), entry.url.clone()), ()).is_some() {
                continue;
            }
            let title = titles
                .get(&format!("{}|{}", entry.timestamp, entry.url))
                .cloned()
                .unwrap_or_else(|| entry.url.clone());
            let row = serde_json::json!({
                "url": entry.url,
                "title": title,
                "ts": DateTime::parse(&entry.timestamp).map(|d| d.iso8601()).unwrap_or_else(|| entry.timestamp.clone()),
                "id": uuid().replace('-', "")[..22].to_string(),
            });
            pages.push_str(&serde_json::to_string(&row)?);
            pages.push('\n');
            page_count += 1;
        }
        let pages_bytes = pages.into_bytes();
        zip.start_file("pages/pages.jsonl", deflated)?;
        zip.write_all(&pages_bytes)?;
        resources.push(WaczResource {
            name: "pages.jsonl".into(),
            path: "pages/pages.jsonl".into(),
            hash: format!("sha256:{}", hex_lower(&sha256_raw(&pages_bytes))),
            bytes: pages_bytes.len() as u64,
            title: None,
        });

        let created = now_iso();
        let datapackage = DataPackage {
            profile: "data-package".into(),
            wacz_version: Some(wacz_version),
            title: self.title.clone(),
            description: self.description.clone(),
            created: Some(created.clone()),
            main_page_url: self.main_page_url.clone(),
            software: Some(software.to_string()),
            resources: resources.clone(),
        };
        let datapackage_bytes = serde_json::to_vec_pretty(&datapackage)?;
        zip.start_file("datapackage.json", deflated)?;
        zip.write_all(&datapackage_bytes)?;
        let digest = DataPackageDigest {
            path: "datapackage.json".into(),
            hash: format!("sha256:{}", hex_lower(&sha256_raw(&datapackage_bytes))),
            signed_data: None,
        };
        let digest_bytes = serde_json::to_vec_pretty(&digest)?;
        zip.start_file("datapackage-digest.json", deflated)?;
        zip.write_all(&digest_bytes)?;
        zip.finish()?;

        if out.exists() {
            std::fs::remove_file(out)?;
        }
        std::fs::rename(&tmp_path, out)?;

        let mut out_bytes = Vec::new();
        File::open(out)?.read_to_end(&mut out_bytes)?;
        Ok(BuildReport {
            path: out.display().to_string(),
            bytes: out_bytes.len() as u64,
            pretty_bytes: human_bytes(out_bytes.len() as u64),
            pages: page_count,
            resources: resources.len(),
            warc_files: warc_names,
            sha256: hex_lower(&sha256_raw(&out_bytes)),
            created,
        })
    }
}

pub fn read_datapackage(zip: &mut ZipArchive<File>) -> Result<Option<DataPackage>> {
    let mut text = String::new();
    match zip.by_name("datapackage.json") {
        Ok(mut file) => {
            file.read_to_string(&mut text)?;
        }
        Err(_) => return Ok(None),
    }
    let package: DataPackage = serde_json::from_str(&text)?;
    Ok(Some(package))
}

pub fn read_digest(zip: &mut ZipArchive<File>) -> Result<Option<DataPackageDigest>> {
    let mut text = String::new();
    match zip.by_name("datapackage-digest.json") {
        Ok(mut file) => {
            file.read_to_string(&mut text)?;
        }
        Err(_) => return Ok(None),
    }
    Ok(Some(serde_json::from_str(&text)?))
}

pub fn read_string(zip: &mut ZipArchive<File>, name: &str) -> Result<String> {
    let mut file = zip.by_name(name)?;
    let mut out = String::new();
    file.read_to_string(&mut out)?;
    Ok(out)
}

pub fn read_member(zip: &mut ZipArchive<File>, name: &str) -> Result<Vec<u8>> {
    let mut file = zip.by_name(name)?;
    let mut out = Vec::new();
    file.read_to_end(&mut out)?;
    Ok(out)
}

pub fn read_index(zip: &mut ZipArchive<File>) -> Result<Vec<CdxEntry>> {
    let names = ["indexes/index.cdx.gz", "indexes/index.cdx", "index.cdx.gz", "index.cdx"];
    let mut raw: Option<Vec<u8>> = None;
    for name in names {
        if let Ok(mut file) = zip.by_name(name) {
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes)?;
            let text = if bytes.starts_with(&[0x1f, 0x8b]) {
                let mut decoder = flate2::read::MultiGzDecoder::new(&bytes[..]);
                let mut out = Vec::new();
                decoder.read_to_end(&mut out)?;
                out
            } else {
                bytes
            };
            raw = Some(text);
            break;
        }
    }
    let raw = raw.ok_or_else(|| Error::Invalid("archive has no CDX index".into()))?;
    let text = String::from_utf8_lossy(&raw);
    let mut entries = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        match CdxEntry::parse(line) {
            Ok(entry) => entries.push(entry),
            Err(_) => continue,
        }
    }
    Ok(entries)
}
