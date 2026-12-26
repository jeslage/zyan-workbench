//! A seekable in-process video decoder for the preview (the export still pipes through the ffmpeg binary).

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
    /// Size of the frames `next_frame` returns, after scaling and rotation.
    pub width: u32,
    pub height: u32,
    scaled: (u32, u32),
}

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
        ff::init().map_err(|e| e.to_string())?;
        let input = format::input(path).map_err(|e| e.to_string())?;
        let stream = input.streams().best(media::Type::Video).ok_or("No video stream")?;
        let index = stream.index();
        let tick = rational(stream.time_base());
        let fps = Some(rational(stream.avg_frame_rate())).filter(|f| *f > 0.0).unwrap_or(30.0);
        let rotation = rotation_of(&stream);
        let mut context = ff::codec::context::Context::from_parameters(stream.parameters()).map_err(|e| e.to_string())?;
        context.set_threading(ff::threading::Config { kind: ff::threading::Type::Frame, count: 0 });
        let decoder = context.decoder().video().map_err(|e| e.to_string())?;
        let duration = if input.duration() > 0 { input.duration() as f64 / 1_000_000.0 } else { 0.0 };

        let (sw, sh) = if rotation.is_multiple_of(180) { (decoder.width(), decoder.height()) } else { (decoder.height(), decoder.width()) };
        let height = (sh.min(max_height) / 2 * 2).max(2);
        let width = ((sw as f64 * height as f64 / sh as f64 / 2.0).round() as u32 * 2).max(2);
        // scale in the stored orientation, rotate afterwards
        let scaled = if rotation.is_multiple_of(180) { (width, height) } else { (height, width) };
        let scaler = scaling::Context::get(decoder.format(), decoder.width(), decoder.height(), format::Pixel::RGBA, scaled.0, scaled.1, scaling::Flags::BICUBIC).map_err(|e| e.to_string())?;
        Ok(Decoder { input, decoder, scaler, stream: index, tick, rotation, draining: false, fps, duration, width, height, scaled })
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
        Ok(rotate(tight, w, h, self.rotation))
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
