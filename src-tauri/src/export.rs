use crate::ffmpeg;
use serde::Serialize;
use serde_json::Value;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};
use zyan_lib::render::{Params, Renderer};

/// What the UI sees (`export:state` event and `export_state`).
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ExportState {
    status: &'static str,
    progress: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    /// Source file name.
    name: String,
    output_path: String,
}

const IDLE: ExportState = ExportState { status: "idle", progress: 0.0, error: None, name: String::new(), output_path: String::new() };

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

/// One export at a time: the previous result stays readable until it is dismissed or replaced.
#[derive(Default)]
pub struct Exports {
    job: Mutex<Option<Job>>,
    counter: AtomicU64,
}

fn kill(pids: &[u32]) {
    for pid in pids {
        // SAFETY: plain signal to a child process we spawned
        unsafe { libc::kill(*pid as i32, libc::SIGKILL) };
    }
}

/// Ends the export `id`: kills ffmpeg, and publishes the file or removes the partial one.
fn finish(app: &AppHandle, id: &str, error: Option<String>) {
    let exports = app.state::<Exports>();
    let mut guard = exports.job.lock().unwrap();
    let Some(job) = guard.as_mut().filter(|j| j.id == id && j.state.status == "running" && !j.finishing) else { return };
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
    job.state.status = if error.is_some() { "error" } else { "done" };
    job.state.error = error;
    let state = job.state.clone();
    if job.cancelled {
        *guard = None;
    }
    drop(guard);
    let _ = app.emit("export:state", state);
}

/// Called when the app quits: stops a running export without leaving a partial file behind.
pub fn shutdown(app: &AppHandle) {
    let id = {
        let exports = app.state::<Exports>();
        let mut guard = exports.job.lock().unwrap();
        match guard.as_mut() {
            Some(j) if j.state.status == "running" => {
                j.cancelled = true;
                Some(j.id.clone())
            }
            _ => None,
        }
    };
    if let Some(id) = id {
        finish(app, &id, Some("Cancelled".into()));
    }
}

#[tauri::command]
pub fn export_state(exports: State<Exports>) -> ExportState {
    exports.job.lock().unwrap().as_ref().map(|j| j.state.clone()).unwrap_or(IDLE)
}

/// Cancels a running export, or dismisses a finished one.
#[tauri::command]
pub fn cancel_export(app: AppHandle, exports: State<Exports>) {
    let running = {
        let mut guard = exports.job.lock().unwrap();
        match guard.as_mut() {
            Some(j) if j.state.status == "running" => {
                j.cancelled = true;
                Some(j.id.clone())
            }
            _ => {
                *guard = None;
                None
            }
        }
    };
    if let Some(id) = running {
        finish(&app, &id, Some("Cancelled".into()));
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
fn work(app: &AppHandle, id: &str, input: &str, params: &Params, height: u32, fps_req: f64) -> Result<(), String> {
    let info = ffmpeg::probe(input, height)?;
    let fps = if fps_req > 0.0 { fps_req } else { (info.fps * 1000.0).round() / 1000.0 };
    let total_frames = ((info.duration * fps).round() as u64).max(1);
    let mut renderer = Renderer::new()?;

    let (part, log) = {
        let exports = app.state::<Exports>();
        let guard = exports.job.lock().unwrap();
        match guard.as_ref().filter(|j| j.id == id && !j.finishing) {
            Some(j) => (j.part.clone(), j.log.clone()),
            None => return Ok(()), // cancelled while probing
        }
    };

    let mut decoder = ffmpeg::spawn_decoder(input, info.width, info.height, fps)?;
    let mut encoder = match ffmpeg::spawn_encoder(input, &part, info.width, info.height, fps) {
        Ok(e) => e,
        Err(e) => {
            let _ = decoder.kill();
            return Err(e);
        }
    };
    {
        let exports = app.state::<Exports>();
        let mut guard = exports.job.lock().unwrap();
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
    let frame_len = (info.width * info.height * 4) as usize;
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
        let t = frames as f64 / fps;
        let out = renderer.render(&frame, info.width, info.height, params, t, t);
        if out_tx.send(out).is_err() {
            break;
        }
        frames += 1;
        let percent = ((frames as f64 / total_frames as f64).min(0.99) * 100.0) as u32;
        if percent != last_percent {
            last_percent = percent;
            let exports = app.state::<Exports>();
            let mut guard = exports.job.lock().unwrap();
            if let Some(j) = guard.as_mut().filter(|j| j.id == id && j.state.status == "running") {
                j.state.progress = percent as f64 / 100.0;
                let _ = app.emit("export:state", j.state.clone());
            }
        }
    }
    drop(out_tx);
    let _ = writer.join();
    let _ = reader.join();
    let status = encoder.wait().map_err(|e| e.to_string())?;
    let _ = decoder.wait();
    let log = log.lock().unwrap().clone();
    if frames == 0 {
        return Err(if log.is_empty() { "No frames could be decoded".into() } else { log });
    }
    if !status.success() {
        return Err(if log.is_empty() { format!("encoder exited with {status}") } else { log });
    }
    Ok(())
}

#[tauri::command]
pub fn start_export(app: AppHandle, exports: State<Exports>, input_path: String, output_path: String, params: Value, height: Option<f64>, fps: Option<f64>) -> Result<ExportState, String> {
    if ffmpeg::path().is_err() {
        return Err("ffmpeg binary not found".into());
    }
    if !Path::new(&input_path).is_absolute() || !Path::new(&input_path).is_file() {
        return Err("input file not found".into());
    }
    let out = Path::new(&output_path);
    if !out.is_absolute() || out.extension().and_then(|e| e.to_str()).map(|e| e.to_lowercase()) != Some("mp4".into()) {
        return Err("output must be an absolute .mp4 path".into());
    }
    let params: Params = serde_json::from_value(params).map_err(|e| format!("invalid settings: {e}"))?;
    // even, within 240..2160 (a missing or zero height means 1080)
    let height = ((height.filter(|h| *h > 0.0).unwrap_or(1080.0) / 2.0).round() * 2.0).clamp(240.0, 2160.0) as u32;
    let fps = fps.filter(|f| f.is_finite() && *f > 0.0).unwrap_or(0.0);

    let id = format!("{}-{}", std::process::id(), exports.counter.fetch_add(1, Ordering::Relaxed));
    let state = ExportState {
        status: "running",
        progress: 0.0,
        error: None,
        name: Path::new(&input_path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        output_path: output_path.clone(),
    };
    {
        let mut guard = exports.job.lock().unwrap();
        if guard.as_ref().is_some_and(|j| j.state.status == "running") {
            return Err("An export is already running".into());
        }
        *guard = Some(Job { id: id.clone(), state: state.clone(), part: format!("{output_path}.part"), pids: Vec::new(), log: Arc::new(Mutex::new(String::new())), finishing: false, cancelled: false });
    }
    let _ = app.emit("export:state", state.clone());
    std::thread::spawn(move || {
        let result = work(&app, &id, &input_path, &params, height, fps);
        finish(&app, &id, result.err());
    });
    Ok(state)
}
