//! Finding out that a newer release exists on GitHub and installing it.
//!
//! The network goes through the system `curl` (no HTTP/TLS dependency to build) and the unpacking through
//! `ditto`. Installing downloads the release zip, verifies it against `SHA256SUMS`, unpacks it next to the
//! app's data and hands the swap to a small detached script that waits for this process to exit, replaces
//! the bundle and opens the new one. Downloads made by curl carry no quarantine flag, so Gatekeeper does not
//! stop the ad-hoc signed build.

use std::fs;
use std::os::unix::process::CommandExt as _;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::Value;

const REPO: &str = "jeslage/zyan-workbench";
const ASSET_PREFIX: &str = "zyan-";
const ASSET_SUFFIX: &str = "-arm64.zip";

#[derive(Clone, Debug, PartialEq)]
pub struct Update {
    pub version: String,
    pub notes_url: String,
    pub zip_url: String,
    pub zip_size: u64,
    pub sha256: String,
    /// The release notes as GitHub has them (markdown); `note_lines` makes them readable.
    pub notes: String,
}

#[derive(Debug, PartialEq)]
pub enum NoteLine {
    Heading(String),
    Item(String),
}

/// The changelog of a release-please release without its markup: no version heading, no commit links, no repeats.
pub fn note_lines(markdown: &str) -> Vec<NoteLine> {
    let mut out: Vec<NoteLine> = Vec::new();
    for raw in markdown.lines() {
        let line = raw.trim();
        let line = line.trim_end_matches(char::is_whitespace);
        if line.is_empty() || line.starts_with("---") || line.starts_with(":robot:") || line.starts_with("## ") || line.starts_with("This PR was generated") {
            continue;
        }
        let entry = if let Some(h) = line.strip_prefix("### ") {
            NoteLine::Heading(h.trim().to_string())
        } else {
            let text = line.trim_start_matches(['*', '-']).trim();
            // release-please ends each entry with ` ([abc1234](commit url))`
            let text = match text.rfind(" ([") {
                Some(i) if text.ends_with("))") => &text[..i],
                _ => text,
            };
            NoteLine::Item(strip_links(text))
        };
        if !out.contains(&entry) {
            out.push(entry);
        }
    }
    out
}

/// `[text](url)` becomes `text`.
fn strip_links(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let Some(mid) = rest[open..].find("](").map(|i| open + i) else { break };
        let Some(close) = rest[mid..].find(')').map(|i| mid + i) else { break };
        out.push_str(&rest[..open]);
        out.push_str(&rest[open + 1..mid]);
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    out
}

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

pub fn releases_page() -> String {
    format!("https://github.com/{REPO}/releases/latest")
}

/// `ZYAN_UPDATE_URL` points the check at another release document (a local server, for testing).
fn api_url() -> String {
    std::env::var("ZYAN_UPDATE_URL").unwrap_or_else(|_| format!("https://api.github.com/repos/{REPO}/releases/latest"))
}

fn parse_version(text: &str) -> Option<[u64; 3]> {
    let mut parts = text.trim().trim_start_matches('v').split('.');
    let v = [parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?.parse().ok()?];
    parts.next().is_none().then_some(v)
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    matches!((parse_version(candidate), parse_version(current)), (Some(a), Some(b)) if a > b)
}

/// The line of a `shasum` file that belongs to `file`.
fn find_sum(sums: &str, file: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let (sum, name) = (parts.next()?, parts.next()?.trim_start_matches('*'));
        (name == file && sum.len() == 64).then(|| sum.to_lowercase())
    })
}

