//! Compares the native renderer with frames dumped from the WebGL one.
//!
//! `cargo run --release --example parity -- golden.json [outdir]`: the JSON holds, per preset, its params and the
//! raw RGBA frames the WebGL renderer produced for the synthetic input below (320x180, 4 frames at 30 fps).
//! The page that makes it is a throwaway: it calls `ZyanRenderer.renderRaw` with `frame(i)` and `readPixels`
//! (bottom row first, flipped here to top-first).
use base64::Engine;
use zyan_lib::render::{Params, Renderer};

const W: u32 = 320;
const H: u32 = 180;
const FPS: f64 = 30.0;

/// Same generator as the page: integer maths on the JS side (`& 255` truncates the float sum).
fn frame(i: i64) -> Vec<u8> {
    let (w, h) = (W as i64, H as i64);
    let (cx, cy) = (60 + i * 40, 90 + (i % 2) * 20);
    let mut d = vec![0u8; (W * H * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let o = ((y * w + x) * 4) as usize;
            let (dx, dy) = (x - cx, y - cy);
            let inside = dx * dx + dy * dy < 40 * 40;
            d[o] = if inside { 250 } else { (((x * 255) as f64 / w as f64 + (i * 20) as f64) as i64 & 255) as u8 };
            d[o + 1] = if inside { 220 } else { (((y * 255) as f64 / h as f64) as i64 & 255) as u8 };
            d[o + 2] = if inside { 60 } else { (((x + y) * 2 + i * 7) & 255) as u8 };
            d[o + 3] = 255;
        }
    }
    d
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let golden: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&args[1]).unwrap()).unwrap();
    let out_dir = args.get(2);
    let presets = golden["result"].as_object().unwrap();
    let mut r = Renderer::new().unwrap();
    println!("{:<18} {:>5} {:>8} {:>8} {:>8}", "preset", "frame", "max", "mean", "%>2");
    let mut worst: f64 = 0.0;
    for (name, v) in presets {
        let params: Params = serde_json::from_value(v["params"].clone()).unwrap();
        r.reset_history();
        for (i, b64) in v["frames"].as_array().unwrap().iter().enumerate() {
            let gl = base64::engine::general_purpose::STANDARD.decode(b64.as_str().unwrap()).unwrap();
            let t = i as f64 / FPS;
            let mine = r.render(&frame(i as i64), W, H, &params, t, t);
            let (mut max, mut sum, mut over) = (0i32, 0u64, 0u64);
            for y in 0..H as usize {
                // readPixels gave the bottom row first
                let g = &gl[(H as usize - 1 - y) * (W * 4) as usize..][..(W * 4) as usize];
                let m = &mine[y * (W * 4) as usize..][..(W * 4) as usize];
                for (a, b) in g.iter().zip(m) {
                    let d = (*a as i32 - *b as i32).abs();
                    max = max.max(d);
                    sum += d as u64;
                    over += (d > 2) as u64;
                }
            }
            let n = (W * H * 4) as f64;
            println!("{:<18} {:>5} {:>8} {:>8.4} {:>8.3}", name, i, max, sum as f64 / n, over as f64 * 100.0 / n);
            worst = worst.max(sum as f64 / n);
            if let (Some(dir), true) = (out_dir, i == 3) {
                std::fs::create_dir_all(dir).unwrap();
                let flip: Vec<u8> = (0..H as usize).rev().flat_map(|y| gl[y * (W * 4) as usize..][..(W * 4) as usize].to_vec()).collect();
                std::fs::write(format!("{dir}/{}.native.rgba", name.replace(' ', "_")), &mine).unwrap();
                std::fs::write(format!("{dir}/{}.webgl.rgba", name.replace(' ', "_")), &flip).unwrap();
            }
        }
    }
    println!("worst mean abs diff: {worst:.4}");
}
