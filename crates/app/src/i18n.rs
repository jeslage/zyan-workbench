//! All user-facing text. Every key needs both languages, so a missing translation does not compile.

use zyan_engine::storage::{self, Store};
use zyan_engine::styles::Group;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    En,
    De,
}

impl Lang {
    pub const ALL: [Lang; 2] = [Lang::En, Lang::De];

    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::De => "de",
        }
    }

    /// The saved choice (`{"lang": "de"}` in settings.json), else the system language.
    pub fn load() -> Lang {
        let saved = storage::read(Store::Settings).and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).and_then(|v| v["lang"].as_str().map(str::to_owned));
        match saved.as_deref() {
            Some("de") => Lang::De,
            Some("en") => Lang::En,
            _ => system(),
        }
    }

    pub fn save(self) {
        storage::write(Store::Settings, &format!("{{\n  \"lang\": \"{}\"\n}}", self.code()));
    }
}

fn system() -> Lang {
    let locale = std::process::Command::new("defaults").args(["read", "-g", "AppleLocale"]).output().map(|o| String::from_utf8_lossy(&o.stdout).to_lowercase()).unwrap_or_default();
    if locale.starts_with("de") {
        Lang::De
    } else {
        Lang::En
    }
}

macro_rules! strings {
    ($($key:ident => ($en:expr, $de:expr),)*) => {
        /// Keys land before the UI that uses them, so some are unused for a while.
        #[allow(dead_code)]
        #[derive(Clone, Copy, Debug)]
        pub enum Key { $($key,)* }

        impl Key {
            pub fn text(self, lang: Lang) -> &'static str {
                match (self, lang) {
                    $((Key::$key, Lang::En) => $en, (Key::$key, Lang::De) => $de,)*
                }
            }
        }
    };
}

include!("strings.in");

/// The built-in preset names of `styles::presets`, which double as their id.
pub fn preset(name: &str) -> Key {
    match name {
        "Zyan" => Key::PresetZyan,
        "Soft goo" => Key::PresetSoftGoo,
        "Hard ink" => Key::PresetHardInk,
        "Barely there" => Key::PresetBarelyThere,
        "Cyanotype" => Key::PresetCyanotype,
        "Trails (colour)" => Key::PresetTrailsColour,
        "Rainbow smear" => Key::PresetRainbowSmear,
        "Ghost echo" => Key::PresetGhostEcho,
        "Dark ink" => Key::PresetDarkInk,
        "Zyan duotone" => Key::PresetZyanDuotone,
        _ => Key::PresetNeonTrails,
    }
}

// The labels and info texts of `styles::controls`, by group and field name.
include!("lookups.in");

/// Replaces `{name}` placeholders in a translated string.
pub fn fill(text: &str, vars: &[(&str, &str)]) -> String {
    vars.iter().fold(text.to_string(), |out, (k, v)| out.replace(&format!("{{{k}}}"), v))
}
