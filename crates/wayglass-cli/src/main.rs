//! `wayglass` command line interface, built for people and for AI agents.
//!
//! Every command speaks human text by default and a single JSON object with
//! `--json`, so an agent can parse it without screen scraping.

use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use serde_json::json;
use wayglass_core::archive::Archive;
use wayglass_core::error::Error;
use wayglass_core::heritrix::{self, CrawlOptions, CrawlProgress};
use wayglass_core::replay::ReplayServer;
use wayglass_core::util::human_bytes;

const HELP: &str = r#"wayglass 0.1.0 - Minimal web archiver and Wayback replay

USAGE
  wayglass <command> [arguments] [--json]

COMMANDS
  archive <url> --out <file.wacz> [--depth <n>] [--max-urls <n>] [--work-dir <dir>]
        Capture a site with Heritrix and package it as a WACZ.
  inspect <archive> [--json]
        Summary of a .wacz or .warc archive.
  timeline <archive> [--url <filter>] [--limit <n>]
        Captures in time order, optionally filtered by url substring.
  fetch <archive> <url> [--timestamp <ts>] [--out <file>]
        Write one captured resource out (stdout when --out is omitted).
  validate <archive>
        Checks the package digests, index and every record.
  serve <archive> [--port <port>] [--host <host>]
        Serve the archive as a local Wayback style replay site.
  doctor
        Reports the Java and Heritrix toolchain this build can use.
  version | help

OPTIONS
  --json        machine readable output (single JSON object on stdout)
  --quiet       no progress messages on stderr
  --depth <n>       crawl link hops from the seed (default 1)
  --max-urls <n>    stop after this many documents (default 200)
  --timestamp <ts>  14 digit time or ISO date, nearest capture at or before it
  --out <path>      output path
  --port <port>     replay port (default 8080, 0 picks a free port)

EXIT CODES
  0 ok  1 io  2 usage  3 not found  4 invalid archive  5 unsupported
  6 toolchain missing  7 crawl failed
"#;

struct Flags {
    json: bool,
    quiet: bool,
    args: Vec<String>,
}

impl Flags {
    fn parse(raw: Vec<String>) -> Flags {
        let mut json = false;
        let mut quiet = false;
        let mut args = Vec::new();
        for arg in raw {
            match arg.as_str() {
                "--json" => json = true,
                "--quiet" | "-q" => quiet = true,
                _ => args.push(arg),
            }
        }
        Flags { json, quiet, args }
    }

    fn option(&self, name: &str) -> Option<String> {
        let mut iter = self.args.iter();
        while let Some(arg) = iter.next() {
            if arg == name {
                return iter.next().cloned();
            }
            if let Some(rest) = arg.strip_prefix(&format!("{}=", name)) {
                return Some(rest.to_string());
            }
        }
        None
    }

    fn positional(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut skip = false;
        for (idx, arg) in self.args.iter().enumerate() {
            if skip {
                skip = false;
                continue;
            }
            if arg.starts_with("--") {
                if !arg.contains('=') && self.is_value_flag(arg) {
                    skip = true;
                }
                continue;
            }
            let _ = idx;
            out.push(arg.clone());
        }
        out
    }

    fn is_value_flag(&self, arg: &str) -> bool {
        matches!(
            arg,
            "--out" | "--depth" | "--max-urls" | "--work-dir" | "--timestamp" | "--port" | "--host" | "--url" | "--limit" | "--max-bytes"
        )
    }
}

fn main() -> ExitCode {
    let mut raw: Vec<String> = std::env::args().skip(1).collect();
    if raw.is_empty() {
        print!("{}", HELP);
        return ExitCode::SUCCESS;
    }
    let command = raw.remove(0);
    let flags = Flags::parse(raw);
    match run(&command, &flags) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            if flags.json {
                let payload = json!({
                    "ok": false,
                    "command": command,
                    "error": { "code": err.code(), "message": err.to_string() },
                    "exit_code": err.exit_code(),
                });
                println!("{}", serde_json::to_string_pretty(&payload).unwrap_or_default());
            } else {
                eprintln!("wayglass: {}", err);
            }
            ExitCode::from(err.exit_code() as u8)
        }
    }
}

