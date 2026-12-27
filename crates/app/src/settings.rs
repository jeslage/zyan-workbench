//! `settings.json`: a small JSON object with one key per setting, read and written key by key so settings never overwrite each other.

use serde_json::{json, Map, Value};
use zyan_engine::storage::{self, Store};

fn read() -> Map<String, Value> {
    storage::read(Store::Settings).and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|v| v.as_object().cloned()).unwrap_or_default()
}

pub fn get(key: &str) -> Option<Value> {
    read().remove(key)
}

pub fn set(key: &str, value: Value) {
    let mut all = read();
    all.insert(key.to_string(), value);
    storage::write(Store::Settings, &serde_json::to_string_pretty(&Value::Object(all)).unwrap_or_else(|_| json!({}).to_string()));
}