fn curl(args: &[&str]) -> Option<String> {
    let out = Command::new("curl").args(["-fsSL", "--max-time", "15"]).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// A release that is newer than `current` and has its zip and checksums attached; anything else is `None`.
fn parse_release(json: &str, current: &str, sums: impl FnOnce(&str) -> Option<String>) -> Option<Update> {
    let release: Value = serde_json::from_str(json).ok()?;
    if release["draft"].as_bool() == Some(true) || release["prerelease"].as_bool() == Some(true) {
        return None;
    }
    // the tag is `zyan-v0.1.0` (release-please adds the package name) or a plain `v0.1.0`
    let version = release["tag_name"].as_str()?.rsplit('v').next()?.to_string();
    if !is_newer(&version, current) {
        return None;
    }
    let assets = release["assets"].as_array()?;
    let find = |pred: &dyn Fn(&str) -> bool| assets.iter().find(|a| a["name"].as_str().is_some_and(pred));
    let zip = find(&|n| n.starts_with(ASSET_PREFIX) && n.ends_with(ASSET_SUFFIX))?;
    let sums_url = find(&|n| n == "SHA256SUMS")?["browser_download_url"].as_str()?;
    let name = zip["name"].as_str()?;
    let sha256 = find_sum(&sums(sums_url)?, name)?;
    Some(Update {
        notes_url: release["html_url"].as_str().map(str::to_string).unwrap_or_else(releases_page),
        zip_url: zip["browser_download_url"].as_str()?.to_string(),
        zip_size: zip["size"].as_u64().unwrap_or(0),
        notes: release["body"].as_str().unwrap_or("").to_string(),
        version,
        sha256,
    })
}

/// Blocking; call it off the UI thread. Offline, rate limits and releases still being uploaded all give `None`.
pub fn check() -> Option<Update> {
    let json = curl(&[&api_url()])?;
    parse_release(&json, current_version(), |url| curl(&[url]))
}

/// `…/zyan.app` when this is the packaged app; `None` for a `cargo run` build, which can't replace itself.
pub fn app_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    let bundle = exe.parent()?.parent()?.parent()?;
    (bundle.extension()? == "app" && bundle.join("Contents/Info.plist").exists()).then(|| bundle.to_path_buf())
}

fn update_dir() -> Result<PathBuf, String> {
    Ok(zyan_engine::storage::data_dir()?.parent().ok_or("no data folder")?.join("update"))
}

fn marker() -> Option<PathBuf> {
    update_dir().ok().map(|d| d.join("failed"))
}

/// The swap script leaves this behind when it could not replace the app; reading it clears it.
pub fn take_failure() -> Option<String> {
    let path = marker()?;
    let text = fs::read_to_string(&path).ok()?;
    fs::remove_file(path).ok();
    Some(text.trim().to_string())
}

fn run(cmd: &mut Command) -> Result<(), String> {
    let out = cmd.output().map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_string()) }
}

const SWAP_SCRIPT: &str = r#"#!/bin/sh
# args: pid of the app, staged zyan.app, installed zyan.app, update folder
PID="$1"; NEW="$2"; OLD="$3"; DIR="$4"
while kill -0 "$PID" 2>/dev/null; do sleep 0.2; done
BACKUP="$OLD.old"
rm -rf "$BACKUP"
if mv "$OLD" "$BACKUP"; then
  if mv "$NEW" "$OLD"; then
    rm -rf "$BACKUP"
  else
    rm -rf "$OLD"; mv "$BACKUP" "$OLD"
    echo "could not move the new version into place" > "$DIR/failed"
  fi
else
  echo "could not replace the installed app (no write access?)" > "$DIR/failed"