fn run(command: &str, flags: &Flags) -> Result<(), Error> {
    match command {
        "help" | "--help" | "-h" => {
            println!("{}", HELP);
            Ok(())
        }
        "version" | "--version" | "-V" => {
            if flags.json {
                println!("{}", json!({"ok": true, "name": "wayglass", "version": wayglass_core::VERSION, "tagline": wayglass_core::TAGLINE}));
            } else {
                println!("wayglass {} ({})", wayglass_core::VERSION, wayglass_core::TAGLINE);
            }
            Ok(())
        }
        "archive" => cmd_archive(flags),
        "inspect" => cmd_inspect(flags),
        "timeline" => cmd_timeline(flags),
        "fetch" => cmd_fetch(flags),
        "validate" => cmd_validate(flags),
        "serve" => cmd_serve(flags),
        "doctor" => cmd_doctor(flags),
        other => Err(Error::Usage(format!("unknown command `{}`, run `wayglass help`", other))),
    }
}

fn archive_path(flags: &Flags, index: usize) -> Result<PathBuf, Error> {
    let positional = flags.positional();
    let value = positional
        .get(index)
        .ok_or_else(|| Error::Usage("missing archive path".into()))?;
    Ok(PathBuf::from(value))
}

fn url_arg(flags: &Flags, index: usize) -> Result<String, Error> {
    let positional = flags.positional();
    let value = positional
        .get(index)
        .ok_or_else(|| Error::Usage("missing url argument".into()))?;
    Ok(value.clone())
}

fn cmd_inspect(flags: &Flags) -> Result<(), Error> {
    let path = archive_path(flags, 0)?;
    let archive = Archive::open(&path)?;
    let info = archive.info();
    if flags.json {
        println!("{}", serde_json::to_string_pretty(&info).unwrap_or_default());
        return Ok(());
    }
    println!("{}", info.path);
    if let Some(title) = &info.title {
        println!("  title        {}", title);
    }
    if let Some(description) = &info.description {
        println!("  description  {}", description);
    }
    println!(
        "  format       {} {}",
        match info.kind {
            wayglass_core::ArchiveKind::Wacz => "WACZ",
            wayglass_core::ArchiveKind::Warc => "WARC",
        },
        info.wacz_version.clone().unwrap_or_default()
    );
    println!("  size         {}", info.pretty_size);
    println!("  captures     {} of {} urls, {} pages", info.snapshots, info.urls, info.pages);
    if let (Some(earliest), Some(latest)) = (&info.earliest, &info.latest) {
        println!("  time span    {} .. {}", earliest, latest);
    }
    if let Some(created) = &info.created {
        println!("  created      {}", created);
    }
    if !archive.pages().is_empty() {
        println!("  pages");
        for page in archive.pages().iter().take(10) {
            println!("    - {}  {}", page.timestamp, if page.title.is_empty() { &page.url } else { &page.title });
        }
        if archive.pages().len() > 10 {
            println!("    ... {} more", archive.pages().len() - 10);
        }
    }
    Ok(())
}

fn cmd_timeline(flags: &Flags) -> Result<(), Error> {
    let path = archive_path(flags, 0)?;
    let filter = flags.option("--url");
    let limit = flags.option("--limit").and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
    let archive = Archive::open(&path)?;
    let mut entries = archive.timeline(filter.as_deref());
    if limit > 0 && entries.len() > limit {
        entries.truncate(limit);
    }
    if flags.json {
        println!("{}", serde_json::to_string_pretty(&entries).unwrap_or_default());
        return Ok(());
    }
    for entry in &entries {
        println!(
            "{}  {:>3}  {:<24}  {}",
            entry.timestamp,
            entry.status,
            if entry.mime.is_empty() { "unknown" } else { &entry.mime },
            entry.url
        );
    }
    println!("\n{} captures", entries.len());
    Ok(())
}

