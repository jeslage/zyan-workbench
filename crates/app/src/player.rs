//! Preview playback. One worker thread owns the decoder and its own GPU renderer, so decoding and rendering never block the UI;
//! the UI sends commands and receives finished frames as images.

use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::RenderImage;
use zyan_engine::decoder::{Decoder, VideoFrame};
use zyan_engine::render::{Params, Renderer};

use crate::app::bgra_image;
use crate::audio::Audio;

/// Height frames are decoded and rendered at for the preview; the export always renders from the source's own frames.
pub const PREVIEW_HEIGHT: u32 = 720;

pub enum Command {
    Open(PathBuf),
    Play,
    Pause,
    Seek(f64),
    Params(Box<Params>),
    Loop(bool),
    /// Also send the untouched frame, for the before/after view.
    Compare(bool),
    Mute(bool),
}

pub enum Event {
    Loaded { width: u32, height: u32, duration: f64, has_audio: bool },
    Frame { time: f64, image: Arc<RenderImage>, original: Option<Arc<RenderImage>> },
    Playing(bool),
    Error(String),
}

pub struct Player {
    commands: mpsc::Sender<Command>,
}

impl Player {
    pub fn start() -> (Player, async_channel::Receiver<Event>) {
        let (commands, rx) = mpsc::channel();
        let (events, events_rx) = async_channel::unbounded();
        std::thread::spawn(move || Worker::new(events).run(rx));
        (Player { commands }, events_rx)
    }

    pub fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }
}

struct Worker {
    events: async_channel::Sender<Event>,
    renderer: Option<Renderer>,
    decoder: Option<Decoder>,
    params: Params,
    looping: bool,
    compare: bool,
    playing: bool,
    /// The frame on screen; paused re-renders start from it.
    current: Option<VideoFrame>,
    /// Decoded ahead of the clock.
    next: Option<VideoFrame>,
    /// Wall-clock moment and media time that playback is measured from.
    anchor: Option<(Instant, f64)>,
    audio: Option<Audio>,
    muted: bool,
    /// The soundtrack ran out before the picture; the wall clock carries on.
    audio_done: bool,
}

impl Worker {
    fn new(events: async_channel::Sender<Event>) -> Worker {
        let renderer = Renderer::new();
        let mut worker = Worker { events, renderer: None, decoder: None, params: Params::default(), looping: true, compare: false, playing: false, current: None, next: None, anchor: None, audio: None, muted: false, audio_done: false };
        match renderer {
            Ok(r) => worker.renderer = Some(r),
            Err(e) => worker.send(Event::Error(e)),
        }
        worker
    }

    fn send(&self, event: Event) {
        let _ = self.events.send_blocking(event);
    }

    /// Media time now: the sound card's position when there is sound, else the wall clock.
    fn media_now(&mut self) -> f64 {
        if let Some(audio) = self.audio.as_ref().filter(|_| !self.audio_done) {
            if !audio.ended() {
                return audio.position();
            }
            self.audio_done = true;
            self.anchor = Some((Instant::now(), audio.position()));
        }
        self.anchor.map_or(0.0, |(wall, media)| media + wall.elapsed().as_secs_f64())
    }

    /// How long until `frame` is due.
    fn remaining(&mut self, frame_time: f64) -> Duration {
        Duration::from_secs_f64((frame_time - self.media_now()).max(0.0))
    }

    fn run(mut self, rx: mpsc::Receiver<Command>) {
        loop {
            let next_time = self.next.as_ref().map(|n| n.time);
            let wait = match (self.playing, next_time) {
                // with sound the clock is the sound card's, so look again soon rather than trusting a long sleep
                (true, Some(t)) => Some(self.remaining(t).min(Duration::from_millis(if self.audio_done || self.audio.is_none() { 1000 } else { 10 }))),
                _ => None,
            };
            let first = match wait {
                Some(d) => match rx.recv_timeout(d) {
                    Ok(c) => Some(c),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                },
                None => match rx.recv() {
                    Ok(c) => Some(c),
                    Err(_) => return,
                },
            };
            // a slider drag floods the queue; only the last seek and the last params matter
            let mut commands: Vec<Command> = first.into_iter().chain(rx.try_iter()).collect();
            let last_seek = commands.iter().rposition(|c| matches!(c, Command::Seek(_)));
            let last_params = commands.iter().rposition(|c| matches!(c, Command::Params(_)));
            let mut index = 0;
            commands.retain(|c| {
                index += 1;
                match c {
                    Command::Seek(_) => last_seek == Some(index - 1),
                    Command::Params(_) => last_params == Some(index - 1),
                    _ => true,
                }
            });
            for command in commands {
                self.handle(command);
            }
            if self.playing {
                if let Some(t) = self.next.as_ref().map(|n| n.time) {
                    if self.remaining(t).is_zero() {
                        self.step();
                    }
                }
            }
        }
    }

