use crate::edit::Edit;
use crate::ffmpeg;
use crate::render::{Params, Renderer};
use serde::Serialize;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Idle,
    Running,
    Done,
    Error,
}

/// What the UI shows for the current export.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ExportState {
    pub status: Status,
    pub progress: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Source file name.
    pub name: String,
    pub output_path: String,
}

impl ExportState {
    fn idle() -> ExportState {
        ExportState { status: Status::Idle, progress: 0.0, error: None, name: String::new(), output_path: String::new() }
    }
}

/// How hard the encoder works at keeping detail, which trades file size for quality.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Quality {
    /// Visually lossless, big files.
    #[default]
    High,
    Balanced,
    /// Small files for chat and quick sharing.
    Small,
}

/// The start of the error text when the hardware encoder fails, so the UI can say what to do about it.
pub const HARDWARE_FAILED: &str = "Hardware encoder failed";

/// Software (x264) gives the best quality per byte; hardware (VideoToolbox) is several times faster.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Encoder {
    #[default]
    Software,
    Hardware,
}

impl Encoder {
    pub const ALL: [Encoder; 2] = [Encoder::Software, Encoder::Hardware];

    pub fn codec(self, quality: Quality) -> ffmpeg::Codec {
        match self {
            Encoder::Software => ffmpeg::Codec::X264 { crf: quality.crf() },
            Encoder::Hardware => ffmpeg::Codec::VideoToolbox { quality: quality.hardware_quality() },
        }
    }
}

impl Quality {
    /// VideoToolbox's quality scale (1 to 100), chosen to land near the same picture quality as `crf`.
    pub fn hardware_quality(self) -> u32 {
        match self {
            Quality::High => 80,
            Quality::Balanced => 60,
            Quality::Small => 45,
        }
    }
}

impl Quality {
    pub const ALL: [Quality; 3] = [Quality::High, Quality::Balanced, Quality::Small];

    /// x264's constant rate factor: lower is better.
    pub fn crf(self) -> u32 {
        match self {
            Quality::High => 18,
            Quality::Balanced => 23,
            Quality::Small => 28,
        }
    }
}

/// What `work` needs from the request once it is validated.
struct Settings {
    params: Params,
    edit: Edit,
    short_side: u32,
    fps: f64,
    quality: Quality,
    encoder: Encoder,
}

pub struct ExportOptions {
    pub input_path: String,
    pub output_path: String,
    pub params: Params,
    /// The trim and crop to apply before the look.
    pub edit: Edit,
    /// Pixels on the output's shorter edge, so a 9:16 reel at 1080 is 1080x1920; clamped to 240..2160. `None` means 1080.
    pub short_side: Option<u32>,
    /// `None` keeps the source's frame rate.
    pub fps: Option<f64>,
    pub quality: Quality,
    pub encoder: Encoder,
}

struct Job {
    id: String,
    state: ExportState,
    /// Rendered here first, then renamed over `state.output_path` on success.
    part: String,
    /// Both ffmpeg processes, so a cancel can stop them.
    pids: Vec<u32>,
    /// Last few KB of both processes' stderr.
    log: Arc<Mutex<String>>,
    finishing: bool,
    cancelled: bool,
}

struct Inner {
    job: Mutex<Option<Job>>,
    counter: AtomicU64,
    /// Called from the export threads whenever the state changes.
    on_change: Box<dyn Fn(&ExportState) + Send + Sync>,
}

/// One export at a time: the previous result stays readable until it is dismissed or replaced.
#[derive(Clone)]
pub struct Exports(Arc<Inner>);

fn kill(pids: &[u32]) {
    for pid in pids {
        // SAFETY: plain signal to a child process we spawned
        unsafe { libc::kill(*pid as i32, libc::SIGKILL) };
    }
}

impl Exports {
    pub fn new(on_change: impl Fn(&ExportState) + Send + Sync + 'static) -> Exports {
        Exports(Arc::new(Inner { job: Mutex::new(None), counter: AtomicU64::new(0), on_change: Box::new(on_change) }))
    }

    pub fn state(&self) -> ExportState {
        self.0.job.lock().unwrap().as_ref().map(|j| j.state.clone()).unwrap_or_else(ExportState::idle)
    }

