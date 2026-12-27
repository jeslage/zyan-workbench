//! Audio output for the preview. The sound card's position is the playback clock, so the picture follows the sound.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use zyan_engine::audio::{AudioDecoder, CHANNELS};

/// How much decoded sound is kept ready, in seconds.
const BUFFER_SECONDS: f64 = 0.4;

enum Cmd {
    Start(f64),
    Stop,
}

struct Shared {
    /// Interleaved stereo samples waiting for the sound card.
    ring: Mutex<VecDeque<f32>>,
    playing: AtomicBool,
    muted: AtomicBool,
    /// No more samples will be added after the ring runs dry.
    eof: AtomicBool,
    /// Media time (bits of an `f64`) at which the current run started, and frames played since.
    base: AtomicU64,
    played: AtomicU64,
    rate: u32,
}

pub struct Audio {
    commands: mpsc::Sender<Cmd>,
    shared: Arc<Shared>,
}

impl Audio {
    /// `None` when the file has no audio or no output device is available.
    pub fn open(path: &str) -> Option<Audio> {
        let (ready_tx, ready_rx) = mpsc::channel();
        let path = path.to_string();
        let (commands, rx) = mpsc::channel();
        std::thread::spawn(move || run(&path, rx, ready_tx));
        let shared = ready_rx.recv().ok()??;
        Some(Audio { commands, shared })
    }

    /// Plays from media time `time`.
    pub fn start(&self, time: f64) {
        // until the worker has refilled, the position holds at `time`
        self.shared.playing.store(false, Ordering::SeqCst);
        self.shared.base.store(time.to_bits(), Ordering::SeqCst);
        self.shared.played.store(0, Ordering::SeqCst);
        let _ = self.commands.send(Cmd::Start(time));
    }

    pub fn pause(&self) {
        let _ = self.commands.send(Cmd::Stop);
        self.shared.playing.store(false, Ordering::SeqCst);
    }

    pub fn set_muted(&self, muted: bool) {
        self.shared.muted.store(muted, Ordering::SeqCst);
    }

    /// Media time of the sample the sound card is playing.
    pub fn position(&self) -> f64 {
        f64::from_bits(self.shared.base.load(Ordering::SeqCst)) + self.shared.played.load(Ordering::SeqCst) as f64 / self.shared.rate as f64
    }

    /// The soundtrack has played out (it can be shorter than the picture).
    pub fn ended(&self) -> bool {
        self.shared.eof.load(Ordering::SeqCst) && self.shared.ring.lock().map(|r| r.is_empty()).unwrap_or(true)
    }
}

fn run(path: &str, commands: mpsc::Receiver<Cmd>, ready: mpsc::Sender<Option<Arc<Shared>>>) {
    // the cpal stream can't move between threads, so it is built and kept here
    let setup = || -> Option<(cpal::Stream, Arc<Shared>)> {
        let device = cpal::default_host().default_output_device()?;
        let config = device.default_output_config().ok()?;
        if config.sample_format() != cpal::SampleFormat::F32 {
            return None;
        }
        let config: cpal::StreamConfig = config.into();
        let channels = config.channels as usize;
        let shared = Arc::new(Shared {
            ring: Mutex::new(VecDeque::new()),
            playing: AtomicBool::new(false),
            muted: AtomicBool::new(false),
            eof: AtomicBool::new(false),
            base: AtomicU64::new(0f64.to_bits()),
            played: AtomicU64::new(0),
            rate: config.sample_rate,
        });
        let callback = shared.clone();
        let stream = device
            .build_output_stream(
                config,
                move |out: &mut [f32], _| {
                    let mut ring = callback.ring.try_lock().ok();
                    let on = callback.playing.load(Ordering::Relaxed);
                    let muted = callback.muted.load(Ordering::Relaxed);
                    let mut played = 0;
                    for frame in out.chunks_mut(channels) {
                        let (l, r) = match ring.as_mut() {
                            Some(ring) if on && ring.len() >= CHANNELS => {
                                played += 1;
                                (ring.pop_front().unwrap_or(0.0), ring.pop_front().unwrap_or(0.0))
                            }
                            _ => (0.0, 0.0),
                        };
                        let (l, r) = if muted { (0.0, 0.0) } else { (l, r) };
                        match frame.len() {
                            1 => frame[0] = (l + r) / 2.0,
                            _ => {
                                frame[0] = l;
                                frame[1] = r;
                                frame[2..].fill(0.0);
                            }
                        }
                    }
                    callback.played.fetch_add(played, Ordering::Relaxed);
                },
                |e| eprintln!("audio output: {e}"),
                None,
            )
            .ok()?;
        stream.play().ok()?;
        Some((stream, shared))
    };
    let Some((_stream, shared)) = setup() else {
        let _ = ready.send(None);
        return;
    };
    let mut decoder = match AudioDecoder::open(path, shared.rate) {
        Ok(Some(d)) => d,
        _ => {
            let _ = ready.send(None);
            return;
        }
    };
    let _ = ready.send(Some(shared.clone()));

    let target = (BUFFER_SECONDS * shared.rate as f64) as usize * CHANNELS;
    let mut active = false;
    // samples before this media time are dropped after a seek
    let mut skip_until = 0.0;
    loop {
        let wait = if active { Duration::from_millis(5) } else { Duration::from_secs(3600) };
        match commands.recv_timeout(wait) {
            Ok(Cmd::Start(time)) => {
                shared.ring.lock().unwrap().clear();
                shared.eof.store(false, Ordering::SeqCst);
                let _ = decoder.seek(time);
                skip_until = time;
                active = true;
                shared.base.store(time.to_bits(), Ordering::SeqCst);
                shared.played.store(0, Ordering::SeqCst);
                shared.playing.store(true, Ordering::SeqCst);
            }
            Ok(Cmd::Stop) => active = false,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
        while active && !shared.eof.load(Ordering::SeqCst) && shared.ring.lock().unwrap().len() < target {
            match decoder.next_chunk() {
                Ok(Some((time, mut pcm))) => {
                    let frames = pcm.len() / CHANNELS;
                    let end = time + frames as f64 / shared.rate as f64;
                    if end <= skip_until {
                        continue;
                    }
                    if time < skip_until {
                        let drop = ((skip_until - time) * shared.rate as f64) as usize * CHANNELS;
                        pcm.drain(..drop.min(pcm.len()));
                    }
                    shared.ring.lock().unwrap().extend(pcm);
                }
                _ => shared.eof.store(true, Ordering::SeqCst),
            }
        }
    }
}
