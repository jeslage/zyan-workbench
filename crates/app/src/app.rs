use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

mod controls;
mod presets;
mod transport;

pub(crate) use presets::bgra_image;

use gpui_kit::component::input::InputState;
use gpui_kit::component::color_picker::{ColorPickerEvent, ColorPickerState};
use gpui_kit::component::slider::{SliderEvent, SliderState, SliderValue};
use gpui_kit::component::WindowExt as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use zyan_engine::export::{ExportOptions, ExportState, Exports, Status};
use zyan_engine::ffmpeg::{self, Frame};
use zyan_engine::render::{Params, Renderer, Style};
use zyan_engine::styles::{self, Group};

use crate::i18n::{self, Key, Lang};
use crate::player::{Command, Event, Player};
use crate::theme::*;

const VIDEO_EXTENSIONS: [&str; 9] = ["mp4", "m4v", "mov", "webm", "mkv", "avi", "mpg", "mpeg", "ogv"];
const PANEL_WIDTH: f32 = 332.0;
const PANEL_MARGIN: f32 = 12.0;
const STAGE_PAD: f32 = 24.0;
/// The transport bar (56) plus its margin (12).
const TRANSPORT_HEIGHT: f32 = 68.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Controls,
    Presets,
    Export,
}

struct Source {
    path: PathBuf,
    /// Size of the preview frames.
    width: u32,
    height: u32,
    duration: f64,
    has_audio: bool,
}

pub use transport::bind_keys;

pub struct Zyan {
    lang: Lang,
    tab: Tab,
    params: Params,
    source: Option<Source>,
    renderer: Option<Renderer>,
    image: Option<Arc<RenderImage>>,
    player: Player,
    /// The video chosen but not yet opened by the player.
    pending: Option<PathBuf>,
    time: f64,
    playing: bool,
    looping: bool,
    compare: bool,
    muted: bool,
    /// Where the before/after line sits, 0..1 of the picture's width.
    split: f32,
    original: Option<Arc<RenderImage>>,
    seek: Entity<SliderState>,
    /// The preview picture's box, measured while painting, for the before/after drag.
    picture: Rc<Cell<Bounds<Pixels>>>,
    dragging_split: bool,
    focus: FocusHandle,
    error: Option<String>,
    /// One slider per numeric setting, by `Params` field name; both styles' controls are created up front.
    sliders: HashMap<&'static str, Entity<SliderState>>,
    /// Shadows, midtones, highlights.
    duo: [Entity<ColorPickerState>; 3],
    closed: HashSet<Group>,
    /// Each style's last settings, so flipping styles doesn't lose tweaks.
    memory: HashMap<Style, Params>,
    toast: Option<String>,
    toast_id: u64,
    saved: Vec<presets::Saved>,
    name_input: Entity<InputState>,
    renaming: Option<String>,
    rename_input: Entity<InputState>,
    thumbs: HashMap<String, Arc<RenderImage>>,
    /// A small first frame the thumbnails are rendered from.
    thumb_source: Option<Frame>,
    thumbs_dirty: bool,
    exports: Exports,
    export: ExportState,
    export_height: u32,
    /// 0 keeps the source's frame rate.
    export_fps: u32,
}

fn is_video(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| VIDEO_EXTENSIONS.contains(&e.to_lowercase().as_str()))
}