    /// Ends the export `id`: kills ffmpeg, and publishes the file or removes the partial one.
    fn finish(&self, id: &str, error: Option<String>) {
        let mut guard = self.0.job.lock().unwrap();
        let Some(job) = guard.as_mut().filter(|j| j.id == id && j.state.status == Status::Running && !j.finishing) else { return };
        job.finishing = true;
        kill(&job.pids);
        let mut error = error;
        if error.is_none() {
            match std::fs::rename(&job.part, &job.state.output_path) {
                Ok(()) => job.state.progress = 1.0,
                Err(e) => error = Some(format!("Could not write {}: {e}", job.state.output_path)),
            }
        }
        if error.is_some() {
            let _ = std::fs::remove_file(&job.part);
        }
        job.state.status = if error.is_some() { Status::Error } else { Status::Done };
        job.state.error = error;
        let state = job.state.clone();
        if job.cancelled {
            *guard = None;
        }
        drop(guard);
        (self.0.on_change)(&state);
    }

    /// Marks the running export cancelled and returns its id.
    fn mark_cancelled(&self, dismiss_finished: bool) -> Option<String> {
        let mut guard = self.0.job.lock().unwrap();
        match guard.as_mut() {
            Some(j) if j.state.status == Status::Running => {
                j.cancelled = true;
                Some(j.id.clone())
            }
            _ => {
                if dismiss_finished {
                    *guard = None;
                }
                None
            }
        }
    }

    /// Called when the app quits: stops a running export without leaving a partial file behind.
    pub fn shutdown(&self) {
        if let Some(id) = self.mark_cancelled(false) {
            self.finish(&id, Some("Cancelled".into()));
        }
    }

    /// Cancels a running export, or dismisses a finished one.
    pub fn cancel(&self) {
        if let Some(id) = self.mark_cancelled(true) {
            self.finish(&id, Some("Cancelled".into()));
        }
    }

    fn set_progress(&self, id: &str, percent: u32) {
        let mut guard = self.0.job.lock().unwrap();
        if let Some(j) = guard.as_mut().filter(|j| j.id == id && j.state.status == Status::Running) {
            j.state.progress = percent as f64 / 100.0;
            let state = j.state.clone();
            drop(guard);
            (self.0.on_change)(&state);
        }
    }

