//! A seekable in-process video decoder for the preview (the export still pipes through the ffmpeg binary).

use crate::edit::{Crop, Rect};
use ffmpeg_next as ff;
use ff::software::scaling;
use ff::util::frame::video::Video;
use ff::{format, media, Rational};

pub struct VideoFrame {
    /// Presentation time in seconds.
    pub time: f64,
    pub rgba: Vec<u8>,
}

pub struct Decoder {
    input: format::context::Input,
    decoder: ff::decoder::Video,
    scaler: scaling::Context,
    stream: usize,
    /// Seconds per timestamp tick.
    tick: f64,
    /// Counter-clockwise degrees the picture must be turned to display upright (phone videos), 0, 90, 180 or 270.
    rotation: u32,
    draining: bool,
    pub fps: f64,
    pub duration: f64,
    /// Size of the frames `next_frame` returns, after scaling, rotation and crop.
    pub width: u32,
    pub height: u32,
    /// The video's own upright size, before any scaling or crop.
    pub source_width: u32,
    pub source_height: u32,
    max_height: u32,
    crop: Crop,
    /// The size frames are scaled to as stored (before rotation), and as upright (before the crop).
    scaled: (u32, u32),
    upright: (u32, u32),
    window: Rect,
}

// The libav contexts inside (swscale's holds a raw pointer) have no thread affinity and a Decoder is only ever used by one
// thread at a time; it is handed over whole, never shared.
unsafe impl Send for Decoder {}

fn rational(r: Rational) -> f64 {
    r.numerator() as f64 / r.denominator().max(1) as f64
}

/// The display-matrix side data as a rotation, like ffmpeg's `av_display_rotation_get`.
fn rotation_of(stream: &format::stream::Stream) -> u32 {
    for sd in stream.side_data() {
        if sd.kind() == ff::codec::packet::side_data::Type::DisplayMatrix && sd.data().len() >= 36 {
            let m = |i: usize| i32::from_ne_bytes(sd.data()[i * 4..i * 4 + 4].try_into().unwrap()) as f64;
            let degrees = -m(1).atan2(m(0)).to_degrees();
            return ((degrees / 90.0).round() as i32).rem_euclid(4) as u32 * 90;
        }
    }
    0
}

impl Decoder {
    /// Opens `path`; frames come out at most `max_height` tall (even sizes).
    pub fn open(path: &str, max_height: u32) -> Result<Decoder, String> {
        Self::open_threaded(path, max_height, 0)
    }

    /// Like `open`, but decoding on one thread: a frame comes out right after its packet instead of after a pipeline of
    /// them has filled, which is what a single thumbnail wants.
    pub fn open_single_thread(path: &str, max_height: u32) -> Result<Decoder, String> {
        Self::open_threaded(path, max_height, 1)
    }

    fn open_threaded(path: &str, max_height: u32, threads: usize) -> Result<Decoder, String> {
        ff::init().map_err(|e| e.to_string())?;
        let input = format::input(path).map_err(|e| e.to_string())?;
        let stream = input.streams().best(media::Type::Video).ok_or("No video stream")?;
        let index = stream.index();
        let tick = rational(stream.time_base());
        let fps = Some(rational(stream.avg_frame_rate())).filter(|f| *f > 0.0).unwrap_or(30.0);
        let rotation = rotation_of(&stream);
        let mut context = ff::codec::context::Context::from_parameters(stream.parameters()).map_err(|e| e.to_string())?;
        context.set_threading(ff::threading::Config { kind: ff::threading::Type::Frame, count: threads });
        let decoder = context.decoder().video().map_err(|e| e.to_string())?;
        let duration = if input.duration() > 0 { input.duration() as f64 / 1_000_000.0 } else { 0.0 };

        let (sw, sh) = if rotation.is_multiple_of(180) { (decoder.width(), decoder.height()) } else { (decoder.height(), decoder.width()) };
        let crop = Crop::default();
        let (scaler, scaled, upright, window) = Self::layout(&decoder, rotation, (sw, sh), &crop, max_height)?;
        Ok(Decoder { input, decoder, scaler, stream: index, tick, rotation, draining: false, fps, duration, width: window.w, height: window.h, source_width: sw, source_height: sh, max_height, crop, scaled, upright, window })
    }

    /// Sizes everything for a crop: frames are scaled so the cropped window is at most `max_height` tall (never above the source's
    /// own resolution), then cropped.
    #[allow(clippy::type_complexity)]
    fn layout(decoder: &ff::decoder::Video, rotation: u32, source: (u32, u32), crop: &Crop, max_height: u32) -> Result<(scaling::Context, (u32, u32), (u32, u32), Rect), String> {
        let window = crop.rect(source.0, source.1);
        let factor = (max_height as f64 / window.h as f64).min(1.0);
        let even = |v: f64| ((v / 2.0).round() as u32 * 2).max(2);
        let upright = (even(source.0 as f64 * factor), even(source.1 as f64 * factor));
        // scale in the stored orientation, rotate afterwards
        let scaled = if rotation.is_multiple_of(180) { upright } else { (upright.1, upright.0) };
        let scaler = scaling::Context::get(decoder.format(), decoder.width(), decoder.height(), format::Pixel::RGBA, scaled.0, scaled.1, scaling::Flags::BICUBIC).map_err(|e| e.to_string())?;
        Ok((scaler, scaled, upright, crop.rect(upright.0, upright.1)))
    }