fi
open "$OLD"
rm -rf "$DIR/stage" "$DIR"/*.zip
"#;

/// Blocking; call it off the UI thread. `progress` gets the download as 0..1. On `Ok` the swap script is
/// already waiting for this process, so the caller should quit right away.
pub fn install(update: &Update, progress: impl Fn(f32)) -> Result<(), String> {
    let bundle = app_bundle().ok_or("not running from an app bundle")?;
    let dir = update_dir()?;
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let zip = dir.join("update.zip");

    let mut download = Command::new("curl")
        .args(["-fsSL", "--retry", "2", "-o"])
        .arg(&zip)
        .arg(&update.zip_url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let status = loop {
        if let Some(status) = download.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        let done = fs::metadata(&zip).map(|m| m.len()).unwrap_or(0);
        if update.zip_size > 0 {
            progress((done as f32 / update.zip_size as f32).min(1.0));
        }
        std::thread::sleep(Duration::from_millis(150));
    };
    if !status.success() {
        return Err("the download failed".into());
    }
    progress(1.0);

    let out = Command::new("shasum").args(["-a", "256"]).arg(&zip).output().map_err(|e| e.to_string())?;
    let actual = String::from_utf8_lossy(&out.stdout).split_whitespace().next().unwrap_or("").to_lowercase();
    if actual != update.sha256 {
        let _ = fs::remove_file(&zip);
        return Err("the download does not match its checksum".into());
    }

    let stage = dir.join("stage");
    fs::create_dir_all(&stage).map_err(|e| e.to_string())?;
    run(Command::new("ditto").args(["-x", "-k"]).arg(&zip).arg(&stage))?;
    let new_app = stage.join("zyan.app");
    run(Command::new("codesign").args(["--verify", "--deep", "--strict"]).arg(&new_app)).map_err(|e| format!("the new app is damaged: {e}"))?;

    let script = dir.join("swap.sh");
    fs::write(&script, SWAP_SCRIPT).map_err(|e| e.to_string())?;
    Command::new("sh")
        .arg(&script)
        .arg(std::process::id().to_string())
        .arg(&new_app)
        .arg(&bundle)
        .arg(&dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Used by the shell to tell whether the install can run here at all.
pub fn can_install() -> bool {
    app_bundle().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUMS: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  zyan-1.1.0-arm64.dmg\nBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB  zyan-1.1.0-arm64.zip\n";

    fn release(extra: &str) -> String {
        format!(
            r#"{{"tag_name":"v1.1.0","html_url":"https://example.test/r","draft":false,"prerelease":false{extra},
            "assets":[{{"name":"zyan-1.1.0-arm64.zip","browser_download_url":"https://example.test/z","size":42}},
                      {{"name":"SHA256SUMS","browser_download_url":"https://example.test/s","size":1}}]}}"#
        )
    }

    #[test]
    fn compares_versions_numerically() {
        assert!(is_newer("1.10.0", "1.9.0"));
        assert!(is_newer("v2.0.0", "1.9.9"));
        assert!(!is_newer("1.0.0", "1.0.0"));
        assert!(!is_newer("0.9.0", "1.0.0"));
        assert!(!is_newer("1.0.0-rc1", "0.9.0"));
    }

    #[test]
    fn finds_the_checksum_of_one_file() {
        assert_eq!(find_sum(SUMS, "zyan-1.1.0-arm64.zip").as_deref(), Some("b".repeat(64).as_str()));
        assert_eq!(find_sum(SUMS, "other.zip"), None);
    }

    #[test]
    fn reads_a_newer_release() {
        let u = parse_release(&release(""), "1.0.0", |_| Some(SUMS.to_string())).unwrap();
        assert_eq!((u.version.as_str(), u.zip_size, u.zip_url.as_str()), ("1.1.0", 42, "https://example.test/z"));
        assert_eq!(u.sha256, "b".repeat(64));
    }

    #[test]
    fn turns_release_notes_into_plain_lines() {
        let body = ":robot: I have created a release *beep* *boop*\n---\n\n## [0.2.0](https://x.test/compare/v0.1.0...v0.2.0) (2026-01-01)\n\n\n### Features\n\n* Add [a thing](https://x.test/t) ([abc1234](https://x.test/commit/abc1234))\n* Add [a thing](https://x.test/t) ([def5678](https://x.test/commit/def5678))\n\n### Bug Fixes\n\n* Fix it ([abc1234](https://x.test/commit/abc1234))\n\n---\nThis PR was generated with [Release Please](https://x.test).";
        assert_eq!(
            note_lines(body),
            vec![NoteLine::Heading("Features".into()), NoteLine::Item("Add a thing".into()), NoteLine::Heading("Bug Fixes".into()), NoteLine::Item("Fix it".into())]
        );
    }

    #[test]
    fn reads_a_tag_with_the_package_name() {
        let json = release("").replace("\"v1.1.0\"", "\"zyan-v1.1.0\"");
        assert_eq!(parse_release(&json, "1.0.0", |_| Some(SUMS.to_string())).unwrap().version, "1.1.0");
    }

    #[test]
    fn ignores_what_is_not_installable() {
        assert!(parse_release(&release(""), "1.1.0", |_| Some(SUMS.to_string())).is_none(), "not newer");
        assert!(parse_release(&release("").replace("\"draft\":false", "\"draft\":true"), "1.0.0", |_| Some(SUMS.to_string())).is_none());
        assert!(parse_release(&release(""), "1.0.0", |_| None).is_none(), "no checksums yet");
        let no_zip = r#"{"tag_name":"v1.1.0","assets":[]}"#;
        assert!(parse_release(no_zip, "1.0.0", |_| Some(SUMS.to_string())).is_none(), "assets still uploading");
    }
}
