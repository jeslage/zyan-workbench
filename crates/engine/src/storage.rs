use std::fs;
use std::path::PathBuf;

/// The stores the app persists. Anything else is rejected, so callers can't pick file names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Store {
    Presets,
    Settings,
    RecentColors,
}

impl Store {
    pub const ALL: [Store; 3] = [Store::Presets, Store::Settings, Store::RecentColors];

    fn file_name(self) -> &'static str {
        match self {
            Store::Presets => "presets.json",
            Store::Settings => "settings.json",
            Store::RecentColors => "recent-colors.json",
        }
    }
}

/// `~/Library/Application Support/zyan/data/`, the same folder the Electron and Tauri versions used, so existing data carries over.
pub fn data_dir() -> Result<PathBuf, String> {
    let base = match std::env::var_os("ZYAN_USER_DATA") {
        Some(p) => PathBuf::from(p),
        None => PathBuf::from(std::env::var_os("HOME").ok_or("no home folder")?).join("Library/Application Support/zyan"),
    };
    Ok(base.join("data"))
}

pub fn read(store: Store) -> Option<String> {
    fs::read_to_string(data_dir().ok()?.join(store.file_name())).ok()
}

pub fn write(store: Store, text: &str) -> bool {
    let write = || -> Result<(), String> {
        if text.len() > 5_000_000 {
            return Err("rejected".into());
        }
        let dir = data_dir()?;
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let file = store.file_name();
        let tmp = dir.join(format!("{file}.tmp"));
        // write + rename so a crash can't leave a half-written file
        fs::write(&tmp, text).map_err(|e| e.to_string())?;
        fs::rename(&tmp, dir.join(file)).map_err(|e| e.to_string())
    };
    write().is_ok()
}