    /// Changes the crop; frames decoded from here on come out cropped (the caller re-seeks to refresh what is on screen).
    pub fn set_crop(&mut self, crop: Crop) -> Result<(), String> {
        let (scaler, scaled, upright, window) = Self::layout(&self.decoder, self.rotation, (self.source_width, self.source_height), &crop, self.max_height)?;
        self.scaler = scaler;
        self.scaled = scaled;
        self.upright = upright;
        self.window = window;
        self.width = window.w;
        self.height = window.h;
        self.crop = crop;
        Ok(())
    }

    fn convert(&mut self, raw: &Video) -> Result<Vec<u8>, String> {
        let mut out = Video::empty();
        self.scaler.run(raw, &mut out).map_err(|e| e.to_string())?;
        let (w, h) = (self.scaled.0 as usize, self.scaled.1 as usize);
        let stride = out.stride(0);
        let data = out.data(0);
        let mut tight = Vec::with_capacity(w * h * 4);
        for row in data.chunks(stride).take(h) {
            tight.extend_from_slice(&row[..w * 4]);
        }
        let upright = rotate(tight, w, h, self.rotation);
        Ok(cut(upright, self.upright.0 as usize, self.window))
    }

    /// The next frame in decode order, or `None` at the end of the file.
    pub fn next_frame(&mut self) -> Result<Option<VideoFrame>, String> {
        let mut raw = Video::empty();
        loop {
            if self.decoder.receive_frame(&mut raw).is_ok() {
                let time = raw.pts().or(raw.timestamp()).unwrap_or(0) as f64 * self.tick;
                return Ok(Some(VideoFrame { time, rgba: self.convert(&raw)? }));
            }
            if self.draining {
                return Ok(None);
            }
            let mut fed = false;
            for (stream, packet) in self.input.packets() {
                if stream.index() == self.stream {
                    // a corrupt packet shouldn't end playback
                    let _ = self.decoder.send_packet(&packet);
                    fed = true;
                    break;
                }
            }
            if !fed {
                self.draining = true;
                let _ = self.decoder.send_eof();
            }
        }
    }

    /// The first frame at or after the keyframe before `time`, without decoding forward to `time`: quick, and as good as
    /// any for a thumbnail.
    pub fn keyframe_at(&mut self, time: f64) -> Result<Option<VideoFrame>, String> {
        let target = (time.max(0.0) * 1_000_000.0).round() as i64;
        self.input.seek(target, ..target).map_err(|e| e.to_string())?;
        self.decoder.flush();
        self.draining = false;
        self.next_frame()
    }

    /// Frame-exact seek: the first frame at or after `time` (the last frame when `time` is past the end).
    pub fn seek(&mut self, time: f64) -> Result<Option<VideoFrame>, String> {
        let time = time.max(0.0);
        // the container-level seek takes microseconds, not stream ticks
        let target = (time * 1_000_000.0).round() as i64;
        self.input.seek(target, ..target).map_err(|e| e.to_string())?;
        self.decoder.flush();
        self.draining = false;
        let mut last = None;
        // half a frame of slack so rounding in the container's timestamps can't skip the wanted frame
        while let Some(frame) = self.next_frame()? {
            if frame.time >= time - 0.5 / self.fps {
                return Ok(Some(frame));
            }
            last = Some(frame);
        }
        Ok(last)
    }
}

/// Turns tight RGBA counter-clockwise by `degrees` (0, 90, 180, 270).
fn rotate(src: Vec<u8>, w: usize, h: usize, degrees: u32) -> Vec<u8> {
    if degrees == 0 {
        return src;
    }
    let mut dst = vec![0u8; src.len()];
    for y in 0..h {
        for x in 0..w {
            let (dx, dy, dw) = match degrees {
                90 => (y, w - 1 - x, h),
                180 => (w - 1 - x, h - 1 - y, w),
                _ => (h - 1 - y, x, h),
            };
            let from = (y * w + x) * 4;
            let to = (dy * dw + dx) * 4;
            dst[to..to + 4].copy_from_slice(&src[from..from + 4]);
        }
    }
    dst
}

/// The `window` part of a tight RGBA picture `width` pixels wide.
fn cut(src: Vec<u8>, width: usize, window: Rect) -> Vec<u8> {
    if window.w as usize == width && window.x == 0 && window.y == 0 && src.len() == width * window.h as usize * 4 {
        return src;
    }
    let mut out = Vec::with_capacity(window.w as usize * window.h as usize * 4);
    for row in window.y..window.y + window.h {
        let start = (row as usize * width + window.x as usize) * 4;
        out.extend_from_slice(&src[start..start + window.w as usize * 4]);
    }
    out
}
