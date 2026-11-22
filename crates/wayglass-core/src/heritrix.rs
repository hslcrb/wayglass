//! Runs Heritrix 3.19.0 (with a bundled or system JRE) and packages the result.

use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::error::{Error, Result};
use crate::util::{file_stamp, human_bytes, now_iso};
use crate::wacz::{BuildReport, WaczBuilder};

pub const HERITRIX_VERSION: &str = "3.19.0";

const TEMPLATE: &str = include_str!("../assets/profile-crawler-beans.cxml");

#[derive(Clone, Debug, Serialize)]
pub struct Toolchain {
    pub java: String,
    pub java_version: String,
    pub heritrix_home: String,
    pub heritrix_version: String,
    pub bundled: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct DoctorReport {
    pub ok: bool,
    pub java: Option<Toolchain>,
    pub java_found: bool,
    pub heritrix_found: bool,
    pub searched: Vec<String>,
    pub notes: Vec<String>,
}

fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn java_binary(home: &Path) -> PathBuf {
    let name = if cfg!(windows) { "java.exe" } else { "java" };
    home.join("bin").join(name)
}

fn java_in_path() -> Option<PathBuf> {
    let name = if cfg!(windows) { "java.exe" } else { "java" };
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn java_candidates() -> Vec<(PathBuf, bool)> {
    let mut out: Vec<(PathBuf, bool)> = Vec::new();
    if let Some(home) = std::env::var_os("WAYGLASS_JAVA_HOME") {
        out.push((java_binary(Path::new(&home)), true));
    }
    if let Some(home) = std::env::var_os("JAVA_HOME") {
        out.push((java_binary(Path::new(&home)), false));
    }
    let exe = exe_dir();
    for base in [exe.clone(), exe.join(".."), exe.join("../.."), exe.join("../../..")] {
        out.push((base.join("resources").join("jre").join("bin").join(if cfg!(windows) { "java.exe" } else { "java" }), true));
        out.push((base.join("jre").join("bin").join(if cfg!(windows) { "java.exe" } else { "java" }), true));
    }
    if let Some(path) = java_in_path() {
        out.push((path, false));
    }
    out
}

fn heritrix_candidates() -> Vec<(PathBuf, bool)> {
    let mut out: Vec<(PathBuf, bool)> = Vec::new();
    if let Some(home) = std::env::var_os("WAYGLASS_HERITRIX_HOME") {
        out.push((PathBuf::from(home), true));
    }
    let exe = exe_dir();
    for base in [exe.clone(), exe.join(".."), exe.join("../.."), exe.join("../../..")] {
        let resources = base.join("resources").join("heritrix");
        out.push((resources.clone(), true));
        out.push((resources.join(format!("heritrix-{}", HERITRIX_VERSION)), true));
        out.push((base.join("heritrix"), true));
    }
    // Development checkouts keep the toolchain in the workspace `tools/` directory.
    if let Ok(cwd) = std::env::current_dir() {
        let mut cursor: Option<&Path> = Some(&cwd);
        while let Some(dir) = cursor {
            for candidate in [
                dir.join("tools/heritrix").join(format!("heritrix-{}", HERITRIX_VERSION)),
                dir.join("tools/heritrix"),
            ] {
                if candidate.is_dir() {
                    out.push((candidate, true));
                }
            }
            cursor = dir.parent();
        }
    }
    out
}

fn is_heritrix_home(path: &Path) -> bool {
    let lib = path.join("lib");
    if !lib.is_dir() {
        return false;
    }
    let has_main = std::fs::read_dir(&lib)
        .map(|entries| {
            entries.flatten().any(|entry| {
                let name = entry.file_name().to_string_lossy().to_string();
                name.starts_with("heritrix") && name.ends_with(".jar")
            })
        })
        .unwrap_or(false);
    has_main
}

fn java_version(binary: &Path) -> Option<String> {
    let output = Command::new(binary).arg("-version").output().ok()?;
    let mut text = String::from_utf8_lossy(&output.stderr).to_string();
    text.push_str(&String::from_utf8_lossy(&output.stdout));
    for line in text.lines() {
        let line = line.trim();
        if line.to_ascii_lowercase().contains("version") {
            return Some(line.to_string());
        }
    }
    Some("java present".to_string())
}

/// Finds the java and heritrix pair to use, preferring bundled copies.
pub fn locate() -> Result<Toolchain> {
    let mut notes: Vec<String> = Vec::new();
    let mut java: Option<(PathBuf, bool, String)> = None;
    for (candidate, bundled) in java_candidates() {
        if candidate.is_file() {
            if let Some(version) = java_version(&candidate) {
                java = Some((candidate, bundled, version));
                break;
            }
        }
    }
    let mut heritrix: Option<(PathBuf, bool)> = None;
    for (candidate, bundled) in heritrix_candidates() {
        if is_heritrix_home(&candidate) {
            heritrix = Some((candidate, bundled));
            break;
        }
    }
    let (java_path, java_bundled, version) = java.ok_or_else(|| {
        Error::ToolMissing(
            "no Java runtime found. Set WAYGLASS_JAVA_HOME, or install a JRE, or use a release build that bundles one"
                .into(),
        )
    })?;
    let (heritrix_home, heritrix_bundled) = heritrix.ok_or_else(|| {
        Error::ToolMissing(
            "no Heritrix install found. Set WAYGLASS_HERITRIX_HOME, or use a release build that bundles heritrix-3.19.0"
                .into(),
        )
    })?;
    notes.push(format!("heritrix home: {}", heritrix_home.display()));
    if java_bundled || heritrix_bundled {
        notes.push("using bundled runtime".into());
    }
    Ok(Toolchain {
        java: java_path.display().to_string(),
        java_version: version,
        heritrix_home: heritrix_home.display().to_string(),
        heritrix_version: HERITRIX_VERSION.to_string(),
        bundled: java_bundled && heritrix_bundled,
    })
}

pub fn doctor() -> DoctorReport {
    let mut searched = Vec::new();
    for (path, _) in java_candidates() {
        searched.push(format!("java: {}", path.display()));
    }
    for (path, _) in heritrix_candidates() {
        searched.push(format!("heritrix: {}", path.display()));
    }
    match locate() {
        Ok(toolchain) => DoctorReport {
            ok: true,
            java_found: true,
            heritrix_found: true,
            java: Some(toolchain),
            searched,
            notes: Vec::new(),
        },
        Err(err) => DoctorReport {
            ok: false,
            java_found: java_candidates().iter().any(|(path, _)| path.is_file()),
            heritrix_found: heritrix_candidates().iter().any(|(path, _)| is_heritrix_home(path)),
            java: None,
            searched,
            notes: vec![err.to_string()],
        },
    }
}

#[derive(Clone, Debug)]
pub struct CrawlOptions {
    pub url: String,
    pub out: PathBuf,
    pub depth: u32,
    pub max_urls: u32,
    pub max_bytes: u64,
    pub work_dir: Option<PathBuf>,
    pub description: Option<String>,
    pub memory_mb: u32,
    pub timeout: Option<Duration>,
}

impl CrawlOptions {
    pub fn new(url: impl Into<String>, out: impl Into<PathBuf>) -> Self {
        CrawlOptions {
            url: url.into(),
            out: out.into(),
            depth: 1,
            max_urls: 200,
            max_bytes: 0,
            work_dir: None,
            description: None,
            memory_mb: 512,
            timeout: None,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct CrawlProgress {
    pub phase: String,
    pub discovered: u64,
    pub queued: u64,
    pub downloaded: u64,
    pub failures: u64,
    pub busy_threads: u64,
    pub elapsed_secs: u64,
    pub percent: f64,
    pub log_line: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CrawlResult {
    pub url: String,
    pub output: String,
    pub build: BuildReport,
    pub job_dir: String,
    pub warc_files: Vec<String>,
    pub duration_secs: u64,
    pub documents: u64,
    pub finished_at: String,
}

fn escape_xml(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Builds a crawler-beans.cxml for one crawl from the stock Heritrix profile.
pub fn build_cxml(opts: &CrawlOptions, job_name: &str) -> String {
    let mut src = TEMPLATE.to_string();
    let description = opts
        .description
        .clone()
        .unwrap_or_else(|| format!("Wayglass capture of {}", opts.url));
    let contact = "https://github.com/hslcrb/wayglass";
    let mut props = String::new();
    props.push_str(&format!("metadata.operatorContactUrl={}\n", contact));
    props.push_str(&format!("metadata.jobName={}\n", job_name));
    props.push_str(&format!("metadata.description={}\n", description.replace('\n', " ")));
    props.push_str(&format!("crawlLimiter.maxDocumentsDownload={}\n", opts.max_urls.max(1)));
    props.push_str("warcWriter.maxFileSizeBytes=104857600\n");
    if opts.max_bytes > 0 {
        props.push_str(&format!("crawlLimiter.maxBytesDownload={}\n", opts.max_bytes));
    }
    if let Some(start) = src.find("<bean id=\"simpleOverrides\"") {
        if let Some(open) = src[start..].find("<value>") {
            let value_start = start + open + "<value>".len();
            if let Some(close) = src[value_start..].find("</value>") {
                let value_end = value_start + close;
                src.replace_range(value_start..value_end, &format!("\n{}", props));
            }
        }
    }
    let hops_marker = "<!-- <property name=\"maxHops\" value=\"20\" /> -->";
    if src.contains(hops_marker) {
        src = src.replace(
            hops_marker,
            &format!("<property name=\"maxHops\" value=\"{}\" />", opts.depth.max(1)),
        );
    }
    let seeds_marker = "<prop key=\"seeds.textSource.value\">";
    if let Some(start) = src.find(seeds_marker) {
        if let Some(open) = src[start..].find('>') {
            let value_start = start + open + 1;
            if let Some(close) = src[value_start..].find("</prop>") {
                let value_end = value_start + close;
                src.replace_range(value_start..value_end, &format!("\n{}\n", escape_xml(&opts.url)));
            }
        }
    }
    src
}

fn newest_launch_dir(job_dir: &Path) -> Option<PathBuf> {
    let mut best: Option<(String, PathBuf)> = None;
    if let Ok(entries) = std::fs::read_dir(job_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.len() == 14 && name.chars().all(|c| c.is_ascii_digit()) && entry.path().is_dir() {
                if best.as_ref().map(|(n, _)| &name > n).unwrap_or(true) {
                    best = Some((name, entry.path()));
                }
            }
        }
    }
    best.map(|(_, path)| path)
}

fn read_progress(path: &Path) -> Option<(u64, u64, u64, u64, u64)> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let start = len.saturating_sub(4096);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut text = String::new();
    file.read_to_string(&mut text).ok()?;
    let mut last: Option<(u64, u64, u64, u64, u64)> = None;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.contains("CRAWL") {
            continue;
        }
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 8 {
            continue;
        }
        let num = |idx: usize| fields.get(idx).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        // timestamp discovered queued downloaded ... failures(6) busy(7)
        last = Some((num(1), num(2), num(3), num(6), num(7)));
    }
    last
}

fn find_warcs(job_dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let roots = match newest_launch_dir(job_dir) {
        Some(dir) => vec![dir, job_dir.join("latest")],
        None => vec![job_dir.to_path_buf()],
    };
    for root in roots {
        let warcs = root.join("warcs");
        if let Ok(entries) = std::fs::read_dir(&warcs) {
            for entry in entries.flatten() {
                let path = entry.path();
                let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                if name.ends_with(".warc.gz") || name.ends_with(".warc") {
                    if !out.iter().any(|existing| existing.file_name() == path.file_name()) {
                        out.push(path);
                    }
                }
            }
        }
        if !out.is_empty() {
            break;
        }
    }
    out.sort();
    out
}

/// Runs a Heritrix crawl and packages the captured WARCs into a WACZ.
pub fn crawl<F>(opts: &CrawlOptions, mut on_event: F) -> Result<CrawlResult>
where
    F: FnMut(&CrawlProgress),
{
    let toolchain = locate()?;
    let work_dir = opts
        .work_dir
        .clone()
        .unwrap_or_else(|| std::env::temp_dir().join("wayglass-crawl"));
    let job_name = format!("wayglass-{}", file_stamp());
    let jobs_dir = work_dir.join("jobs");
    let job_dir = jobs_dir.join(&job_name);
    std::fs::create_dir_all(&job_dir)?;

    let cxml = build_cxml(opts, &job_name);
    let cxml_path = job_dir.join("crawler-beans.cxml");
    std::fs::write(&cxml_path, cxml)?;
    let log_path = work_dir.join(format!("{}.heritrix.log", job_name));
    let log_file = OpenOptions::new().create(true).write(true).truncate(true).open(&log_path)?;

    let mut args: Vec<String> = Vec::new();
    args.push(format!("-Xmx{}m", opts.memory_mb.max(256)));
    args.push(format!("-Dheritrix.home={}", toolchain.heritrix_home));
    args.push("-Djava.protocol.handler.pkgs=org.archive.net".into());
    args.push("-Djava.awt.headless=true".into());
    args.push("-cp".into());
    // A single wildcard classpath entry; the separator only matters between entries.
    args.push(format!("{}/*", Path::new(&toolchain.heritrix_home).join("lib").display()));
    args.push("org.archive.crawler.Heritrix".into());
    args.push("-a".into());
    args.push("admin:wayglass".into());
    args.push("-j".into());
    args.push(jobs_dir.display().to_string());
    args.push("-r".into());
    args.push(job_name.clone());

    let started = Instant::now();
    let mut command = Command::new(&toolchain.java);
    command
        .args(&args)
        .current_dir(&work_dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|err| Error::Crawl(format!("cannot start java: {}", err)))?;

    let stopped = Arc::new(AtomicBool::new(false));
    let log_handle = log_file.try_clone()?;
    let log_mutex = Arc::new(Mutex::new(log_handle));
    let mut readers = Vec::new();
    if let Some(stdout) = child.stdout.take() {
        readers.push(spawn_reader(stdout, log_mutex.clone(), stopped.clone()));
    }
    if let Some(stderr) = child.stderr.take() {
        readers.push(spawn_reader(stderr, log_mutex.clone(), stopped.clone()));
    }

    let mut last_progress = CrawlProgress {
        phase: "starting".into(),
        discovered: 0,
        queued: 0,
        downloaded: 0,
        failures: 0,
        busy_threads: 0,
        elapsed_secs: 0,
        percent: 0.0,
        log_line: None,
    };
    on_event(&last_progress);

    let mut exit_status = None;
    loop {
        match child.try_wait()? {
            Some(status) => {
                exit_status = Some(status);
                break;
            }
            None => {
                thread::sleep(Duration::from_millis(600));
            }
        }
        if let Some(launch) = newest_launch_dir(&job_dir) {
            let progress_path = launch.join("logs").join("progress-statistics.log");
            if let Some((discovered, queued, downloaded, failures, busy)) = read_progress(&progress_path) {
                let percent = if opts.max_urls > 0 {
                    ((downloaded as f64 / opts.max_urls as f64) * 100.0).min(99.0)
                } else {
                    0.0
                };
                last_progress = CrawlProgress {
                    phase: "crawling".into(),
                    discovered,
                    queued,
                    downloaded,
                    failures,
                    busy_threads: busy,
                    elapsed_secs: started.elapsed().as_secs(),
                    percent,
                    log_line: None,
                };
                on_event(&last_progress);
            }
        }
        if let Some(limit) = opts.timeout {
            if started.elapsed() > limit {
                let _ = child.kill();
                stopped.store(true, Ordering::Relaxed);
                break;
            }
        }
    }
    stopped.store(true, Ordering::Relaxed);
    for handle in readers {
        let _ = handle.join();
    }

    let status = exit_status;
    let warcs = find_warcs(&job_dir);
    if warcs.is_empty() {
        let mut detail = String::new();
        if let Ok(text) = std::fs::read_to_string(&log_path) {
            detail = text.lines().rev().take(8).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n");
        }
        return Err(Error::Crawl(format!(
            "crawl produced no WARC files (status {:?}). Recent heritrix output:\n{}",
            status.map(|s| s.code()),
            detail
        )));
    }

    let documents = last_progress.downloaded.max(warcs.len() as u64);
    on_event(&CrawlProgress {
        phase: "packaging".into(),
        discovered: last_progress.discovered,
        queued: last_progress.queued,
        downloaded: last_progress.downloaded,
        failures: last_progress.failures,
        busy_threads: 0,
        elapsed_secs: started.elapsed().as_secs(),
        percent: 99.0,
        log_line: Some(format!("packaging {} warc files", warcs.len())),
    });

    let mut builder = WaczBuilder::new(
        opts.description.clone().unwrap_or_else(|| format!("Web capture of {}", opts.url)),
        format!("Captured by Wayglass with Heritrix {}", HERITRIX_VERSION),
    )
    .main_page(opts.url.clone());
    for warc in &warcs {
        builder = builder.add_warc(warc.clone());
    }
    let build = builder.build(&opts.out, "wayglass/0.1.0 heritrix/3.19.0")?;
    on_event(&CrawlProgress {
        phase: "done".into(),
        discovered: last_progress.discovered,
        queued: 0,
        downloaded: last_progress.downloaded,
        failures: last_progress.failures,
        busy_threads: 0,
        elapsed_secs: started.elapsed().as_secs(),
        percent: 100.0,
        log_line: Some(format!("wrote {} ({})", build.path, human_bytes(build.bytes))),
    });

    Ok(CrawlResult {
        url: opts.url.clone(),
        output: opts.out.display().to_string(),
        build,
        job_dir: job_dir.display().to_string(),
        warc_files: warcs.iter().map(|p| p.display().to_string()).collect(),
        duration_secs: started.elapsed().as_secs(),
        documents,
        finished_at: now_iso(),
    })
}

fn spawn_reader<R: Read + Send + 'static>(
    stream: R,
    log: Arc<Mutex<File>>,
    stopped: Arc<AtomicBool>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let reader = BufReader::new(stream);
        for line in reader.lines() {
            if stopped.load(Ordering::Relaxed) {
                break;
            }
            match line {
                Ok(line) => {
                    if let Ok(mut file) = log.lock() {
                        let _ = writeln!(file, "{}", line);
                    }
                }
                Err(_) => break,
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cxml_carries_seed_and_limits() {
        let opts = CrawlOptions {
            url: "https://example.com/page?a=1&b=2".into(),
            out: PathBuf::from("/tmp/out.wacz"),
            depth: 2,
            max_urls: 50,
            max_bytes: 0,
            work_dir: None,
            description: Some("test crawl".into()),
            memory_mb: 512,
            timeout: None,
        };
        let cxml = build_cxml(&opts, "wayglass-test");
        assert!(cxml.contains("https://example.com/page?a=1&amp;b=2"));
        assert!(cxml.contains("crawlLimiter.maxDocumentsDownload=50"));
        assert!(cxml.contains("<property name=\"maxHops\" value=\"2\" />"));
        assert!(cxml.contains("metadata.jobName=wayglass-test"));
        assert!(cxml.contains("test crawl"));
    }
}
