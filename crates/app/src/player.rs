//! Preview playback. One worker thread owns the decoder and its own GPU renderer, so decoding and rendering never block the UI;
//! the UI sends commands and receives finished frames as images.

use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::RenderImage;
use zyan_engine::decoder::{Decoder, VideoFrame};
use zyan_engine::edit::{Crop, Edit};
use zyan_engine::render::{Params, Renderer};

use crate::app::bgra_image;
use crate::audio::Audio;

/// Height frames are decoded and rendered at for the preview; the export always renders from the source's own frames.
pub const PREVIEW_HEIGHT: u32 = 720;

pub enum Command {
    /// A video, with the trim and crop it is to start with (so its first frame is already cut right).
    Open(PathBuf, Box<Edit>),
    Play,
    Pause,
    Seek(f64),
    Params(Box<Params>),
    Loop(bool),
    /// Show the untouched frame instead of the effect.
    Original(bool),
    Mute(bool),
    /// Trim and crop; takes effect on the picture at once.
    Edit(Box<Edit>),
    /// The crop window is being dragged: show the whole frame, untouched.
    Adjusting(bool),
}

pub enum Event {
    /// `width` and `height` are the video's own upright size.
    Loaded { width: u32, height: u32, duration: f64, fps: f64, has_audio: bool },
    /// `width` and `height` are the picture's (the crop's) size.
    Frame { time: f64, image: Arc<RenderImage>, width: u32, height: u32 },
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

/// A second decoder, already at the start of the range with its first two frames in hand, so looping can swap to it
/// instead of waiting for a seek (up to a quarter of a second on a heavy clip).
struct Spare {
    decoder: Decoder,
    head: Vec<VideoFrame>,
}

struct Worker {
    path: Option<PathBuf>,
    spare: Option<Spare>,
    /// A thread is getting a spare ready.
    preparing: bool,
    /// Bumped when the range start or crop changes, so a spare made for the old one is ignored.
    spare_gen: u64,
    spare_tx: mpsc::Sender<(u64, Option<Spare>)>,
    spare_rx: mpsc::Receiver<(u64, Option<Spare>)>,
    events: async_channel::Sender<Event>,
    renderer: Option<Renderer>,
    decoder: Option<Decoder>,
    params: Params,
    looping: bool,
    original: bool,
    edit: Edit,
    adjusting: bool,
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
        let (spare_tx, spare_rx) = mpsc::channel();
        let mut worker = Worker { path: None, spare: None, preparing: false, spare_gen: 0, spare_tx, spare_rx, events, renderer: None, decoder: None, params: Params::default(), looping: true, original: false, edit: Edit::default(), adjusting: false, playing: false, current: None, next: None, anchor: None, audio: None, muted: true, audio_done: false };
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
            Command::Open(path, edit) => self.open(path, *edit),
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
            Command::Original(on) => {
                self.original = on;
                self.show_current(false)
            }
            Command::Edit(edit) => {
                let crop_changed = edit.crop != self.edit.crop;
                let start_before = self.range().0;
                self.edit = *edit;
                if self.range().0 != start_before {
                    self.invalidate_spare();
                }
                // while adjusting, the screen shows the whole frame whatever the crop, and a trim needs no redraw
                if crop_changed && !self.adjusting {
                    self.apply_edit()
                } else {
                    Ok(())
                }
            }
            Command::Adjusting(on) => {
                self.adjusting = on;
                self.apply_edit()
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

    fn open(&mut self, path: PathBuf, edit: Edit) -> Result<(), String> {
        self.set_playing(false);
        self.invalidate_spare();
        self.path = Some(path.clone());
        self.current = None;
        self.next = None;
        self.edit = edit;
        self.adjusting = false;
        let mut decoder = Decoder::open(&path.to_string_lossy(), PREVIEW_HEIGHT)?;
        decoder.set_crop(self.edit.crop)?;
        self.audio = Audio::open(&path.to_string_lossy());
        if let Some(audio) = &self.audio {
            audio.set_muted(self.muted);
        }
        self.send(Event::Loaded { width: decoder.source_width, height: decoder.source_height, duration: decoder.duration, fps: decoder.fps, has_audio: self.audio.is_some() });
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
            self.next = self.next_in_range().ok().flatten();
        }
        self.show_current(true)
    }

