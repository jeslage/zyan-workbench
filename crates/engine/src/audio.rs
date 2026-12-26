//! Audio decoding for the preview: the file's first audio stream as interleaved stereo `f32` at a requested rate.

use ffmpeg_next as ff;
use ff::software::resampling;
use ff::util::channel_layout::ChannelLayout;
use ff::util::format::sample::{Sample, Type};
use ff::util::frame::audio::Audio as AudioFrame;
use ff::{format, media};

pub const CHANNELS: usize = 2;

pub struct AudioDecoder {
    input: format::context::Input,
    decoder: ff::decoder::Audio,
    resampler: resampling::Context,
    stream: usize,
    tick: f64,
    rate: u32,
    draining: bool,
    /// Media time of the next sample `next_chunk` will return.
    position: f64,
}

fn resampler_for(decoder: &ff::decoder::Audio, rate: u32) -> Result<resampling::Context, String> {
    resampling::Context::get(decoder.format(), decoder.channel_layout(), decoder.rate(), Sample::F32(Type::Packed), ChannelLayout::STEREO, rate).map_err(|e| e.to_string())
}

impl AudioDecoder {
    /// `None` when the file has no audio.
    pub fn open(path: &str, rate: u32) -> Result<Option<AudioDecoder>, String> {
        ff::init().map_err(|e| e.to_string())?;
        let input = format::input(path).map_err(|e| e.to_string())?;
        let Some(stream) = input.streams().best(media::Type::Audio) else { return Ok(None) };
        let index = stream.index();
        let tick = stream.time_base().numerator() as f64 / stream.time_base().denominator().max(1) as f64;
        let context = ff::codec::context::Context::from_parameters(stream.parameters()).map_err(|e| e.to_string())?;
        let mut decoder = context.decoder().audio().map_err(|e| e.to_string())?;
        if decoder.channel_layout().is_empty() {
            decoder.set_channel_layout(ChannelLayout::default(decoder.channels() as i32));
        }
        let resampler = resampler_for(&decoder, rate)?;
        Ok(Some(AudioDecoder { input, decoder, resampler, stream: index, tick, rate, draining: false, position: 0.0 }))
    }

    /// The next block of samples and the media time of its first sample, or `None` at the end.
    pub fn next_chunk(&mut self) -> Result<Option<(f64, Vec<f32>)>, String> {
        let mut raw = AudioFrame::empty();
        loop {
            if self.decoder.receive_frame(&mut raw).is_ok() {
                if let Some(pts) = raw.pts() {
                    // trust the container's time at the start of a run, then count samples so rounding can't accumulate
                    if self.position == 0.0 || (pts as f64 * self.tick - self.position).abs() > 0.05 {
                        self.position = pts as f64 * self.tick;
                    }
                }
                if raw.channel_layout().is_empty() {
                    raw.set_channel_layout(self.decoder.channel_layout());
                }
                // room for the extra samples when converting up, or the resampler's backlog would grow
                let capacity = raw.samples() * (self.rate as usize + 1) / self.decoder.rate().max(1) as usize + 64;
                let mut out = AudioFrame::new(Sample::F32(Type::Packed), capacity, ChannelLayout::STEREO);
                self.resampler.run(&raw, &mut out).map_err(|e| e.to_string())?;
                let samples = out.samples();
                let bytes = &out.data(0)[..samples * CHANNELS * 4];
                let pcm: Vec<f32> = bytes.as_chunks::<4>().0.iter().map(|b| f32::from_ne_bytes(*b)).collect();
                let time = self.position;
                self.position += samples as f64 / self.rate as f64;
                if pcm.is_empty() {
                    continue;
                }
                return Ok(Some((time, pcm)));
            }
            if self.draining {
                return Ok(None);
            }
            let mut fed = false;
            for (stream, packet) in self.input.packets() {
                if stream.index() == self.stream {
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

    /// Moves to `time`: the next chunk starts at or just before it, so the caller trims the lead.
    pub fn seek(&mut self, time: f64) -> Result<(), String> {
        let time = time.max(0.0);
        // the container-level seek takes microseconds, not stream ticks
        let target = (time * 1_000_000.0).round() as i64;
        self.input.seek(target, ..target).map_err(|e| e.to_string())?;
        self.decoder.flush();
        self.resampler = resampler_for(&self.decoder, self.rate)?;
        self.draining = false;
        self.position = 0.0;
        Ok(())
    }
}
