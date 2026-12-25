use tauri_build::{AppManifest, Attributes};

// Every command gets its own `allow-<name>` permission, so each window can be granted only what it needs
// (see capabilities/). Keep this list in sync with the invoke_handler in src/main.rs.
const COMMANDS: &[&str] = &[
    "pick_video",
    "allow_video",
    "choose_export_path",
    "reveal",
    "read_store",
    "write_store",
    "start_export",
    "export_state",
    "cancel_export",
];

fn main() {
    tauri_build::try_build(Attributes::new().app_manifest(AppManifest::new().commands(COMMANDS))).expect("failed to run tauri-build")
}