    fn play(&mut self) -> Result<(), String> {
        let Some(decoder) = &self.decoder else { return Ok(()) };
        let (start, end) = self.range();
        let half = 1.5 / decoder.fps;
        // from outside the range, or from its last frame, play starts at the beginning of the range
        let outside = self.current.as_ref().is_none_or(|f| f.time < start - half || f.time >= end - half);
        if outside {
            self.seek(start)?;
        }
        if self.next.is_none() {
            self.next = self.next_in_range()?;
        }
        self.restart_clock();
        self.set_playing(true);
        self.prepare_spare(None);
        Ok(())
    }

    fn invalidate_spare(&mut self) {
        self.spare = None;
        self.preparing = false;
        self.spare_gen += 1;
    }

    fn poll_spare(&mut self) {
        while let Ok((generation, spare)) = self.spare_rx.try_recv() {
            if generation == self.spare_gen {
                self.preparing = false;
                self.spare = spare;
            }
        }
    }

    /// Gets a decoder ready at the start of the range on another thread (`reuse` is one to recycle, else a new one is opened).
    fn prepare_spare(&mut self, reuse: Option<Decoder>) {
        self.poll_spare();
        if !self.looping || self.preparing || self.spare.is_some() {
            return;
        }
        let Some(path) = self.path.clone() else { return };
        let crop = if self.adjusting { Crop::default() } else { self.edit.crop };
        let start = self.range().0;
        let (generation, tx) = (self.spare_gen, self.spare_tx.clone());
        self.preparing = true;
        std::thread::spawn(move || {
            let made = (|| -> Result<Spare, String> {
                let mut decoder = match reuse {
                    Some(d) => d,
                    None => {
                        let mut d = Decoder::open(&path.to_string_lossy(), PREVIEW_HEIGHT)?;
                        d.set_crop(crop)?;
                        d
                    }
                };
                let first = decoder.seek(start)?.ok_or("no frame")?;
                let second = decoder.next_frame()?.ok_or("no second frame")?;
                Ok(Spare { decoder, head: vec![first, second] })
            })();
            let _ = tx.send((generation, made.ok()));
        });
    }

    /// Jumps to the start of the range by swapping in the spare decoder; false when none is ready.
    fn wrap_with_spare(&mut self) -> bool {
        self.poll_spare();
        let Some(spare) = self.spare.take() else { return false };
        let end = self.range().1;
        let mut head = spare.head.into_iter();
        let (Some(first), Some(second)) = (head.next(), head.next()) else { return false };
        let half = 0.5 / spare.decoder.fps;
        if second.time >= end - half {
            return false;
        }
        let old = self.decoder.replace(spare.decoder);
        self.current = Some(first);
        self.next = Some(second);
        self.restart_clock();
        let _ = self.show_current(true);
        self.prepare_spare(old);
        true
    }

    /// The stretch that plays: the trim, else the whole video.
    fn range(&self) -> (f64, f64) {
        self.decoder.as_ref().map_or((0.0, 0.0), |d| self.edit.range(d.duration))
    }

    /// The next frame to show, or `None` once playback reaches the end of the video or of the trim.
    fn next_in_range(&mut self) -> Result<Option<VideoFrame>, String> {
        let end = self.range().1;
        let Some(decoder) = &mut self.decoder else { return Ok(None) };
        let half = 0.5 / decoder.fps;
        Ok(decoder.next_frame()?.filter(|f| f.time < end - half))
    }

    /// Applies the crop (the whole frame while it is being adjusted) and redraws the frame on screen.
    fn apply_edit(&mut self) -> Result<(), String> {
        let crop = if self.adjusting { Crop::default() } else { self.edit.crop };
        self.invalidate_spare();
        let Some(decoder) = &mut self.decoder else { return Ok(()) };
        decoder.set_crop(crop)?;
        let at = self.current.as_ref().map_or(0.0, |f| f.time);
        self.seek(at)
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
            match self.next_in_range() {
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
        if self.next.is_some() && self.looping && self.spare.is_none() && !self.preparing {
            self.prepare_spare(None);
        }
        if self.next.is_none() {
            // end of the file
            if self.looping {
                // seek() restarts the clock (and the sound) and fetches the next frame while playing
                if !self.wrap_with_spare() {
                    let _ = self.seek(self.range().0);
                }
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
        let pixels = if self.original || self.adjusting { frame.rgba.clone() } else { renderer.render(&frame.rgba, w, h, &self.params, frame.time, frame.time) };
        self.send(Event::Frame { time: frame.time, image: bgra_image(pixels, w, h), width: w, height: h });
        Ok(())
    }
}
