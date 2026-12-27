use crate::edit::Rect;
use regex::Regex;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

/// The ffmpeg binary: `ZYAN_FFMPEG` if set, else next to the executable (`Contents/MacOS/ffmpeg` in the bundle,
/// `target/<profile>/ffmpeg` in dev), else the checkout's `binaries/` folder (what `scripts/fetch-ffmpeg.mjs` fills).
pub fn path() -> Result<PathBuf, String> {
    if let Some(p) = std::env::var_os("ZYAN_FFMPEG").map(PathBuf::from).filter(|p| p.exists()) {
        return Ok(p);
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let beside = exe.parent().ok_or("no executable folder")?.join("ffmpeg");
    if beside.exists() {
        return Ok(beside);
    }
    let checkout = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../binaries/ffmpeg-aarch64-apple-darwin");
    if checkout.exists() {
        return Ok(checkout);
    }
    Err("ffmpeg binary not found".into())
}

pub struct Probe {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub duration: f64,
}

/// Probe fps and duration with ffmpeg (it prints stream info then exits non-zero). The size is the upright picture
/// (rotation applied), scaled to `height` when given, else the video's own.
pub fn probe(input: &str, height: Option<u32>) -> Result<Probe, String> {
    let filter = height.map_or("null".to_string(), |h| format!("scale=-2:{h}"));
    let out = Command::new(path()?)
        .args(["-i", input, "-vf", &filter, "-frames:v", "1", "-f", "null", "-"])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    let log = String::from_utf8_lossy(&out.stderr);

    // The last "Video: ..., WxH" line is the output stream.
    let dims = Regex::new(r"Video: [^\n]*?, (\d{2,5})x(\d{2,5})").unwrap().captures_iter(&log).last().ok_or("Could not read video stream")?;
    let fps = Regex::new(r", ([\d.]+) fps").unwrap().captures(&log).and_then(|c| c[1].parse::<f64>().ok()).unwrap_or(30.0);
    let duration = Regex::new(r"Duration: (\d+):(\d+):(\d+\.\d+)")
        .unwrap()
        .captures(&log)
        .map(|c| c[1].parse::<f64>().unwrap_or(0.0) * 3600.0 + c[2].parse::<f64>().unwrap_or(0.0) * 60.0 + c[3].parse::<f64>().unwrap_or(0.0))
        .unwrap_or(0.0);
    Ok(Probe { width: dims[1].parse().map_err(|_| "bad width")?, height: dims[2].parse().map_err(|_| "bad height")?, fps, duration })
}

/// The size and frame rate of the frames that go through the pipes.
#[derive(Clone, Copy)]
pub struct Target {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
}

/// The stretch of the input to use.
#[derive(Clone, Copy)]
pub struct Cut {
    pub start: f64,
    /// `None` runs to the end.
    pub duration: Option<f64>,
}

/// How the video is encoded.
#[derive(Clone, Copy)]
pub enum Codec {
    /// x264 with this constant rate factor (lower is better).
    X264 { crf: u32 },
    /// Apple's hardware H.264 encoder with this quality (1 to 100, higher is better).
    VideoToolbox { quality: u32 },
}

/// Input options that cut the file to `duration` seconds starting at `start`.
fn range_args(cut: Cut) -> Vec<String> {
    let Cut { start, duration } = cut;
    let mut args = Vec::new();
    if start > 0.0 {
        args.extend(["-ss".to_string(), format!("{start:.3}")]);
    }
    if let Some(d) = duration {
        args.extend(["-t".to_string(), format!("{d:.3}")]);
    }
    args
}

/// Decodes `input` (from `start`, for `duration` seconds when given) to raw RGBA frames on stdout: cropped to `crop` (in the
/// upright picture), then scaled to `width` x `height` at `fps`.
pub fn spawn_decoder(input: &str, crop: Option<Rect>, target: Target, cut: Cut) -> Result<Child, String> {
    let Target { width, height, fps } = target;
    let crop = crop.map_or(String::new(), |r| format!("crop={}:{}:{}:{},", r.w, r.h, r.x, r.y));
    Command::new(path()?)
        .args(["-v", "error"])
        .args(range_args(cut))
        .args(["-i", input, "-vf", &format!("{crop}scale={width}:{height},fps={fps}"), "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())
}

/// Encodes raw RGBA frames (top row first) from stdin, plus the same stretch of the source's audio, to `output`.
pub fn spawn_encoder(input: &str, output: &str, target: Target, cut: Cut, codec: Codec) -> Result<Child, String> {
    let Target { width, height, fps } = target;
    let video: Vec<String> = match codec {
        Codec::X264 { crf } => ["-c:v", "libx264", "-preset", "medium", "-crf", &crf.to_string()].map(String::from).into(),
        Codec::VideoToolbox { quality } => ["-c:v", "h264_videotoolbox", "-profile:v", "high", "-q:v", &quality.to_string()].map(String::from).into(),
    };
    Command::new(path()?)
        .args(["-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{width}x{height}"), "-framerate", &fps.to_string(), "-i", "-"])
        .args(range_args(cut))
        .args(["-i", input])
        .args(["-map", "0:v:0", "-map", "1:a:0?", "-shortest"])
        .args(video)
        .args(["-pix_fmt", "yuv420p"])
        .args(["-c:a", "aac", "-b:a", "160k", "-movflags", "+faststart", "-f", "mp4", output])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())
}

/// One decoded frame, RGBA, top row first.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// The frame at `time` seconds, scaled to `height` (even width). Used for stills; playback will get its own decoder.
pub fn frame_at(input: &str, time: f64, height: u32) -> Result<Frame, String> {
    let info = probe(input, Some(height))?;
    let out = Command::new(path()?)
        .args(["-v", "error", "-ss", &format!("{time:.3}"), "-i", input, "-frames:v", "1"])
        .args(["-vf", &format!("scale={}:{}", info.width, info.height), "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    let len = (info.width * info.height * 4) as usize;
    if out.stdout.len() != len {
        return Err("No frame could be decoded".into());
    }
    Ok(Frame { width: info.width, height: info.height, rgba: out.stdout })
}

/// The frame nearest `time`, scaled to cover `width`x`height` and cut to exactly that: a tile for the timeline.
/// Takes the size as given so no probe is needed, which keeps a row of these quick.
pub fn tile_at(input: &str, time: f64, width: u32, height: u32) -> Result<Frame, String> {
    let filter = format!("scale={width}:{height}:force_original_aspect_ratio=increase,crop={width}:{height}");
    let out = Command::new(path()?)
        // no accurate seek: the keyframe at or before `time` is as good for a thumbnail and saves decoding up to it
        .args(["-v", "error", "-noaccurate_seek", "-ss", &format!("{time:.3}"), "-i", input, "-frames:v", "1", "-vf", &filter, "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    if out.stdout.len() != (width * height * 4) as usize {
        return Err("No frame could be decoded".into());
    }
    Ok(Frame { width, height, rgba: out.stdout })
}

/// Encodes one raw RGBA frame (top row first) from stdin to an image file; the format follows the extension (`.png`, `.jpg`).
pub fn spawn_still_encoder(output: &str, width: u32, height: u32) -> Result<Child, String> {
    let mut cmd = Command::new(path()?);
    cmd.args(["-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{width}x{height}"), "-i", "-", "-frames:v", "1"]);
    if output.to_lowercase().ends_with(".jpg") || output.to_lowercase().ends_with(".jpeg") {
        cmd.args(["-q:v", "2", "-pix_fmt", "yuvj420p"]);
    }
    cmd.arg(output).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())
}