    /// Validates the request, registers the job and runs it on its own thread.
    pub fn start(&self, opts: ExportOptions) -> Result<ExportState, String> {
        if ffmpeg::path().is_err() {
            return Err("ffmpeg binary not found".into());
        }
        let ExportOptions { input_path, output_path, params, edit, short_side, fps, quality, encoder } = opts;
        if !Path::new(&input_path).is_absolute() || !Path::new(&input_path).is_file() {
            return Err("input file not found".into());
        }
        let out = Path::new(&output_path);
        if !out.is_absolute() || out.extension().and_then(|e| e.to_str()).map(|e| e.to_lowercase()) != Some("mp4".into()) {
            return Err("output must be an absolute .mp4 path".into());
        }
        // even, within 240..2160 (a missing or zero size means 1080)
        let short_side = ((short_side.filter(|h| *h > 0).unwrap_or(1080) as f64 / 2.0).round() * 2.0).clamp(240.0, 2160.0) as u32;
        let fps = fps.filter(|f| f.is_finite() && *f > 0.0).unwrap_or(0.0);

        let id = format!("{}-{}", std::process::id(), self.0.counter.fetch_add(1, Ordering::Relaxed));
        let state = ExportState {
            status: Status::Running,
            progress: 0.0,
            error: None,
            name: Path::new(&input_path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            output_path: output_path.clone(),
        };
        {
            let mut guard = self.0.job.lock().unwrap();
            if guard.as_ref().is_some_and(|j| j.state.status == Status::Running) {
                return Err("An export is already running".into());
            }
            *guard = Some(Job { id: id.clone(), state: state.clone(), part: format!("{output_path}.part"), pids: Vec::new(), log: Arc::new(Mutex::new(String::new())), finishing: false, cancelled: false });
        }
        (self.0.on_change)(&state);
        let exports = self.clone();
        std::thread::spawn(move || {
            let result = exports.work(&id, &input_path, &Settings { params, edit, short_side, fps, quality, encoder });
            exports.finish(&id, result.err());
        });
        Ok(state)
    }
}

fn append_log(log: &Mutex<String>, chunk: &[u8]) {
    let mut l = log.lock().unwrap();
    l.push_str(&String::from_utf8_lossy(chunk));
    if l.len() > 3000 {
        let mut cut = l.len() - 3000;
        while !l.is_char_boundary(cut) {
            cut += 1;
        }
        l.drain(..cut);
    }
}

/// Decode with ffmpeg, render on the GPU (src/render.rs), encode with ffmpeg.
impl Exports {
fn work(&self, id: &str, input: &str, settings: &Settings) -> Result<(), String> {
    let Settings { params, edit, short_side, fps: fps_req, quality, encoder: encoder_kind } = settings;
    let (short_side, fps_req) = (*short_side, *fps_req);
    // the video's own upright size; the crop window and the output size follow from it
    let info = ffmpeg::probe(input, None)?;
    let fps = if fps_req > 0.0 { fps_req } else { (info.fps * 1000.0).round() / 1000.0 };
    let (start, end) = edit.range(info.duration);
    let duration = end - start;
    let (out_width, out_height) = edit.crop.output_size(info.width, info.height, short_side);
    let crop = (!edit.crop.is_identity()).then(|| edit.crop.rect(info.width, info.height));
    let total_frames = ((duration * fps).round() as u64).max(1);
    let target = ffmpeg::Target { width: out_width, height: out_height, fps };
    let cut = ffmpeg::Cut { start, duration: edit.trim.map(|_| duration) };
    let mut renderer = Renderer::new()?;

    let (part, log) = {
        let guard = self.0.job.lock().unwrap();
        match guard.as_ref().filter(|j| j.id == id && !j.finishing) {
            Some(j) => (j.part.clone(), j.log.clone()),
            None => return Ok(()), // cancelled while probing
        }
    };

    let mut decoder = ffmpeg::spawn_decoder(input, crop, target, cut)?;
    let mut encoder = match ffmpeg::spawn_encoder(input, &part, target, cut, encoder_kind.codec(*quality)) {
        Ok(e) => e,
        Err(e) => {
            let _ = decoder.kill();
            return Err(e);
        }
    };
    {
        let mut guard = self.0.job.lock().unwrap();
        let pids = vec![decoder.id(), encoder.id()];
        match guard.as_mut().filter(|j| j.id == id && !j.finishing) {
            Some(j) => j.pids = pids,
            None => {
                kill(&pids);
                return Ok(());
            }
        }
    }
    for stderr in [decoder.stderr.take().map(|s| Box::new(s) as Box<dyn Read + Send>), encoder.stderr.take().map(|s| Box::new(s) as Box<dyn Read + Send>)].into_iter().flatten() {
        let log = log.clone();
        std::thread::spawn(move || {
            let (mut stderr, mut buf) = (stderr, [0u8; 1024]);
            while let Ok(n) = stderr.read(&mut buf) {
                if n == 0 {
                    break;
                }
                append_log(&log, &buf[..n]);
            }
        });
    }

    let mut from = decoder.stdout.take().ok_or("no decoder output")?;
    let mut to = encoder.stdin.take().ok_or("no encoder input")?;
    let frame_len = (out_width * out_height * 4) as usize;
    // Three stages overlap: the decoder pipe is read ahead and the encoder pipe written behind the GPU work.
    // A cancel kills both ffmpeg processes, which ends the read or the write and so the whole chain.
    let (frames_tx, frames_rx) = std::sync::mpsc::sync_channel::<Vec<u8>>(3);
    let reader = std::thread::spawn(move || {
        loop {
            let mut frame = vec![0u8; frame_len];
            if from.read_exact(&mut frame).is_err() || frames_tx.send(frame).is_err() {
                break;
            }
        }
    });
    let (out_tx, out_rx) = std::sync::mpsc::sync_channel::<Vec<u8>>(3);
    let writer = std::thread::spawn(move || {
        for out in out_rx {
            if to.write_all(&out).is_err() {
                break;
            }
        }
        // dropping the pipe lets the encoder write the file's end
    });
    let mut frames = 0u64;
    let mut last_percent = 0;
    for frame in frames_rx {
        // frame times come from the frame number, never the wall clock, so the same input gives the same file
        // measured on the source's clock, so a trimmed export looks like the same stretch in the preview
        let t = start + frames as f64 / fps;
        let out = renderer.render(&frame, out_width, out_height, params, t, t);
        if out_tx.send(out).is_err() {
            break;
        }
        frames += 1;
        let percent = ((frames as f64 / total_frames as f64).min(0.99) * 100.0) as u32;
        if percent != last_percent {
            last_percent = percent;
            self.set_progress(id, percent);
        }
    }
    drop(out_tx);
    let _ = writer.join();
    let _ = reader.join();
    let status = encoder.wait().map_err(|e| e.to_string())?;
    let _ = decoder.wait();
    let log = log.lock().unwrap().clone();
    let hardware = |e: String| if *encoder_kind == Encoder::Hardware { format!("{HARDWARE_FAILED}\n{e}") } else { e };
    if frames == 0 {
        return Err(hardware(if log.is_empty() { "No frames could be decoded".into() } else { log }));
    }
    if !status.success() {
        return Err(hardware(if log.is_empty() { format!("encoder exited with {status}") } else { log }));
    }
    Ok(())
}
}