fn cmd_fetch(flags: &Flags) -> Result<(), Error> {
    let path = archive_path(flags, 0)?;
    let url = url_arg(flags, 1)?;
    let timestamp = flags.option("--timestamp");
    let out = flags.option("--out").map(PathBuf::from);
    let archive = Archive::open(&path)?;
    let entry = archive
        .find(&url, timestamp.as_deref())
        .ok_or_else(|| Error::NotFound(format!("no capture for {} in {}", url, path.display())))?;
    let (record, http) = archive.body(&entry)?;
    let digest = format!("sha256:{}", wayglass_core::util::sha256_hex(&http.body));
    match &out {
        Some(target) => {
            if let Some(parent) = target.parent() {
                if !parent.as_os_str().is_empty() {
                    std::fs::create_dir_all(parent)?;
                }
            }
            std::fs::write(target, &http.body)?;
            if flags.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "command": "fetch",
                        "url": entry.url,
                        "timestamp": entry.timestamp,
                        "status": http.status,
                        "mime": http.mime(),
                        "bytes": http.body.len(),
                        "sha256": digest,
                        "record_sha256": format!("sha256:{}", record.sha256()),
                        "saved_to": target.display().to_string(),
                    }))
                    .unwrap_or_default()
                );
            } else {
                eprintln!("saved {} bytes to {}", http.body.len(), target.display());
            }
        }
        None => {
            if flags.json {
                let textual = http.mime().starts_with("text/")
                    || http.mime().contains("json")
                    || http.mime().contains("javascript")
                    || http.mime().contains("xml");
                let body_value = if textual {
                    json!(String::from_utf8_lossy(&http.body).to_string())
                } else {
                    json!({ "body_base64": base64(&http.body) })
                };
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "command": "fetch",
                        "url": entry.url,
                        "timestamp": entry.timestamp,
                        "status": http.status,
                        "mime": http.mime(),
                        "bytes": http.body.len(),
                        "sha256": digest,
                        "body": body_value,
                    }))
                    .unwrap_or_default()
                );
            } else {
                let mut stdout = std::io::stdout();
                stdout.write_all(&http.body)?;
                stdout.flush()?;
            }
        }
    }
    Ok(())
}

fn cmd_validate(flags: &Flags) -> Result<(), Error> {
    let path = archive_path(flags, 0)?;
    let archive = Archive::open(&path)?;
    let report = archive.validate()?;
    if flags.json {
        println!("{}", serde_json::to_string_pretty(&report).unwrap_or_default());
    } else {
        println!("{}", report.path);
        for check in &report.checks {
            println!("  [{}] {:<40} {}", if check.ok { "ok" } else { "!!" }, check.name, check.detail);
        }
        for issue in &report.issues {
            println!("  issue: {}", issue);
        }
        println!("\n{} ({} entries)", if report.ok { "valid" } else { "invalid" }, report.entries);
    }
    if report.ok {
        Ok(())
    } else {
        Err(Error::Invalid(format!("archive failed validation: {}", report.path)))
    }
}

fn cmd_serve(flags: &Flags) -> Result<(), Error> {
    let path = archive_path(flags, 0)?;
    let port = flags.option("--port").and_then(|v| v.parse::<u16>().ok()).unwrap_or(8080);
    let host = flags.option("--host").unwrap_or_else(|| "127.0.0.1".to_string());
    let archive = Archive::open(&path)?;
    let server = ReplayServer::start(std::sync::Arc::new(archive), &host, port)?;
    if flags.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "ok": true,
                "command": "serve",
                "url": server.url(),
                "addr": server.addr.to_string(),
                "path": path.display().to_string(),
            }))
            .unwrap_or_default()
        );
    } else {
        println!("wayglass replay: {}", server.url());
        println!("press ctrl-c to stop");
    }
    let _ = std::io::stdout().flush();
    loop {
        std::thread::sleep(Duration::from_secs(3600));
    }
}