    fn handle(&mut self, command: Command) {
        let result = match command {
            Command::Open(path) => self.open(path),
            Command::Play => self.play(),
            Command::Pause => {
                self.set_playing(false);
                Ok(())
            }
            Command::Seek(time) => self.seek(time),
            Command::Params(params) => {
                self.params = *params;
                self.show_current(true)
            }
            Command::Loop(on) => {
                self.looping = on;
                Ok(())
            }
            Command::Compare(on) => {
                self.compare = on;
                self.show_current(false)
            }
            Command::Mute(on) => {
                self.muted = on;
                if let Some(audio) = &self.audio {
                    audio.set_muted(on);
                }
                Ok(())
            }
        };
        if let Err(e) = result {
            self.set_playing(false);
            self.send(Event::Error(e));
        }
    }

    fn set_playing(&mut self, on: bool) {
        if !on {
            if let Some(audio) = &self.audio {
                audio.pause();
            }
        }
        if self.playing != on {
            self.playing = on;
            self.send(Event::Playing(on));
        }
    }

    fn open(&mut self, path: PathBuf) -> Result<(), String> {
        self.set_playing(false);
        self.current = None;
        self.next = None;
        let decoder = Decoder::open(&path.to_string_lossy(), PREVIEW_HEIGHT)?;
        self.audio = Audio::open(&path.to_string_lossy());
        if let Some(audio) = &self.audio {
            audio.set_muted(self.muted);
        }
        self.send(Event::Loaded { width: decoder.width, height: decoder.height, duration: decoder.duration, has_audio: self.audio.is_some() });
        self.decoder = Some(decoder);
        self.seek(0.0)
    }

    fn seek(&mut self, time: f64) -> Result<(), String> {
        let Some(decoder) = &mut self.decoder else { return Ok(()) };
        self.next = None;
        let frame = decoder.seek(time)?;
        self.current = frame;
        if self.playing {
            self.restart_clock();
            self.next = self.decoder.as_mut().and_then(|d| d.next_frame().ok().flatten());
        }
        self.show_current(true)
    }

    fn play(&mut self) -> Result<(), String> {
        let Some(decoder) = &mut self.decoder else { return Ok(()) };
        let at_end = self.current.as_ref().is_some_and(|f| decoder.duration > 0.0 && f.time >= decoder.duration - 1.5 / decoder.fps);
        if at_end || self.current.is_none() {
            self.seek(0.0)?;
        }
        let Some(decoder) = &mut self.decoder else { return Ok(()) };
        if self.next.is_none() {
            self.next = decoder.next_frame()?;
        }
        self.restart_clock();
        self.set_playing(true);
        Ok(())
    }

    /// Starts the clock (and the sound) from the frame on screen.
    fn restart_clock(&mut self) {
        let time = self.current.as_ref().map_or(0.0, |f| f.time);
        self.anchor = Some((Instant::now(), time));
        self.audio_done = false;
        if let Some(audio) = &self.audio {
            audio.start(time);
        }
    }

    /// Puts the due frame on screen, skipping any the decoder couldn't keep up with.
    fn step(&mut self) {
        let Some(mut frame) = self.next.take() else { return };
        loop {
            let Some(decoder) = &mut self.decoder else { return };
            match decoder.next_frame() {
                Ok(Some(following)) => {
                    let late = self.remaining(following.time).is_zero();
                    if late {
                        frame = following;
                    } else {
                        self.next = Some(following);
                        break;
                    }
                }
                Ok(None) => break,
                Err(e) => {
                    self.send(Event::Error(e));
                    break;
                }
            }
        }
        self.current = Some(frame);
        if let Err(e) = self.show_current(false) {
            self.send(Event::Error(e));
        }
        if self.next.is_none() {
            // end of the file
            if self.looping {
                let _ = self.seek(0.0);
                self.restart_clock();
                self.next = self.decoder.as_mut().and_then(|d| d.next_frame().ok().flatten());
            } else {
                self.set_playing(false);
            }
        }
    }

    /// Renders and publishes the current frame. `reset` drops the trails' history, which a jump or a settings change makes stale.
    fn show_current(&mut self, reset: bool) -> Result<(), String> {
        let (Some(frame), Some(renderer), Some(decoder)) = (&self.current, &mut self.renderer, &self.decoder) else { return Ok(()) };
        if reset {
            renderer.reset_history();
        }
        let (w, h) = (decoder.width, decoder.height);
        let rendered = renderer.render(&frame.rgba, w, h, &self.params, frame.time, frame.time);
        let original = self.compare.then(|| bgra_image(frame.rgba.clone(), w, h));
        self.send(Event::Frame { time: frame.time, image: bgra_image(rendered, w, h), original });
        Ok(())
    }
}
