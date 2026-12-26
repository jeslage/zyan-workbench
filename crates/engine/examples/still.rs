//! Saves one frame, for testing without the UI:
//! `cargo run --release -p zyan-engine --example still -- in.mp4 out.png <seconds> [short side] [params.json] [edit.json]`
use zyan_engine::edit::Edit;
use zyan_engine::render::Params;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 {
        eprintln!("usage: still <input> <output.png|jpg> <seconds> [short side] [params.json] [edit.json]");
        std::process::exit(2);
    }
    let params: Params = args.get(5).map_or_else(Params::default, |p| serde_json::from_str(&std::fs::read_to_string(p).expect("params file")).expect("params json"));
    let edit: Edit = args.get(6).map_or_else(Edit::default, |p| serde_json::from_str(&std::fs::read_to_string(p).expect("edit file")).expect("edit json"));
    let short_side = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(1080);
    if let Err(e) = zyan_engine::still::export(&args[1], &args[2], args[3].parse().expect("seconds"), &params, &edit, short_side) {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
