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

/// Probe output frame size, fps and duration with ffmpeg (it prints stream info then exits non-zero).
pub fn probe(input: &str, height: u32) -> Result<Probe, String> {
    let out = Command::new(path()?)
        .args(["-i", input, "-vf", &format!("scale=-2:{height}"), "-frames:v", "1", "-f", "null", "-"])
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

/// Decodes `input` to raw RGBA frames on stdout.
pub fn spawn_decoder(input: &str, width: u32, height: u32, fps: f64) -> Result<Child, String> {
    Command::new(path()?)
        .args(["-v", "error", "-i", input, "-vf", &format!("scale={width}:{height},fps={fps}"), "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())
}

/// Encodes raw RGBA frames (top row first) from stdin, plus the source's audio, to `output`.
pub fn spawn_encoder(input: &str, output: &str, width: u32, height: u32, fps: f64) -> Result<Child, String> {
    Command::new(path()?)
        .args(["-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{width}x{height}"), "-framerate", &fps.to_string(), "-i", "-"])
        .args(["-i", input])
        .args(["-map", "0:v:0", "-map", "1:a:0?", "-shortest"])
        .args(["-c:v", "libx264", "-preset", "medium", "-crf", "18", "-pix_fmt", "yuv420p"])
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
    let info = probe(input, height)?;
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
