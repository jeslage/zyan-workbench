//! Headless export, for testing the pipeline without the UI:
//! `cargo run --release -p zyan-engine --example export -- in.mp4 /abs/out.mp4 [short side] [params.json] [edit.json] [high|balanced|small] [software|hardware]`
use std::time::Duration;
use zyan_engine::export::{ExportOptions, Exports, Status};
use zyan_engine::render::Params;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("usage: export <input> <absolute output.mp4> [height] [params.json]");
        std::process::exit(2);
    }
    let params: Params = match args.get(4) {
        Some(p) => serde_json::from_str(&std::fs::read_to_string(p).expect("params file")).expect("params json"),
        None => Params::default(),
    };
    let edit: zyan_engine::edit::Edit = match args.get(5) {
        Some(p) => serde_json::from_str(&std::fs::read_to_string(p).expect("edit file")).expect("edit json"),
        None => Default::default(),
    };
    let exports = Exports::new(|s| eprintln!("{:?} {:.0}%", s.status, s.progress * 100.0));
    let opts = ExportOptions { input_path: args[1].clone(), output_path: args[2].clone(), params, edit, short_side: args.get(3).and_then(|h| h.parse().ok()), fps: None, quality: args.get(6).map_or_else(Default::default, |q| serde_json::from_str(&format!("\"{q}\"")).expect("quality")), encoder: args.get(7).map_or_else(Default::default, |e| serde_json::from_str(&format!("\"{e}\"")).expect("encoder")) };
    if let Err(e) = exports.start(opts) {
        eprintln!("{e}");
        std::process::exit(1);
    }
    loop {
        std::thread::sleep(Duration::from_millis(200));
        let s = exports.state();
        if s.status != Status::Running {
            if let Some(e) = s.error {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
            break;
        }
    }
}