fn cmd_doctor(flags: &Flags) -> Result<(), Error> {
    let report = heritrix::doctor();
    if flags.json {
        println!("{}", serde_json::to_string_pretty(&report).unwrap_or_default());
    } else {
        println!("wayglass {} doctor", wayglass_core::VERSION);
        match &report.java {
            Some(toolchain) => {
                println!("  java         {}", toolchain.java);
                println!("  java info    {}", toolchain.java_version);
                println!("  heritrix     {} ({})", toolchain.heritrix_home, toolchain.heritrix_version);
                println!("  bundled      {}", if toolchain.bundled { "yes" } else { "no" });
            }
            None => {
                println!("  java         not found");
                println!("  heritrix     not found");
                for note in &report.notes {
                    println!("  note         {}", note);
                }
                println!("\nset WAYGLASS_JAVA_HOME and WAYGLASS_HERITRIX_HOME, or use a release build with bundled tools");
            }
        }
    }
    if report.ok {
        Ok(())
    } else {
        Err(Error::ToolMissing("java or heritrix is missing".into()))
    }
}

fn cmd_archive(flags: &Flags) -> Result<(), Error> {
    let url = url_arg(flags, 0)?;
    let out = flags
        .option("--out")
        .map(PathBuf::from)
        .ok_or_else(|| Error::Usage("archive needs --out <file.wacz>".into()))?;
    let depth = flags.option("--depth").and_then(|v| v.parse::<u32>().ok()).unwrap_or(1);
    let max_urls = flags.option("--max-urls").and_then(|v| v.parse::<u32>().ok()).unwrap_or(200);
    let max_bytes = flags.option("--max-bytes").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
    let work_dir = flags.option("--work-dir").map(PathBuf::from);
    let timeout = flags.option("--timeout").and_then(|v| v.parse::<u64>().ok()).map(Duration::from_secs);

    let mut options = CrawlOptions::new(url.clone(), out.clone());
    options.depth = depth;
    options.max_urls = max_urls;
    options.max_bytes = max_bytes;
    options.work_dir = work_dir;
    options.timeout = timeout;

    let quiet = flags.quiet || flags.json;
    let mut last_phase = String::new();
    let mut last_logged = 0i64;
    let interactive = std::io::stderr().is_terminal();
    let result = heritrix::crawl(&options, |progress: &CrawlProgress| {
        if quiet {
            return;
        }
        if progress.phase != last_phase {
            eprintln!("[{}] {:.0}%", progress.phase, progress.percent);
            last_phase = progress.phase.clone();
        }
        if progress.phase == "crawling" && interactive {
            let now = progress.elapsed_secs as i64;
            if now != last_logged {
                last_logged = now;
                eprintln!(
                    "  {} downloaded, {} queued, {} discovered, {} failures",
                    progress.downloaded, progress.queued, progress.discovered, progress.failures
                );
            }
        }
        if let Some(line) = &progress.log_line {
            eprintln!("  {}", line);
        }
    })?;

    if flags.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "ok": true,
                "command": "archive",
                "url": result.url,
                "output": result.output,
                "bytes": result.build.bytes,
                "pretty_bytes": result.build.pretty_bytes,
                "sha256": result.build.sha256,
                "pages": result.build.pages,
                "resources": result.build.resources,
                "warc_files": result.warc_files,
                "documents": result.documents,
                "duration_secs": result.duration_secs,
                "job_dir": result.job_dir,
                "finished_at": result.finished_at,
            }))
            .unwrap_or_default()
        );
    } else {
        println!("{}", result.output);
        println!("  {}", human_bytes(result.build.bytes));
        println!("  sha256 {}", result.build.sha256);
        println!("  {} pages from {}", result.build.pages, result.url);
    }
    Ok(())
}

fn base64(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[(triple >> 18) as usize & 63] as char);
        out.push(TABLE[(triple >> 12) as usize & 63] as char);
        if chunk.len() > 1 {
            out.push(TABLE[(triple >> 6) as usize & 63] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[triple as usize & 63] as char);
        } else {
            out.push('=');
        }
    }
    out
}
