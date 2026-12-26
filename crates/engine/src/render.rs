//! The look, rendered natively with wgpu: a port of `ZyanRenderer` (src/effect/renderer.ts) and its two styles.
//!
//! Only the export uses this. The live preview still runs the WebGL renderer in the page, so any change to the
//! look has to be made in both places; `examples/parity.rs` compares the two.

use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use wgpu::util::DeviceExt;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Style {
    Blob,
    Trails,
}

/// `EffectParams` of src/effect/params.ts. Missing fields take the defaults, like `{ ...ZYAN_DEFAULTS, ...params }`.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Params {
    pub style: Style,
    pub blur: f64,
    pub threshold: f64,
    pub softness: f64,
    pub hardness: f64,
    pub goo: f64,
    pub contrast: f64,
    pub midpoint: f64,
    pub gamma: f64,
    pub saturation: f64,
    pub hue_shift: f64,
    pub color_keep: f64,
    pub grain: f64,
    pub grain_size: f64,
    pub temporal: f64,
    pub wobble: f64,
    pub hold_fps: f64,
    pub trail_length: f64,
    pub trail_mode: f64,
    pub trail_drift_x: f64,
    pub trail_drift_y: f64,
    pub trail_zoom: f64,
    pub trail_smear: f64,
    pub trail_hue: f64,
    pub duotone: f64,
    pub duo_dark: String,
    pub duo_light: String,
    pub duo_mid: String,
}

impl Default for Params {
    fn default() -> Self {
        Params {
            style: Style::Blob,
            blur: 1.6,
            threshold: 0.5,
            softness: 0.04,
            hardness: 0.7,
            goo: 0.5,
            contrast: 3.2,
            midpoint: 0.5,
            gamma: 1.0,
            saturation: 1.3,
            hue_shift: 0.0,
            color_keep: 1.0,
            grain: 0.04,
            grain_size: 1.5,
            temporal: 0.35,
            wobble: 0.15,
            hold_fps: 8.0,
            trail_length: 0.86,
            trail_mode: 0.85,
            trail_drift_x: 0.0,
            trail_drift_y: 0.0,
            trail_zoom: 1.0,
            trail_smear: 0.8,
            trail_hue: 0.0,
            duotone: 0.0,
            duo_dark: "#0a0a0a".into(),
            duo_light: "#7b8cff".into(),
            duo_mid: String::new(),
        }
    }
}

fn hex_to_rgb(hex: &str) -> [f64; 3] {
    let h = hex.strip_prefix('#').unwrap_or(hex);
    if h.len() != 6 || !h.is_ascii() {
        return [0.0; 3];
    }
    let c = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).map(|v| v as f64 / 255.0).unwrap_or(0.0);
    // one bad pair makes the whole colour invalid, like the regex in renderer.ts
    if (0..3).any(|i| u8::from_str_radix(&h[i * 2..i * 2 + 2], 16).is_err()) {
        return [0.0; 3];
    }
    [c(0), c(2), c(4)]
}

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const SHADERS: &str = include_str!("render.wgsl");

struct Tex {
    tex: wgpu::Texture,
    view: wgpu::TextureView,
}

struct Pipe {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
}

/// One direction of the separable blur; `wobble` only ever applies to the horizontal pass.
#[derive(Clone, Copy)]
struct Blur {
    dir: [f32; 2],
    sigma: f32,
    time: f32,
    wobble: f32,
}

#[derive(Clone, Copy)]
enum Pass {
    Blur,
    Shape,
    Temporal,
    Blit,
    Trail,
}

/// Buffers sized for the current frame size.
struct Targets {
    w: u32,
    h: u32,
    src: Tex,
    a: Tex,
    b: Tex,
    out: Tex,
    /// blob style: previous result for temporal smoothing
    hist: [Tex; 2],
    /// trails style: the accumulated trail
    trail: [Tex; 2],
    readback: wgpu::Buffer,
    padded_row: u32,
}

pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    sampler: wgpu::Sampler,
    pipes: [Pipe; 5],
    t: Option<Targets>,
    last_style: Option<Style>,
    hist_idx: usize,
    have_history: bool,
    trail_idx: usize,
    last_tick: i64,
    /// scratch for the flipped source rows
    flip_buf: Vec<u8>,
}

fn uniform(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_ne_bytes()).collect()
}

impl Renderer {
    pub fn new() -> Result<Renderer, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .map_err(|e| format!("No GPU available: {e}"))?;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).map_err(|e| format!("Could not open the GPU: {e}"))?;
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        // the shared head (vertex shader, helpers) is everything before the first `//#NAME` marker
        let mut parts = SHADERS.split("//#");
        let head = parts.next().unwrap();
        let sections: Vec<(&str, &str)> = parts.map(|s| s.split_once('\n').unwrap()).collect();
        let build = |name: &str, textures: u32| {
            let body = sections.iter().find(|(n, _)| *n == name).unwrap().1;
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(name), source: wgpu::ShaderSource::Wgsl(Cow::Owned(format!("{head}\n{body}"))) });
            let mut entries = vec![
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ];
            for i in 0..textures {
                entries.push(wgpu::BindGroupLayoutEntry {
                    binding: 2 + i,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                });
            }
            let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some(name), entries: &entries });
            let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some(name), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(name),
                layout: Some(&pl),
                vertex: wgpu::VertexState { module: &module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format: FORMAT, blend: None, write_mask: wgpu::ColorWrites::ALL })],
                }),
                primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            });
            Pipe { pipeline, layout }
        };
        let pipes = [build("BLUR", 1), build("SHAPE", 1), build("TEMPORAL", 2), build("BLIT", 2), build("TRAIL", 2)];

        Ok(Renderer { device, queue, sampler, pipes, t: None, last_style: None, hist_idx: 0, have_history: false, trail_idx: 0, last_tick: -1, flip_buf: Vec::new() })
    }

    fn tex(&self, w: u32, h: u32, usage: wgpu::TextureUsages) -> Tex {
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        Tex { tex, view }
    }

    /// A target we draw into and later sample from.
    fn target(&self, w: u32, h: u32) -> Tex {
        self.tex(w, h, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING)
    }

    fn resize(&mut self, w: u32, h: u32) {
        if self.t.as_ref().is_some_and(|t| t.w == w && t.h == h) {
            return;
        }
        let padded_row = (w * 4).div_ceil(256) * 256;
        let t = Targets {
            w,
            h,
            src: self.tex(w, h, wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING),
            a: self.target(w, h),
            b: self.target(w, h),
            out: self.tex(w, h, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC),
            hist: [self.target(w, h), self.target(w, h)],
            trail: [self.target(w, h), self.target(w, h)],
            readback: self.device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: padded_row as u64 * h as u64,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            }),
            padded_row,
        };
        self.t = Some(t);
        self.reset_history();
    }

    /// Forget every style's accumulated frames (new video, style change).
    pub fn reset_history(&mut self) {
        self.have_history = false;
        self.last_tick = -1;
    }

    /// One full-screen pass of `pass` into `out`, sampling `textures` (in binding order).
    fn pass(&self, enc: &mut wgpu::CommandEncoder, pass: Pass, out: &wgpu::TextureView, uniforms: &[f32], textures: &[&wgpu::TextureView]) {
        let pipe = &self.pipes[pass as usize];
        let ubuf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: &uniform(uniforms), usage: wgpu::BufferUsages::UNIFORM });
        let mut entries = vec![wgpu::BindGroupEntry { binding: 0, resource: ubuf.as_entire_binding() }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) }];
        for (i, v) in textures.iter().enumerate() {
            entries.push(wgpu::BindGroupEntry { binding: 2 + i as u32, resource: wgpu::BindingResource::TextureView(v) });
        }
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &pipe.layout, entries: &entries });
        let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: out, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        rp.set_pipeline(&pipe.pipeline);
        rp.set_bind_group(0, &group, &[]);
        rp.draw(0..4, 0..1);
    }

    fn blur_pass(&self, enc: &mut wgpu::CommandEncoder, input: &wgpu::TextureView, out: &wgpu::TextureView, b: Blur) {
        self.pass(enc, Pass::Blur, out, &[b.dir[0], b.dir[1], b.sigma, b.time, b.wobble, 1.0, 0.0, 0.0], &[input]);
    }

    fn shape_pass(&self, enc: &mut wgpu::CommandEncoder, input: &wgpu::TextureView, out: &wgpu::TextureView, p: &Params, hardness: f64, amount: f64) {
        let f = |v: f64| v as f32;
        self.pass(
            enc,
            Pass::Shape,
            out,
            &[f(p.threshold), f(p.softness), f(hardness), f(p.contrast), f(p.midpoint), f(p.gamma), f(p.saturation), f(p.hue_shift), f(p.color_keep), f(amount), 0.0, 0.0],
            &[input],
        );
    }

    /// Renders one RGBA frame (top row first, `w * h * 4` bytes) and returns the result in the same layout.
    /// `time` drives the wobble and the grain, `media_time` the trails' held frames; the export passes the same value for both.
    pub fn render(&mut self, rgba: &[u8], w: u32, h: u32, p: &Params, time: f64, media_time: f64) -> Vec<u8> {
        self.resize(w, h);
        if self.last_style != Some(p.style) {
            self.reset_history();
        }
        self.last_style = Some(p.style);

        let t = self.t.as_ref().unwrap();
        // texture row 0 is the bottom of the picture (as with UNPACK_FLIP_Y_WEBGL in the preview)
        let row = (w * 4) as usize;
        self.flip_buf.clear();
        for line in rgba.chunks_exact(row).rev() {
            self.flip_buf.extend_from_slice(line);
        }
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &t.src.tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &self.flip_buf,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );

        let mut enc = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let (tf, hf) = (time as f32, h as f64);
        let result = match p.style {
            Style::Blob => {
                let sigma = ((p.blur / 100.0) * hf) as f32;
                // blur -> shape (result in `a`)
                self.blur_pass(&mut enc, &t.src.view, &t.a.view, Blur { dir: [1.0 / w as f32, 0.0], sigma, time: tf, wobble: p.wobble as f32 });
                self.blur_pass(&mut enc, &t.a.view, &t.b.view, Blur { dir: [0.0, 1.0 / h as f32], sigma, time: tf, wobble: 0.0 });
                self.shape_pass(&mut enc, &t.b.view, &t.a.view, p, p.hardness, 1.0);
                if p.goo > 0.0 {
                    // The preview's horizontal pass here reads and writes `a` at once. WebGL rejects that draw (the
                    // "feedback loop" warning in AGENTS.md), so the look only ever had the vertical pass: same here.
                    let s2 = (sigma as f64 * 0.6) as f32;
                    self.blur_pass(&mut enc, &t.a.view, &t.b.view, Blur { dir: [0.0, 1.0 / h as f32], sigma: s2, time: tf, wobble: 0.0 });
                    self.shape_pass(&mut enc, &t.b.view, &t.a.view, p, p.hardness, p.goo);
                }
                // temporal smoothing against the previous frame
                let (prev, next) = (&t.hist[self.hist_idx], &t.hist[1 - self.hist_idx]);
                let mix_prev = if self.have_history { p.temporal as f32 } else { 0.0 };
                self.pass(&mut enc, Pass::Temporal, &next.view, &[mix_prev, 0.0, 0.0, 0.0], &[&t.a.view, &prev.view]);
                self.hist_idx = 1 - self.hist_idx;
                self.have_history = true;
                next.view.clone()
            }
            Style::Trails => {
                let tick = (media_time * p.hold_fps + 1e-6).floor() as i64;
                if tick != self.last_tick {
                    // seeking backwards or far forwards restarts the trail from the new frame
                    let reset = self.last_tick < 0 || tick < self.last_tick || tick - self.last_tick > 8;
                    let (prev, next) = (&t.trail[self.trail_idx], &t.trail[1 - self.trail_idx]);
                    let f = |v: f64| v as f32;
                    self.pass(
                        &mut enc,
                        Pass::Trail,
                        &next.view,
                        &[f(p.trail_length), f(p.trail_mode), f(p.trail_zoom), f(p.trail_smear), f(p.trail_hue), if reset { 1.0 } else { 0.0 }, 0.0, 0.0, f(p.trail_drift_x * 0.02), f(p.trail_drift_y * 0.02), 1.0 / w as f32, 1.0 / h as f32],
                        &[&t.src.view, &prev.view],
                    );
                    self.trail_idx = 1 - self.trail_idx;
                    self.last_tick = tick;
                }
                let sigma = ((p.blur / 100.0) * hf) as f32;
                self.blur_pass(&mut enc, &t.trail[self.trail_idx].view, &t.a.view, Blur { dir: [1.0 / w as f32, 0.0], sigma, time: tf, wobble: 0.0 });
                self.blur_pass(&mut enc, &t.a.view, &t.b.view, Blur { dir: [0.0, 1.0 / h as f32], sigma, time: tf, wobble: 0.0 });
                // hardness 0: contrast curve only, no blob mask
                self.shape_pass(&mut enc, &t.b.view, &t.a.view, p, 0.0, 1.0);
                t.a.view.clone()
            }
        };

        // final pass: duotone, grain
        let dk = hex_to_rgb(&p.duo_dark);
        let lt = hex_to_rgb(&p.duo_light);
        // no explicit midtone = straight blend of the two ends
        let mid = if p.duo_mid.is_empty() { [0, 1, 2].map(|i| (dk[i] + lt[i]) / 2.0) } else { hex_to_rgb(&p.duo_mid) };
        let c = |v: [f64; 3]| [v[0] as f32, v[1] as f32, v[2] as f32, 0.0];
        let (d, m, l) = (c(dk), c(mid), c(lt));
        self.pass(
            &mut enc,
            Pass::Blit,
            &t.out.view,
            &[0.0, p.grain as f32, p.grain_size as f32, tf, p.duotone as f32, 0.0, 0.0, 0.0, d[0], d[1], d[2], d[3], m[0], m[1], m[2], m[3], l[0], l[1], l[2], l[3], w as f32, h as f32, 0.0, 0.0],
            &[&result, &t.src.view],
        );

        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: &t.out.tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo { buffer: &t.readback, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(t.padded_row), rows_per_image: Some(h) } },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.queue.submit([enc.finish()]);

        let slice = t.readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        rx.recv().expect("map callback").expect("readback map");
        let mapped = slice.get_mapped_range().expect("mapped range");
        let row = (w * 4) as usize;
        let mut out = Vec::with_capacity(row * h as usize);
        // the output texture is bottom-first
        for y in (0..h as usize).rev() {
            out.extend_from_slice(&mapped[y * t.padded_row as usize..y * t.padded_row as usize + row]);
        }
        drop(mapped);
        t.readback.unmap();
        out
    }
}

macro_rules! numeric_fields {
    ($($name:ident),* $(,)?) => {
        impl Params {
            /// A numeric setting by its field name (what a slider is bound to).
            pub fn get(&self, key: &str) -> Option<f64> {
                match key {
                    $(stringify!($name) => Some(self.$name),)*
                    _ => None,
                }
            }

            pub fn set(&mut self, key: &str, value: f64) {
                match key {
                    $(stringify!($name) => self.$name = value,)*
                    _ => {}
                }
            }
        }
    };
}

numeric_fields!(
    blur, threshold, softness, hardness, goo, contrast, midpoint, gamma, saturation, hue_shift, color_keep, grain, grain_size, temporal, wobble, hold_fps,
    trail_length, trail_mode, trail_drift_x, trail_drift_y, trail_zoom, trail_smear, trail_hue, duotone
);
