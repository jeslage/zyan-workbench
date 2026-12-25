use std::fs;
use std::path::PathBuf;
use tauri::{AppHandle, Manager};

/// The stores of src/storage.ts. Anything else is rejected, so the UI can't pick file names.
fn file_name(name: &str) -> Option<&'static str> {
    match name {
        "presets" => Some("presets.json"),
        "settings" => Some("settings.json"),
        "recentColors" => Some("recent-colors.json"),
        _ => None,
    }
}

/// `~/Library/Application Support/zyan/data/`, the same folder the Electron version used, so existing data carries over.
fn data_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let base = match std::env::var_os("ZYAN_USER_DATA") {
        Some(p) => PathBuf::from(p),
        None => app.path().data_dir().map_err(|e| e.to_string())?.join("zyan"),
    };
    Ok(base.join("data"))
}

#[tauri::command]
pub fn read_store(app: AppHandle, name: String) -> Option<String> {
    let file = file_name(&name)?;
    fs::read_to_string(data_dir(&app).ok()?.join(file)).ok()
}

#[tauri::command]
pub fn write_store(app: AppHandle, name: String, text: String) -> bool {
    let write = || -> Result<(), String> {
        let file = file_name(&name).ok_or("rejected")?;
        if text.len() > 5_000_000 {
            return Err("rejected".into());
        }
        let dir = data_dir(&app)?;
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = dir.join(file);
        let tmp = dir.join(format!("{file}.tmp"));
        // write + rename so a crash can't leave a half-written file
        fs::write(&tmp, text).map_err(|e| e.to_string())?;
        fs::rename(&tmp, &path).map_err(|e| e.to_string())
    };
    write().is_ok()
}
