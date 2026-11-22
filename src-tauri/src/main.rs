#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Wayglass desktop app: a Tauri shell around the archiving core.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::json;
use tauri::{Emitter, Manager, State};
use wayglass_core::archive::Archive;
use wayglass_core::heritrix::{self, CrawlOptions, CrawlProgress, DoctorReport};
use wayglass_core::replay::ReplayServer;
use wayglass_core::url::encode_url_path;

#[derive(Default)]
struct AppState {
    archive: Mutex<Option<Arc<Archive>>>,
    replay: Mutex<Option<ReplayServer>>,
    replay_base: Mutex<String>,
    crawling: Arc<AtomicBool>,
}

fn home_dir() -> PathBuf {
    if let Some(home) = std::env::var_os("USERPROFILE") {
        return PathBuf::from(home);
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home);
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

#[tauri::command]
fn doctor() -> DoctorReport {
    heritrix::doctor()
}

#[tauri::command]
fn default_save_dir() -> String {
    let dir = home_dir().join("Wayglass");
    let _ = std::fs::create_dir_all(&dir);
    dir.display().to_string()
}

#[tauri::command]
fn reveal_path(path: String) -> Result<(), String> {
    let target = PathBuf::from(&path);
    if !target.exists() {
        return Err(format!("{} does not exist", path));
    }
    let folder = if target.is_dir() {
        target.clone()
    } else {
        target.parent().map(|p| p.to_path_buf()).unwrap_or(target.clone())
    };
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut cmd = std::process::Command::new("explorer");
        cmd.arg(if target.is_dir() { target.as_os_str() } else { folder.as_os_str() });
        cmd
    };
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut cmd = std::process::Command::new("open");
        cmd.arg("-R").arg(&target);
        cmd
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = {
        let mut cmd = std::process::Command::new("xdg-open");
        cmd.arg(&folder);
        cmd
    };
    command.spawn().map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
async fn open_archive(state: State<'_, AppState>, path: String) -> Result<serde_json::Value, String> {
    let open_path = path.clone();
    let archive = tauri::async_runtime::spawn_blocking(move || Archive::open(&open_path))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    let info = archive.info();
    let pages = archive.pages().to_vec();
    let index_rebuilt = archive.index_rebuilt();
    let shared = Arc::new(archive);

    {
        let mut guard = state.replay.lock().map_err(|e| e.to_string())?;
        if let Some(mut server) = guard.take() {
            server.shutdown();
        }
    }
    let server = ReplayServer::start(shared.clone(), "127.0.0.1", 0).map_err(|e| e.to_string())?;
    let base = server.url();
    *state.replay.lock().map_err(|e| e.to_string())? = Some(server);
    *state.replay_base.lock().map_err(|e| e.to_string())? = base.clone();
    *state.archive.lock().map_err(|e| e.to_string())? = Some(shared);

    Ok(json!({
        "info": info,
        "pages": pages,
        "replay_base": base,
        "index_rebuilt": index_rebuilt,
    }))
}

#[tauri::command]
fn search_urls(state: State<'_, AppState>, query: String, limit: Option<usize>) -> Result<serde_json::Value, String> {
    let guard = state.archive.lock().map_err(|e| e.to_string())?;
    let archive = guard.as_ref().ok_or("no archive is open")?;
    let rows = archive.search(&query, limit.unwrap_or(200));
    serde_json::to_value(rows).map_err(|e| e.to_string())
}

#[tauri::command]
fn snapshots(state: State<'_, AppState>, url: String) -> Result<serde_json::Value, String> {
    let guard = state.archive.lock().map_err(|e| e.to_string())?;
    let archive = guard.as_ref().ok_or("no archive is open")?;
    let rows = archive.snapshots_for(&url);
    serde_json::to_value(rows).map_err(|e| e.to_string())
}

#[tauri::command]
fn replay_url(state: State<'_, AppState>, url: String, timestamp: Option<String>) -> Result<String, String> {
    let base = state.replay_base.lock().map_err(|e| e.to_string())?.clone();
    if base.is_empty() {
        return Err("no replay server is running".into());
    }
    let guard = state.archive.lock().map_err(|e| e.to_string())?;
    let archive = guard.as_ref().ok_or("no archive is open")?;
    let entry = archive
        .find(&url, timestamp.as_deref())
        .ok_or_else(|| format!("no capture for {}", url))?;
    Ok(format!("{}replay/{}/{}", base, entry.timestamp, encode_url_path(&entry.url)))
}

#[tauri::command]
fn inspect_record(state: State<'_, AppState>, url: String, timestamp: Option<String>) -> Result<serde_json::Value, String> {
    let guard = state.archive.lock().map_err(|e| e.to_string())?;
    let archive = guard.as_ref().ok_or("no archive is open")?;
    let entry = archive
        .find(&url, timestamp.as_deref())
        .ok_or_else(|| format!("no capture for {}", url))?;
    let (record, http) = archive.body(&entry).map_err(|e| e.to_string())?;
    Ok(json!({
        "url": entry.url,
        "timestamp": entry.timestamp,
        "status": http.status,
        "reason": http.reason,
        "mime": http.mime(),
        "size": http.body.len(),
        "digest": entry.digest,
        "record_digest": format!("sha256:{}", record.sha256()),
        "payload_sha256": format!("sha256:{}", wayglass_core::util::sha256_hex(&http.body)),
        "warc": entry.filename,
        "offset": entry.offset,
        "length": entry.length,
        "headers": http.headers.iter().map(|(name, value)| json!({"name": name, "value": value})).collect::<Vec<_>>(),
    }))
}

#[tauri::command]
async fn validate_archive(path: String) -> Result<serde_json::Value, String> {
    let report = tauri::async_runtime::spawn_blocking(move || -> Result<_, String> {
        let archive = Archive::open(&path).map_err(|e| e.to_string())?;
        let report = archive.validate().map_err(|e| e.to_string())?;
        serde_json::to_value(report).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(report)
}

#[tauri::command]
fn cancel_crawl(state: State<'_, AppState>) {
    state.crawling.store(false, Ordering::SeqCst);
}

#[tauri::command]
fn start_crawl(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    url: String,
    out: String,
    depth: Option<u32>,
    max_urls: Option<u32>,
    work_dir: Option<String>,
) -> Result<(), String> {
    if state.crawling.swap(true, Ordering::SeqCst) {
        return Err("a capture is already running".into());
    }
    let mut options = CrawlOptions::new(url, PathBuf::from(out));
    options.depth = depth.unwrap_or(1).max(0);
    options.max_urls = max_urls.unwrap_or(200).max(1);
    options.work_dir = work_dir.map(PathBuf::from);
    options.description = None;

    let bus = state.crawling.clone();
    std::thread::spawn(move || {
        let progress_app = app.clone();
        let result = heritrix::crawl(&options, |progress: &CrawlProgress| {
            let _ = progress_app.emit("crawl://progress", progress);
        });
        match result {
            Ok(done) => {
                let _ = app.emit("crawl://done", &done);
            }
            Err(err) => {
                let _ = app.emit("crawl://fail", err.to_string());
            }
        }
        bus.store(false, Ordering::SeqCst);
    });
    Ok(())
}

#[tauri::command]
fn crawl_running(state: State<'_, AppState>) -> bool {
    state.crawling.load(Ordering::SeqCst)
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::default())
        .setup(|app| {
            if let Ok(resource_dir) = app.path().resource_dir() {
                let heritrix = resource_dir.join("heritrix");
                if heritrix.is_dir() && std::env::var_os("WAYGLASS_HERITRIX_HOME").is_none() {
                    std::env::set_var("WAYGLASS_HERITRIX_HOME", heritrix);
                }
                let jre = resource_dir.join("jre");
                if jre.is_dir() && std::env::var_os("WAYGLASS_JAVA_HOME").is_none() {
                    std::env::set_var("WAYGLASS_JAVA_HOME", jre);
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            doctor,
            default_save_dir,
            reveal_path,
            open_archive,
            search_urls,
            snapshots,
            replay_url,
            inspect_record,
            validate_archive,
            start_crawl,
            cancel_crawl,
            crawl_running
        ])
        .run(tauri::generate_context!())
        .expect("wayglass failed to start");
}
