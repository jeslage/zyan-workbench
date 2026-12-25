#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod export;
mod ffmpeg;
mod storage;

use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager, RunEvent, WebviewWindow};
use tauri_plugin_dialog::DialogExt;

const VIDEO_EXTENSIONS: &[&str] = &["mp4", "m4v", "mov", "webm", "mkv", "avi", "mpg", "mpeg", "ogv"];

#[derive(Serialize)]
struct SourceFile {
    name: String,
    path: String,
}

/// Lets the page play `path` (through the asset protocol) and returns it as a source. Only existing video files qualify.
fn allow(app: &AppHandle, path: &Path) -> Result<SourceFile, String> {
    let ext = path.extension().and_then(|e| e.to_str()).map(|e| e.to_lowercase()).unwrap_or_default();
    if !path.is_absolute() || !path.is_file() || !VIDEO_EXTENSIONS.contains(&ext.as_str()) {
        return Err("not a video file".into());
    }
    app.asset_protocol_scope().allow_file(path).map_err(|e| e.to_string())?;
    Ok(SourceFile { name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), path: path.to_string_lossy().into_owned() })
}

/// Opens the native picker; resolves to null when cancelled.
#[tauri::command]
async fn pick_video(app: AppHandle, window: WebviewWindow) -> Result<Option<SourceFile>, String> {
    let picked = {
        let app = app.clone();
        tauri::async_runtime::spawn_blocking(move || app.dialog().file().set_parent(&window).add_filter("Video", VIDEO_EXTENSIONS).blocking_pick_file())
            .await
            .map_err(|e| e.to_string())?
    };
    match picked.and_then(|p| p.into_path().ok()) {
        Some(path) => allow(&app, &path).map(Some),
        None => Ok(None),
    }
}

/// For files dropped on the window (the page gets their paths from the drag-drop event).
#[tauri::command]
fn allow_video(app: AppHandle, path: String) -> Result<SourceFile, String> {
    allow(&app, Path::new(&path))
}

/// Opens a Save dialog; resolves to the chosen .mp4 path, or null when cancelled.
#[tauri::command]
async fn choose_export_path(app: AppHandle, window: WebviewWindow, default_name: String) -> Result<Option<String>, String> {
    let stem = Path::new(&default_name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let base: String = stem.chars().map(|c| if c.is_alphanumeric() || matches!(c, '_' | '.' | '-') { c } else { '_' }).collect();
    let file_name = format!("{}-zyan.mp4", if base.is_empty() { "video" } else { &base });
    let dir = app.path().download_dir().ok();
    let picked = {
        let app = app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let mut dlg = app.dialog().file().set_parent(&window).set_file_name(file_name).add_filter("MP4 video", &["mp4"]);
            if let Some(d) = dir {
                dlg = dlg.set_directory(d);
            }
            dlg.blocking_save_file()
        })
        .await
        .map_err(|e| e.to_string())?
    };
    Ok(picked.and_then(|p| p.into_path().ok()).map(|mut p: PathBuf| {
        if p.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("mp4")) != Some(true) {
            p.set_extension("mp4");
        }
        p.to_string_lossy().into_owned()
    }))
}

#[tauri::command]
fn reveal(path: String) -> Result<(), String> {
    tauri_plugin_opener::reveal_item_in_dir(path).map_err(|e| e.to_string())
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(export::Exports::default())
        .invoke_handler(tauri::generate_handler![
            pick_video,
            allow_video,
            choose_export_path,
            reveal,
            storage::read_store,
            storage::write_store,
            export::start_export,
            export::export_state,
            export::cancel_export,
        ])
        .build(tauri::generate_context!())
        .expect("error while building zyan")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                export::shutdown(app);
            }
        });
}
