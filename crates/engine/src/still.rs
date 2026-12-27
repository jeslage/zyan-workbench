//! Saves one frame of a video, with the look, crop and everything, as an image.

use std::io::{Read, Write};

use crate::edit::Edit;
use crate::ffmpeg;
use crate::render::{Params, Renderer};

/// How much footage before the frame is run through the look first, so styles that build on earlier frames (the trails,
/// the temporal smoothing) show what the preview shows rather than a cold start.
const LEAD_IN: f64 = 1.5;

/// Renders the frame at `time` seconds of `input` and writes it to `output` (`.png`, `.jpg`), sized like an export with the
/// same `short_side`. Ignores the trim: a still is wherever the playhead is.
pub fn export(input: &str, output: &str, time: f64, params: &Params, edit: &Edit, short_side: u32) -> Result<(), String> {
    let info = ffmpeg::probe(input, None)?;
    let fps = if info.fps > 0.0 { info.fps } else { 30.0 };
    let short_side = short_side.clamp(240, 4320);
    let (width, height) = edit.crop.output_size(info.width, info.height, short_side);
    let crop = (!edit.crop.is_identity()).then(|| edit.crop.rect(info.width, info.height));

    // the frames from the lead-in up to and including the wanted one
    let time = time.clamp(0.0, (info.duration - 0.5 / fps).max(0.0));
    let lead = LEAD_IN.min(time);
    let start = time - lead;
    let count = (lead * fps).round() as usize + 1;
    let mut decoder = ffmpeg::spawn_decoder(input, crop, ffmpeg::Target { width, height, fps }, ffmpeg::Cut { start, duration: Some(lead + 0.5 / fps) })?;
    let mut from = decoder.stdout.take().ok_or("no decoder output")?;
    let mut renderer = Renderer::new()?;
    let mut frame = vec![0u8; (width * height * 4) as usize];
    let mut last = None;
    for n in 0..count {
        if from.read_exact(&mut frame).is_err() {
            break;
        }
        let t = start + n as f64 / fps;
        last = Some(renderer.render(&frame, width, height, params, t, t));
    }
    let _ = decoder.kill();
    let _ = decoder.wait();
    let pixels = last.ok_or("No frame could be decoded")?;

    let mut encoder = ffmpeg::spawn_still_encoder(output, width, height)?;
    encoder.stdin.take().ok_or("no encoder input")?.write_all(&pixels).map_err(|e| e.to_string())?;
    let mut log = String::new();
    if let Some(mut stderr) = encoder.stderr.take() {
        let _ = stderr.read_to_string(&mut log);
    }
    let status = encoder.wait().map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(if log.is_empty() { format!("encoder exited with {status}") } else { log });
    }
    Ok(())
}