impl Zyan {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let lang = Lang::load();
        let params = Params::default();
        let mut sliders = HashMap::new();
        for control in styles::STYLES.iter().flat_map(|s| styles::controls(*s)) {
            if sliders.contains_key(control.key) {
                continue;
            }
            let value = params.get(control.key).unwrap_or_default() as f32;
            let state = cx.new(|_| SliderState::new().min(control.min as f32).max(control.max as f32).step(control.step as f32).default_value(value));
            let key = control.key;
            cx.subscribe_in(&state, window, move |this: &mut Self, _, ev: &SliderEvent, _, cx| {
                if let SliderEvent::Change(SliderValue::Single(v)) = ev {
                    this.params.set(key, *v as f64);
                    this.push_params();
                    cx.notify();
                }
            })
            .detach();
            sliders.insert(key, state);
        }
        let duo = std::array::from_fn(|i| {
            let picker = cx.new(|cx| ColorPickerState::new(window, cx));
            cx.subscribe_in(&picker, window, move |this: &mut Self, _, ev: &ColorPickerEvent, _, cx| {
                let ColorPickerEvent::Change(Some(color)) = ev else { return };
                let hex = controls::hsla_to_hex(*color);
                match i {
                    0 => this.params.duo_dark = hex,
                    1 => this.params.duo_mid = hex,
                    _ => this.params.duo_light = hex,
                }
                this.push_params();
                cx.notify();
            })
            .detach();
            picker
        });
        let (player, events) = Player::start();
        let seek = cx.new(|_| SliderState::new().min(0.0).max(1.0).step(0.001).default_value(0.0));
        cx.subscribe_in(&seek, window, |this: &mut Self, _, ev: &SliderEvent, _, cx| {
            if let SliderEvent::Change(SliderValue::Single(v)) = ev {
                this.time = *v as f64;
                this.player.send(Command::Seek(*v as f64));
                cx.notify();
            }
        })
        .detach();
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = events.recv().await {
                if this.update_in(cx, |this, window, cx| this.on_event(event, window, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        let (renderer, error) = match Renderer::new() {
            Ok(r) => (Some(r), None),
            Err(e) => (None, Some(format!("{}: {e}", Key::ErrorGpu.text(lang)))),
        };
        // progress is polled by the UI (see `watch_export`), so the change callback has nothing to do
        let exports = Exports::new(|_| {});
        let mut zyan = Zyan { lang, tab: Tab::Controls, params, source: None, renderer, image: None, player, pending: None, time: 0.0, playing: false, looping: true, compare: false, muted: false, split: 0.5, original: None, seek, picture: Rc::new(Cell::new(Bounds::default())), dragging_split: false, focus: cx.focus_handle(), error, sliders, duo, closed: HashSet::new(), memory: HashMap::new(), toast: None, toast_id: 0, export: exports.state(), exports, saved: presets::load_saved(), name_input: presets::input(window, cx, Key::PresetsPlaceholder.text(lang)), renaming: None, rename_input: presets::input(window, cx, Key::PresetsNameAria.text(lang)), thumbs: HashMap::new(), thumb_source: None, thumbs_dirty: true, export_height: 1080, export_fps: 0 };
        zyan.sync_inputs(window, cx);
        zyan.wire_inputs(window, cx);
        window.focus(&zyan.focus, cx);
        zyan
    }

    fn t(&self, key: Key) -> &'static str {
        key.text(self.lang)
    }

    fn pick_video(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await {
                if let Some(path) = paths.into_iter().next() {
                    this.update(cx, |this, cx| this.load(path, cx)).ok();
                }
            }
        })
        .detach();
    }

    pub fn load(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if !path.is_file() || !is_video(&path) {
            return;
        }
        let input = path.to_string_lossy().into_owned();
        self.error = None;
        self.pending = Some(path.clone());
        self.player.send(Command::Open(path));
        self.push_params();
        // thumbnails come from a small still decoded separately, so they never wait for playback
        let task = cx.background_spawn(async move { ffmpeg::frame_at(&input, 0.0, presets::THUMB_HEIGHT).ok() });
        cx.spawn(async move |this, cx| {
            let thumb = task.await;
            this.update(cx, |this, cx| {
                this.thumb_source = thumb;
                this.thumbs_dirty = true;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn push_params(&self) {
        self.player.send(Command::Params(Box::new(self.params.clone())));
    }

    fn on_event(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Loaded { width, height, duration, has_audio } => {
                if let Some(path) = self.pending.take() {
                    self.source = Some(Source { path, width, height, duration, has_audio });
                    self.time = 0.0;
                    self.seek.update(cx, |s, cx| {
                        s.set_max(duration.max(0.001) as f32, window, cx);
                        s.set_value(0.0, window, cx);
                    });
                }
            }
            Event::Frame { time, image, original } => {
                self.time = time;
                self.seek.update(cx, |s, cx| s.set_value(time as f32, window, cx));
                if let Some(old) = self.image.replace(image) {
                    let _ = window.drop_image(old);
                }
                if let Some(old) = std::mem::replace(&mut self.original, original) {
                    let _ = window.drop_image(old);
                }
            }
            Event::Playing(on) => self.playing = on,
            Event::Error(e) => self.error = Some(e),
        }
        cx.notify();
    }

    /// Pushes `self.params` into the sliders and colour pickers (they don't follow it by themselves).
    fn sync_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for (key, state) in &self.sliders {
            let value = self.params.get(key).unwrap_or_default() as f32;
            state.update(cx, |s, cx| s.set_value(value, window, cx));
        }
        let colors = [self.params.duo_dark.clone(), controls::mid_or_auto(&self.params), self.params.duo_light.clone()];
        for (picker, hex) in self.duo.iter().zip(colors) {
            picker.update(cx, |p, cx| p.set_value(controls::hex_to_hsla(&hex), window, cx));
        }
    }

    fn apply(&mut self, params: Params, window: &mut Window, cx: &mut Context<Self>) {
        self.params = params;
        self.sync_inputs(window, cx);
        self.push_params();
        cx.notify();
    }

    fn set_param(&mut self, key: &'static str, value: f64, window: &mut Window, cx: &mut Context<Self>) {
        self.params.set(key, value);
        if let Some(state) = self.sliders.get(key) {
            state.update(cx, |s, cx| s.set_value(value as f32, window, cx));
        }
        self.push_params();
        cx.notify();
    }

    fn switch_style(&mut self, style: Style, window: &mut Window, cx: &mut Context<Self>) {
        if style == self.params.style {
            return;
        }
        self.memory.insert(self.params.style, self.params.clone());
        let next = self.memory.get(&style).cloned().unwrap_or_else(|| styles::defaults(style));
        self.apply(next, window, cx);
    }

    /// A short message at the bottom of the panel.
    fn flash(&mut self, message: &str, cx: &mut Context<Self>) {
        self.toast = Some(message.to_owned());
        self.toast_id += 1;
        let id = self.toast_id;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(1400)).await;
            this.update(cx, |this, cx| {
                if this.toast_id == id {
                    this.toast = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity();
        window.open_dialog(cx, move |dialog, _, cx| {
            let lang = this.read(cx).lang;
            let switch = div().flex().gap_1().p(px(3.)).rounded(px(9.)).bg(rgb(FIELD)).children(Lang::ALL.map(|l| {
                let this = this.clone();
                div()
                    .id(l.code())
                    .px_3()
                    .py(px(5.))
                    .rounded(px(6.))
                    .text_xs()
                    .cursor_pointer()
                    .when(l == lang, |d| d.bg(rgb(ACCENT)).text_color(rgb(0x0a0a0a)).font_weight(FontWeight::SEMIBOLD))
                    .when(l != lang, |d| d.text_color(rgb(MUTED)))
                    .child(l.code().to_uppercase())
                    .on_click(move |_, _, cx| {
                        this.update(cx, |this, cx| {
                            this.lang = l;
                            l.save();
                            cx.notify();
                        })
                    })
            }));
            dialog.title(Key::SettingsTitle.text(lang)).child(div().flex().items_center().justify_between().child(Key::LangLabel.text(lang)).child(switch))
        });
    }

    fn stage(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match (&self.source, &self.image) {
            (Some(source), Some(image)) => {
                // fit the picture into what the panel and transport bar leave, so overlays can use its exact box
                let view = window.viewport_size();
                let avail_w = (view.width - px(PANEL_WIDTH + PANEL_MARGIN * 2.0 + STAGE_PAD * 2.0)).max(px(0.));
                let avail_h = (view.height - px(TRANSPORT_HEIGHT + STAGE_PAD * 2.0)).max(px(0.));
                let aspect = source.width as f32 / source.height as f32;
                let w = avail_w.min(avail_h * aspect);
                self.picture(image, w, w / aspect, cx).into_any_element()
            }
            _ => div()
                .id("drop")
                .cursor_pointer()
                .text_color(rgb(MUTED))
                .child(self.t(Key::AppDrop))
                .on_click(cx.listener(|this, _, _, cx| this.pick_video(cx)))
                .into_any_element(),
        };
        div()
            .id("stage")
            .flex_1()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .when(self.source.is_some(), |d| d.pb(px(TRANSPORT_HEIGHT)))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                if let Some(path) = paths.paths().first() {
                    this.load(path.clone(), cx);
                }
            }))
            .child(div().absolute().top_0().left_0().right_0().h(px(24.)).window_control_area(WindowControlArea::Drag))
            .child(content)
            .when(self.source.is_some(), |d| d.child(self.transport(cx)))
            .when_some(self.error.clone(), |d, e| d.child(div().absolute().top(px(40.)).text_color(rgb(0xff8a8a)).child(e)))
    }

    fn tabs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tabs = [(Tab::Controls, Key::TabControls), (Tab::Presets, Key::TabPresets), (Tab::Export, Key::TabExport)];
        div()
            .flex()
            .items_center()
            .gap_1()
            .px(px(16.))
            .pt(px(12.))
            .pb(px(10.))
            .children(tabs.map(|(tab, key)| {
                div()
                    .id(key.text(Lang::En))
                    .flex_1()
                    .py(px(7.))
                    .rounded(px(7.))
                    .text_sm()
                    .text_center()
                    .cursor_pointer()
                    .when(self.tab == tab, |d| d.bg(rgb(TAB_ON)).text_color(rgb(0xffffff)))
                    .when(self.tab != tab, |d| d.text_color(rgb(MUTED)).hover(|s| s.bg(rgb(FIELD)).text_color(rgb(0xffffff))))
                    .child(self.t(key))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.tab = tab;
                        cx.notify();
                    }))
            }))
            .child(
                div()
                    .id("settings")
                    .w(px(30.))
                    .h(px(30.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(7.))
                    .cursor_pointer()
                    .text_color(rgb(MUTED))
                    .hover(|s| s.bg(rgb(FIELD)).text_color(rgb(0xffffff)))
                    .child("⚙")
                    .on_click(cx.listener(|this, _, window, cx| this.open_settings(window, cx))),
            )
    }

    /// Asks for a destination, then starts the export with the current settings.
    fn start_export(&mut self, cx: &mut Context<Self>) {
        let Some(source) = &self.source else { return };
        let stem = source.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let dir = source.path.parent().map(Path::to_path_buf).unwrap_or_default();
        let picked = cx.prompt_for_new_path(&dir, Some(&format!("{stem}-zyan.mp4")));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(mut out))) = picked.await else { return };
            if out.extension().is_none_or(|e| !e.eq_ignore_ascii_case("mp4")) {
                out.set_extension("mp4");
            }
            this.update(cx, |this, cx| {
                let Some(source) = &this.source else { return };
                let opts = ExportOptions {
                    input_path: source.path.to_string_lossy().into_owned(),
                    output_path: out.to_string_lossy().into_owned(),
                    params: this.params.clone(),
                    height: Some(this.export_height),
                    fps: (this.export_fps > 0).then_some(this.export_fps as f64),
                };
                match this.exports.start(opts) {
                    Ok(state) => {
                        this.export = state;
                        this.watch_export(cx);
                    }
                    Err(e) => this.flash(&i18n::fill(this.t(Key::ExportToast), &[("error", &e)]), cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The export runs on its own threads; this follows its state until it stops running.
    fn watch_export(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(200)).await;
            let running = this
                .update(cx, |this, cx| {
                    this.export = this.exports.state();
                    cx.notify();
                    this.export.status == Status::Running
                })
                .unwrap_or(false);
            if !running {
                break;
            }
        })
        .detach();
    }

    fn choice(&self, id: &'static str, items: &[(u32, String)], current: u32, cx: &mut Context<Self>, set: fn(&mut Self, u32)) -> impl IntoElement {
        div().flex().gap_1().children(items.iter().cloned().map(|(value, label)| {
            let on = value == current;
            div()
                .id((id, value as usize))
                .flex_1()
                .py(px(6.))
                .rounded(px(8.))
                .flex()
                .justify_center()
                .text_sm()
                .cursor_pointer()
                .bg(rgb(if on { TAB_ON } else { FIELD }))
                .text_color(rgb(if on { TEXT } else { MUTED }))
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    set(this, value);
                    cx.notify();
                }))
        }))
    }

    fn export_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let running = self.export.status == Status::Running;
        let heading = |text: &'static str| div().text_xs().text_color(rgb(MUTED)).pt_3().pb_1().child(text.to_uppercase());
        let heights = [720, 1080, 1440].map(|h| (h, format!("{h}p")));
        let fps = [(0, self.t(Key::ExportSource).to_string()), (24, "24".into()), (30, "30".into()), (60, "60".into())];
        let state = &self.export;
        let status = match state.status {
            Status::Idle => None,
            Status::Running => Some(i18n::fill(self.t(Key::ExportRunning), &[("name", &state.name), ("n", &format!("{}", (state.progress * 100.0).round()))])),
            Status::Done => Some(i18n::fill(self.t(Key::ExportSaved), &[("file", Path::new(&state.output_path).file_name().and_then(|n| n.to_str()).unwrap_or(""))])),
            Status::Error => Some(i18n::fill(self.t(Key::ExportFailedWith), &[("error", state.error.as_deref().unwrap_or("").lines().next().unwrap_or(""))])),
        };
        let button = |id: &'static str, label: &'static str| div().id(id).px_3().py(px(6.)).rounded(px(8.)).bg(rgb(FIELD)).text_sm().cursor_pointer().text_color(rgb(TEXT_SOFT)).hover(|s| s.bg(rgb(TAB_ON))).child(label);
        let ready = self.source.is_some() && !running;
        div()
            .flex()
            .flex_col()
            .child(heading(self.t(Key::ExportNew)).pt_0())
            .child(heading(self.t(Key::ExportResolution)))
            .child(self.choice("height", &heights, self.export_height, cx, |this, v| this.export_height = v))
            .child(heading(self.t(Key::ExportFps)))
            .child(self.choice("fps", &fps, self.export_fps, cx, |this, v| this.export_fps = v))
            .child(
                div()
                    .id("export")
                    .mt_4()
                    .py(px(9.))
                    .rounded(px(10.))
                    .flex()
                    .justify_center()
                    .text_sm()
                    .bg(rgb(if ready { ACCENT } else { FIELD }))
                    .text_color(rgb(if ready { 0x0a0a0a } else { FAINT }))
                    .when(ready, |d| d.cursor_pointer().on_click(cx.listener(|this, _, _, cx| this.start_export(cx))))
                    .child(self.t(Key::ExportButton)),
            )
            .when(self.source.is_none(), |d| d.child(div().mt_3().text_xs().text_color(rgb(FAINT)).child(self.t(Key::ExportNeedFile))))
            .when_some(status, |d, status| {
                let failed = state.status == Status::Error;
                d.child(
                    div()
                        .mt_4()
                        .p_3()
                        .rounded(px(10.))
                        .bg(rgb(FIELD))
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(div().text_sm().text_color(rgb(if failed { 0xff8a8a } else { TEXT_SOFT })).child(status))
                        .when(running, |d| {
                            d.child(div().h(px(4.)).rounded_full().bg(rgb(LINE)).child(div().h_full().rounded_full().bg(rgb(ACCENT)).w(relative(state.progress as f32))))
                        })
                        .child(
                            div()
                                .flex()
                                .gap_2()
                                .when(state.status == Status::Done, |d| {
                                    let path = PathBuf::from(&state.output_path);
                                    d.child(button("reveal", self.t(Key::ExportShowInFinder)).on_click(cx.listener(move |_, _, _, cx| cx.reveal_path(&path))))
                                })
                                .child(button("dismiss", if running { self.t(Key::ExportCancel) } else { self.t(Key::ExportDismiss) }).on_click(cx.listener(|this, _, _, cx| {
                                    this.exports.cancel();
                                    this.export = this.exports.state();
                                    cx.notify();
                                }))),
                        ),
                )
            })
    }

    fn panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match self.tab {
            Tab::Controls => self.controls_tab(cx).into_any_element(),
            Tab::Presets => self.presets_tab(cx).into_any_element(),
            Tab::Export => self.export_tab(cx).into_any_element(),
        };
        div()
            .relative()
            .w(px(PANEL_WIDTH))
            .my(px(PANEL_MARGIN))
            .mr(px(PANEL_MARGIN))
            .flex()
            .flex_col()
            .rounded(px(14.))
            .border_1()
            .border_color(rgb(LINE))
            .bg(rgb(PANEL))
            .overflow_hidden()
            .child(self.tabs(cx))
            .child(div().id("panel-body").flex_1().min_h_0().overflow_y_scroll().px(px(16.)).pb(px(28.)).child(body))
            .when_some(self.toast.clone(), |d, message| {
                d.child(div().absolute().bottom(px(14.)).w_full().flex().justify_center().child(div().px_3().py(px(6.)).rounded_full().bg(rgb(0xffffff)).text_color(rgb(0x0a0a0a)).text_xs().child(message)))
            })
    }
}

impl Render for Zyan {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.update_thumbs(window);
        self.with_shortcuts(div(), cx).size_full().flex().bg(rgb(BG)).text_color(rgb(TEXT)).child(self.stage(window, cx)).child(self.panel(cx))
    }
}

impl Drop for Zyan {
    /// Quitting mid-export must not leave ffmpeg processes behind.
    fn drop(&mut self) {
        self.exports.shutdown();
    }
}
