//! Look presets as files (`.zyan`), so a bandmate can be sent one. A file holds one preset:
//! `{"format": "zyan-preset", "version": 1, "name": "...", "params": {...}}`.
//! Import also accepts what the older ways of sharing produced: bare settings JSON (copied with the copy button) and a
//! `presets.json` style list.

use serde::{Deserialize, Serialize};

use crate::render::Params;
use crate::styles;

const FORMAT: &str = "zyan-preset";
pub const EXTENSION: &str = "zyan";

#[derive(Serialize)]
struct File<'a> {
    format: &'static str,
    version: u32,
    name: &'a str,
    params: &'a Params,
}

#[derive(Deserialize)]
struct Named {
    name: String,
    params: Params,
}

/// The text of a preset file.
pub fn to_text(name: &str, params: &Params) -> Result<String, String> {
    serde_json::to_string_pretty(&File { format: FORMAT, version: 1, name, params }).map_err(|e| e.to_string())
}

/// Keeps every setting inside the range its slider has, so a hand-edited or foreign file can't push the look outside what the
/// controls can reach.
fn clamped(mut params: Params) -> Params {
    for c in styles::STYLES.iter().flat_map(|s| styles::controls(*s)) {
        if let Some(v) = params.get(c.key) {
            params.set(c.key, if v.is_finite() { v.clamp(c.min, c.max) } else { c.min });
        }
    }
    params
}

/// The presets in `text`: a preset file, bare settings (named `fallback_name`), or a list of `{name, params}`.
pub fn parse(text: &str, fallback_name: &str) -> Result<Vec<(String, Params)>, String> {
    let value: serde_json::Value = serde_json::from_str(text).map_err(|_| "Not a zyan preset file".to_string())?;
    let bad = || "Not a zyan preset file".to_string();
    let clean = |name: &str| name.trim().chars().take(40).collect::<String>();
    let list = match &value {
        serde_json::Value::Array(items) => {
            let presets: Vec<Named> = items.iter().filter_map(|v| serde_json::from_value(v.clone()).ok()).collect();
            presets.into_iter().map(|p| (clean(&p.name), clamped(p.params))).collect::<Vec<_>>()
        }
        serde_json::Value::Object(map) if map.get("format").and_then(|f| f.as_str()) == Some(FORMAT) => {
            let name = map.get("name").and_then(|n| n.as_str()).unwrap_or(fallback_name);
            let params: Params = serde_json::from_value(map.get("params").cloned().ok_or_else(bad)?).map_err(|_| bad())?;
            vec![(clean(name), clamped(params))]
        }
        serde_json::Value::Object(map) if map.contains_key("style") || map.contains_key("blur") || map.contains_key("contrast") => {
            let params: Params = serde_json::from_value(value.clone()).map_err(|_| bad())?;
            vec![(clean(fallback_name), clamped(params))]
        }
        _ => return Err(bad()),
    };
    let list: Vec<_> = list.into_iter().map(|(n, p)| (if n.is_empty() { clean(fallback_name) } else { n }, p)).collect();
    if list.is_empty() {
        Err(bad())
    } else {
        Ok(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::Style;

    #[test]
    fn round_trips_a_preset() {
        let mut p = Params { style: Style::Trails, ..Params::default() };
        p.set("blur", 2.5);
        let text = to_text("Mein Look", &p).unwrap();
        let back = parse(&text, "ignored").unwrap();
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].0, "Mein Look");
        assert_eq!(back[0].1.style, Style::Trails);
        assert_eq!(back[0].1.get("blur"), Some(2.5));
    }

    #[test]
    fn accepts_bare_settings_and_lists() {
        let bare = parse(r#"{"style":"blob","blur":3.0}"#, "Pasted").unwrap();
        assert_eq!((bare[0].0.as_str(), bare[0].1.get("blur")), ("Pasted", Some(3.0)));
        let list = parse(r#"[{"name":"A","params":{"blur":1.0}},{"name":"B","params":{}},{"oops":1}]"#, "x").unwrap();
        assert_eq!(list.iter().map(|p| p.0.as_str()).collect::<Vec<_>>(), ["A", "B"]);
    }

    #[test]
    fn rejects_other_files() {
        for text in ["", "hello", "[]", "{}", r#"{"format":"zyan-preset"}"#, r#"{"unrelated":true}"#, "42"] {
            assert!(parse(text, "x").is_err(), "{text}");
        }
    }

    #[test]
    fn keeps_values_inside_the_controls_ranges() {
        let c = styles::controls(Style::Blob).into_iter().find(|c| c.key == "blur").unwrap();
        let p = parse(r#"{"style":"blob","blur":9999}"#, "x").unwrap();
        assert_eq!(p[0].1.get("blur"), Some(c.max));
        let p = parse(r#"{"style":"blob","blur":-5}"#, "x").unwrap();
        assert_eq!(p[0].1.get("blur"), Some(c.min));
    }

    #[test]
    fn missing_name_falls_back_and_long_names_are_cut() {
        let p = parse(r#"{"format":"zyan-preset","params":{}}"#, "from-file").unwrap();
        assert_eq!(p[0].0, "from-file");
        let long = format!(r#"{{"format":"zyan-preset","name":"{}","params":{{}}}}"#, "x".repeat(100));
        assert_eq!(parse(&long, "x").unwrap()[0].0.len(), 40);
    }
}
