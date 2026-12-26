use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

mod controls;
mod batch;
mod crop;
mod history;
mod still;
mod presets;
mod timeline;
mod transport;

pub(crate) use presets::bgra_image;

use gpui_kit::component::input::InputState;
use gpui_kit::component::color_picker::{ColorPickerEvent, ColorPickerState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::slider::{SliderEvent, SliderState, SliderValue};
use gpui_kit::component::WindowExt as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use zyan_engine::edit::Edit;
use zyan_engine::export::{Encoder, ExportOptions, ExportState, Exports, Quality, Status, HARDWARE_FAILED};
use zyan_engine::ffmpeg::{self, Frame};
use zyan_engine::render::{Params, Renderer, Style};
use zyan_engine::styles::{self, Group};

use crate::i18n::{self, Key, Lang};
use crate::player::{Command, Event, Player};
use crate::settings;
use crate::icons::icon;
pub(crate) use controls::icon_button;
use gpui_kit::component::{Icon, Sizable as _};
use crate::theme::*;

const VIDEO_EXTENSIONS: [&str; 9] = ["mp4", "m4v", "mov", "webm", "mkv", "avi", "mpg", "mpeg", "ogv"];
/// The panel's width is draggable between these; the minimum keeps two preset cards side by side.
const PANEL_MIN: f32 = 332.0;
const PANEL_MAX: f32 = 520.0;
/// The strip between stage and panel that is dragged to resize.
const HANDLE_WIDTH: f32 = 8.0;
const PANEL_MARGIN: f32 = 12.0;
const STAGE_PAD: f32 = 24.0;
/// The transport bar (112: controls and the timeline) plus its margin (12).
const TRANSPORT_HEIGHT: f32 = 124.0;
/// The strip along the top of the stage that holds the video name and the window drag area.
const TITLE_HEIGHT: f32 = 36.0;
/// The line the window's top row sits on: the 30 px buttons have their top edge level with the panel's (its margin), and the
/// traffic lights, home button and title are centred on the same line.
pub(crate) const TOPBAR_CENTER: f32 = PANEL_MARGIN + 15.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Controls,
    Presets,
    Export,
}

struct Source {
    path: PathBuf,
    name: String,
    /// Size of the preview frames.
    width: u32,
    height: u32,
    duration: f64,
    fps: f64,
    has_audio: bool,
}

pub use transport::bind_keys;

/// Asks the shell to go back to the dashboard.
pub struct Home;

impl EventEmitter<Home> for Zyan {}

/// Asks the shell to look for a new release now (the button in the settings).
pub struct CheckUpdates;

impl EventEmitter<CheckUpdates> for Zyan {}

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
    /// Videos waiting for a batch export, and the batch under way if any.
    queue: Vec<batch::BatchItem>,
    batch: Option<batch::BatchRun>,
    /// Where the last batch was written.
    batch_dir: Option<PathBuf>,
    /// The list thumbnails are being decoded.
    thumbs_busy: bool,
    /// Videos opened lately, newest first (kept in settings.json).
    recent_files: Vec<PathBuf>,
    /// A video is being opened.
    loading: bool,
    time: f64,
    playing: bool,
    looping: bool,
    /// Showing the untouched video instead of the effect.
    original: bool,
    /// Starts muted, so opening a video never blasts sound.
    muted: bool,
    /// Where the timeline was last drawn, so a pointer position can be turned into a time.
    timeline_bounds: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
    timeline_drag: Option<timeline::TimelineDrag>,
    /// Thumbnails of the open video along the timeline, filled in as they are decoded.
    strip: Vec<Option<Arc<RenderImage>>>,
    strip_gen: u64,
    focus: FocusHandle,
    error: Option<String>,
    /// One slider per numeric setting, by `Params` field name; both styles' controls are created up front.
    sliders: HashMap<&'static str, Entity<SliderState>>,
    /// Shadows, midtones, highlights.
    duo: [Entity<ColorPickerState>; 3],
    closed: HashSet<Group>,
    /// Tighter spacing in the Controls tab.
    compact: bool,
    history: history::History<history::Snapshot>,
    /// The trim and crop applied before the look.
    edit: Edit,
    /// The crop window is being adjusted over the whole frame.
    cropping: bool,
    /// Only the picture is shown: no panel, list, bars or buttons (the window keeps its size).
    clean: bool,
    crop_drag: Option<crop::CropDrag>,
    /// Size of the picture on screen (the crop's, or the whole frame while cropping).
    frame_size: (u32, u32),
    panel_width: f32,
    /// The resize handle is being dragged.
    resizing: bool,
    /// The setting being typed into, and its text field.
    editing: Option<&'static str>,
    value_input: Entity<InputState>,
    /// Colours picked lately, newest first, as hex.
    recent: Vec<String>,
    recent_gen: u64,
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
    export_started: Option<std::time::Instant>,
    export_quality: Quality,
    export_encoder: Encoder,
    export_height: u32,
    /// 0 keeps the source's frame rate.
    export_fps: u32,
}

const RECENT_FILES_MAX: usize = 8;

/// The saved list, without files that have been moved or deleted since.
fn load_recent_files() -> Vec<PathBuf> {
    let paths: Vec<PathBuf> = settings::get("recentFiles").and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
    paths.into_iter().filter(|p| p.is_file()).take(RECENT_FILES_MAX).collect()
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
                    this.checkpoint(true);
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
                this.checkpoint(true);
                this.note_recent(hex.clone(), cx);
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
        let mut zyan = Zyan { lang, tab: Tab::Controls, params, source: None, renderer, image: None, player, pending: None, queue: Vec::new(), batch: None, batch_dir: None, thumbs_busy: false, recent_files: load_recent_files(), loading: false, time: 0.0, playing: false, looping: true, original: false, muted: true, timeline_bounds: Default::default(), timeline_drag: None, strip: Vec::new(), strip_gen: 0, focus: cx.focus_handle(), error, sliders, duo, closed: controls::load_closed(), history: Default::default(), edit: Edit::default(), cropping: false, clean: false, crop_drag: None, frame_size: (16, 9), panel_width: settings::get("panelWidth").and_then(|v| v.as_f64()).map_or(PANEL_MIN, |w| (w as f32).clamp(PANEL_MIN, PANEL_MAX)), resizing: false, compact: settings::get("compact").and_then(|v| v.as_bool()).unwrap_or(false), editing: None, value_input: presets::input(window, cx, ""), recent: controls::load_recent(), recent_gen: 0, memory: HashMap::new(), toast: None, toast_id: 0, export: exports.state(), exports, export_started: None, saved: presets::load_saved(), name_input: presets::input(window, cx, Key::PresetsPlaceholder.text(lang)), renaming: None, rename_input: presets::input(window, cx, Key::PresetsNameAria.text(lang)), thumbs: HashMap::new(), thumb_source: None, thumbs_dirty: true, export_quality: Quality::default(), export_encoder: settings::get("encoder").and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default(), export_height: 1080, export_fps: 0 };
        zyan.sync_inputs(window, cx);
        zyan.wire_inputs(window, cx);
        window.focus(&zyan.focus, cx);
        zyan
    }

    pub fn lang(&self) -> Lang {
        self.lang
    }

    pub fn is_exporting(&self) -> bool {
        self.exports.state().status == Status::Running
    }

    /// Before the app quits for an update: no ffmpeg process or `.part` file may be left behind.
    pub fn stop_for_quit(&mut self) {
        self.exports.shutdown();
    }

    /// The tool is shown again: its shortcuts need the focus back.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus, cx);
    }

    /// The dashboard takes over the window: stop the sound and the picture, but leave an export running.
    pub fn pause(&mut self) {
        if self.playing {
            self.player.send(Command::Pause);
        }
    }

    /// Files dropped on the window: preset files add presets; anything else is taken as a video.
    pub fn drop_paths(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        let (presets, others): (Vec<_>, Vec<_>) = paths.iter().cloned().partition(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case(zyan_engine::presetfile::EXTENSION)));
        if !presets.is_empty() {
            self.import_preset_files(presets, cx);
        }
        if !others.is_empty() {
            self.open_videos(others, cx);
        }
    }

    fn t(&self, key: Key) -> &'static str {
        key.text(self.lang)
    }

    fn pick_video(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: None });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await {
                this.update(cx, |this, cx| this.open_videos(paths, cx)).ok();
            }
        })
        .detach();
    }

    pub fn load(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if !path.is_file() {
            // a recent file that has gone away
            self.recent_files.retain(|p| p != &path);
            self.save_recent_files();
            cx.notify();
            return;
        }
        if !is_video(&path) {
            return;
        }
        let input = path.to_string_lossy().into_owned();
        self.error = None;
        self.pending = Some(path.clone());
        self.loading = true;
        let edit = self.edit_for(&path);
        self.player.send(Command::Open(path, Box::new(edit)));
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

    fn save_recent_files(&self) {
        settings::set("recentFiles", serde_json::to_value(&self.recent_files).unwrap_or_default());
    }

    /// Puts an opened video at the top of the recent list.
    fn note_recent_file(&mut self, path: &Path) {
        self.recent_files.retain(|p| p != path);
        self.recent_files.insert(0, path.to_path_buf());
        self.recent_files.truncate(RECENT_FILES_MAX);
        self.save_recent_files();
    }

    fn push_params(&self) {
        self.player.send(Command::Params(Box::new(self.params.clone())));
    }

    fn on_event(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Loaded { width, height, duration, fps, has_audio } => {
                if let Some(path) = self.pending.take() {
                    self.note_recent_file(&path);
                    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    // every opened video joins the list and keeps its own trim and crop
                    self.add_to_queue(vec![path.clone()], cx);
                    self.edit = self.edit_for(&path);
                    self.source = Some(Source { path, name, width, height, duration, fps, has_audio });
                    self.time = 0.0;
                    self.history.clear();
                    self.cropping = false;
                    // the picture on screen stays as it is, with its own size, until the first frame of this video arrives
                    self.push_edit();
                    self.load_strip(window, cx);
                }
            }
            Event::Frame { time, image, width, height } => {
                // the loading overlay stays until the first picture of the video is there
                self.loading = false;
                self.time = time;
                self.frame_size = (width, height);
                if let Some(old) = self.image.replace(image) {
                    let _ = window.drop_image(old);
                }
            }
            Event::Playing(on) => self.playing = on,
            Event::Error(e) => {
                // an error while a video was still opening means it couldn't be opened
                self.error = Some(if self.pending.take().is_some() { i18n::fill(self.t(Key::ErrorOpen), &[("error", &e)]) } else { e });
                self.loading = false;
            }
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
        self.checkpoint(false);
        self.params = params;
        self.sync_inputs(window, cx);
        self.push_params();
        cx.notify();
    }

    fn set_param(&mut self, key: &'static str, value: f64, window: &mut Window, cx: &mut Context<Self>) {
        self.checkpoint(false);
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

    pub(crate) fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
                    .cursor_pointer().active(|s| s.opacity(0.8))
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
            let compact = this.read(cx).compact;
            let compact_row = {
                let this = this.clone();
                div().flex().items_center().justify_between().child(Key::SettingsCompact.text(lang)).child(Switch::new("compact").checked(compact).on_click(move |checked, _, cx| {
                    let on = *checked;
                    settings::set("compact", on.into());
                    this.update(cx, |this, cx| {
                        this.compact = on;
                        cx.notify();
                    });
                }))
            };
            let version_row = {
                let this = this.clone();
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_color(rgb(MUTED)).child(i18n::fill(Key::VersionLabel.text(lang), &[("version", crate::update::current_version())])))
                    .child(
                        div()
                            .id("check-updates")
                            .px_3()
                            .py(px(5.))
                            .rounded(px(R_SM))
                            .text_xs()
                            .bg(rgb(FIELD))
                            .text_color(rgb(TEXT_SOFT))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(HOVER)))
                            .active(|s| s.bg(rgb(PRESSED)))
                            .child(Key::UpdateCheckNow.text(lang))
                            .on_click(move |_, _, cx| this.update(cx, |_, cx| cx.emit(CheckUpdates))),
                    )
            };
            dialog.title(Key::SettingsTitle.text(lang)).child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(div().flex().items_center().justify_between().child(Key::LangLabel.text(lang)).child(switch))
                    .child(compact_row)
                    .child(version_row),
            )
        });
    }

    fn stage(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match (&self.source, &self.image) {
            (Some(_), Some(image)) => {
                let (w, h) = self.picture_size(window);
                if self.cropping {
                    self.crop_picture(image, w, h, cx).into_any_element()
                } else {
                    div()
                        .id("preview")
                        .child(img(image.clone()).w(w).h(h).rounded(px(R_SM)))
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.set_original(true, cx)))
                        .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.set_original(false, cx)))
                        .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.set_original(false, cx)))
                        .into_any_element()
                }
            }
            // the video is open but its first picture isn't in yet: nothing, not the drop card
            (Some(_), None) => div().into_any_element(),
            _ => self.empty_state(cx).into_any_element(),
        };
        let full = self.clean;
        let title = self.source.as_ref().map(|s| s.name.clone()).filter(|_| !full);
        div()
            .id("stage")
            .flex_1()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .when(self.source.is_some(), |d| d.pt(px(TITLE_HEIGHT)).pb(px(if full { TITLE_HEIGHT } else { TRANSPORT_HEIGHT })))
            .drag_over::<ExternalPaths>(|style, _, _, _| style.bg(rgba(0x7b8cff12)))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| this.drop_paths(paths.paths(), cx)))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(TITLE_HEIGHT))
                    .px(px(150.))
                    .pt(px(TOPBAR_CENTER - 9.))
                    .flex()
                    .items_start()
                    .justify_center()
                    .window_control_area(WindowControlArea::Drag)
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .when_some(title, |d, name| d.child(div().overflow_hidden().whitespace_nowrap().text_ellipsis().child(name))),
            )
            .when(!full, |d| d.child(div().absolute().top(px(TOPBAR_CENTER - 15.)).left(px(84.)).child(icon_button("home", icon("house"), self.t(Key::DashboardBack)).on_click(cx.listener(|_, _, _, cx| cx.emit(Home))))))
            .child(content)
            .when(self.cropping && !full, |d| d.child(self.crop_toolbar(cx)))
            .when(self.source.is_some() && !full, |d| d.child(self.view_tools(cx)).child(self.transport(cx)))
            .when(self.loading, |d| d.child(self.loading_overlay()))
            .when_some(self.error.clone(), |d, message| d.child(self.error_banner(message, cx)))
    }

    /// What the stage shows before a video is open: a drop target.
    fn empty_state(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let card = div()
            .id("drop")
            .w(px(380.))
            .h(px(220.))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .rounded(px(R_LG))
            .border_2()
            .border_dashed()
            .border_color(rgb(LINE))
            .text_color(rgb(MUTED))
            .cursor_pointer()
            .hover(|s| s.border_color(rgb(ACCENT)).text_color(rgb(TEXT_SOFT)))
            .drag_over::<ExternalPaths>(|style, _, _, _| style.border_color(rgb(ACCENT)).text_color(rgb(TEXT)))
            .child(Icon::empty().path("icons/upload.svg").with_size(px(28.)))
            .child(div().text_sm().child(self.t(Key::AppDrop)))
            .on_click(cx.listener(|this, _, _, cx| this.pick_video(cx)));
        div().flex().flex_col().items_center().gap(px(22.)).child(card).when(!self.recent_files.is_empty(), |d| d.child(self.recent_list(cx)))
    }

    /// The videos opened lately, under the drop card.
    fn recent_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let home = std::env::var("HOME").unwrap_or_default();
        let rows = self.recent_files.iter().enumerate().map(|(i, path)| {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let folder = path.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
            let folder = if !home.is_empty() && folder.starts_with(&home) { format!("~{}", &folder[home.len()..]) } else { folder };
            let target = path.clone();
            div()
                .id(("recent", i))
                .flex()
                .items_center()
                .gap_3()
                .px_3()
                .py(px(6.))
                .rounded(px(R_MD))
                .cursor_pointer()
                .active(|s| s.opacity(0.8))
                .hover(|s| s.bg(rgb(FIELD)))
                .child(div().w(px(120.)).flex_none().overflow_hidden().whitespace_nowrap().text_ellipsis().text_sm().text_color(rgb(LABEL)).child(name))
                .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().text_xs().text_color(rgb(FAINT)).child(folder))
                .on_click(cx.listener(move |this, _, _, cx| this.load(target.clone(), cx)))
        });
        div()
            .w(px(380.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_3()
                    .pb(px(4.))
                    .child(div().text_xs().text_color(rgb(MUTED)).child(self.t(Key::RecentTitle).to_uppercase()))
                    .child(
                        div()
                            .id("recent-clear")
                            .text_xs()
                            .text_color(rgb(FAINT))
                            .cursor_pointer()
                            .hover(|s| s.text_color(rgb(TEXT_SOFT)))
                            .child(self.t(Key::RecentClear))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.recent_files.clear();
                                this.save_recent_files();
                                cx.notify();
                            })),
                    ),
            )
            .children(rows)
    }

    fn loading_overlay(&self) -> impl IntoElement {
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .bg(rgba(0x1c1c1fcc))
            .child(
                svg()
                    .path("icons/loader-circle.svg")
                    .size(px(26.))
                    .text_color(rgb(ACCENT))
                    .with_animation("spin", Animation::new(Duration::from_millis(900)).repeat(), |svg, t| svg.with_transformation(Transformation::rotate(percentage(t)))),
            )
            .child(div().text_sm().text_color(rgb(TEXT_SOFT)).child(self.t(Key::AppLoading)))
    }

    fn error_banner(&self, message: String, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .absolute()
            .top(px(44.))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .px(px(STAGE_PAD))
            .child(
                div()
                    .max_w(px(520.))
                    .flex()
                    .items_start()
                    .gap_2()
                    .pl_3()
                    .pr_1()
                    .py(px(8.))
                    .rounded(px(R_MD))
                    .border_1()
                    .border_color(rgba(0xff8a8a55))
                    .bg(rgb(0x2a1618))
                    .text_sm()
                    .text_color(rgb(DANGER))
                    .child(div().pt(px(2.)).child(icon("circle-alert")))
                    .child(div().flex_1().min_w_0().child(message))
                    .child(icon_button("dismiss-error", icon("x"), self.t(Key::ExportDismiss)).on_click(cx.listener(|this, _, _, cx| {
                        this.error = None;
                        cx.notify();
                    }))),
            )
    }

    fn tabs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tabs = [(Tab::Controls, Key::TabControls), (Tab::Presets, Key::TabPresets), (Tab::Export, Key::TabExport)];
        // A segmented control: one inset track, the open tab raised on it as a pill.
        div().px(px(16.)).pt(px(10.)).pb(px(8.)).child(
            div()
                .flex()
                .items_center()
                .gap(px(2.))
                .p(px(2.))
                .rounded(px(R_MD))
                .bg(rgb(FIELD))
                .border_1()
                .border_color(rgb(LINE))
                .children(tabs.map(|(tab, key)| {
                    let on = self.tab == tab;
                    div()
                        .id(key.text(Lang::En))
                        .flex_1()
                        .py(px(3.))
                        .rounded(px(R_SM))
                        .text_xs()
                        .text_center()
                        .cursor_pointer()
                        .when(on, |d| d.bg(rgb(PRESSED)).text_color(rgb(TEXT)).font_weight(FontWeight::MEDIUM))
                        .when(!on, |d| d.text_color(rgb(MUTED)).hover(|s| s.bg(rgb(HOVER)).text_color(rgb(TEXT))))
                        .active(|s| s.opacity(0.8))
                        .child(self.t(key))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.tab = tab;
                            cx.notify();
                        }))
                })),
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
                    edit: this.edit,
                    short_side: Some(this.export_height),
                    fps: (this.export_fps > 0).then_some(this.export_fps as f64),
                    quality: this.export_quality,
                    encoder: this.export_encoder,
                };
                match this.exports.start(opts) {
                    Ok(state) => {
                        this.export = state;
                        this.export_started = Some(std::time::Instant::now());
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
                    let running = this.export.status == Status::Running;
                    if !running {
                        this.on_export_finished(cx);
                    }
                    cx.notify();
                    running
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
                .cursor_pointer().active(|s| s.opacity(0.8))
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
        let ready = self.source.is_some() && !running;
        div()
            .flex()
            .flex_col()
            .child(heading(self.t(Key::ExportNew)).pt_0())
            .child(heading(self.t(Key::ExportResolution)))
            .child(self.choice("height", &heights, self.export_height, cx, |this, v| this.export_height = v))
            .child(heading(self.t(Key::ExportFps)))
            .child(self.choice("fps", &fps, self.export_fps, cx, |this, v| this.export_fps = v))
            .child(heading(self.t(Key::ExportQuality)))
            .child(self.choice("quality", &self.quality_items(), self.quality_index(), cx, |this, v| this.export_quality = Quality::ALL[v as usize % 3]))
            .child(heading(self.t(Key::ExportEncoder)))
            .child(self.choice("encoder", &self.encoder_items(), self.export_encoder as u32, cx, |this, v| {
                this.export_encoder = Encoder::ALL[v as usize % 2];
                settings::set("encoder", serde_json::to_value(this.export_encoder).unwrap_or_default());
            }))
            .when_some(self.export_summary(), |d, summary| d.child(div().mt_3().text_xs().text_color(rgb(MUTED)).child(summary)))
            .when(self.upscales(), |d| d.child(div().mt_1().text_xs().text_color(rgb(0xe0b25c)).child(self.t(Key::ExportUpscale))))
            .child(
                div()
                    .id("export")
                    .mt_3()
                    .py(px(9.))
                    .rounded(px(R_MD + 2.))
                    .flex()
                    .justify_center()
                    .text_sm()
                    .bg(rgb(if ready { ACCENT } else { FIELD }))
                    .text_color(rgb(if ready { 0x0a0a0a } else { FAINT }))
                    .when(ready, |d| d.cursor_pointer().active(|s| s.opacity(0.8)).on_click(cx.listener(|this, _, _, cx| this.start_export(cx))))
                    .child(self.t(Key::ExportButton)),
            )
            .when(self.source.is_some(), |d| {
                d.child(
                    div()
                        .id("save-still")
                        .mt_2()
                        .py(px(8.))
                        .rounded(px(R_MD + 2.))
                        .flex()
                        .justify_center()
                        .text_sm()
                        .bg(rgb(FIELD))
                        .text_color(rgb(TEXT_SOFT))
                        .cursor_pointer()
                        .active(|s| s.opacity(0.8))
                        .hover(|s| s.bg(rgb(HOVER)))
                        .child(self.t(Key::ExportStill))
                        .on_click(cx.listener(|this, _, _, cx| this.save_still(cx))),
                )
            })
            .when(self.source.is_none(), |d| d.child(div().mt_3().text_xs().text_color(rgb(FAINT)).child(self.t(Key::ExportNeedFile))))
            .when(self.export.status != Status::Idle, |d| d.child(self.export_status(cx)))
            .child(self.queue_section(cx))
    }

    /// What the file will be: size, frame rate and length, from the choices above.
    fn export_summary(&self) -> Option<String> {
        let source = self.source.as_ref()?;
        let (width, height) = self.edit.crop.output_size(source.width, source.height, self.export_height);
        let (start, end) = self.edit.range(source.duration);
        let fps = if self.export_fps > 0 { self.export_fps as f64 } else { source.fps };
        let fps = if (fps - fps.round()).abs() < 0.01 { format!("{}", fps.round()) } else { format!("{fps:.2}") };
        Some(format!("{width} × {height} · {fps} fps · {}", transport::clock(end - start)))
    }

    /// The crop leaves fewer pixels than the output has, so the picture is enlarged and gets soft.
    fn upscales(&self) -> bool {
        let Some(source) = self.source.as_ref() else { return false };
        let window = self.edit.crop.rect(source.width, source.height);
        window.w.min(window.h) < self.export_height
    }

    /// The card under the button: progress while running, then the result.
    fn export_status(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let state = &self.export;
        let running = state.status == Status::Running;
        let failed = state.status == Status::Error;
        let file = Path::new(&state.output_path).file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
        let text = match state.status {
            Status::Running => i18n::fill(self.t(Key::ExportRunning), &[("name", &state.name), ("n", &format!("{}", (state.progress * 100.0).round()))]),
            Status::Done => i18n::fill(self.t(Key::ExportSaved), &[("file", &file)]),
            _ if state.error.as_deref().is_some_and(|e| e.starts_with(HARDWARE_FAILED)) => self.t(Key::ExportHardwareFailed).to_string(),
            _ => i18n::fill(self.t(Key::ExportFailedWith), &[("error", state.error.as_deref().unwrap_or("").lines().next().unwrap_or(""))]),
        };
        // the time left follows from how far it got; too early in the run it would swing wildly
        let timing = self.export_started.filter(|_| running).map(|started| {
            let elapsed = started.elapsed().as_secs_f64();
            let elapsed_text = transport::clock(elapsed);
            if state.progress > 0.03 {
                let left = elapsed * (1.0 - state.progress) / state.progress;
                i18n::fill(self.t(Key::ExportTimeLeft), &[("elapsed", &elapsed_text), ("left", &transport::clock(left))])
            } else {
                i18n::fill(self.t(Key::ExportElapsed), &[("elapsed", &elapsed_text)])
            }
        });
        let path = PathBuf::from(&state.output_path);
        div()
            .mt_4()
            .p_3()
            .rounded(px(R_MD + 2.))
            .bg(rgb(FIELD))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap_2()
                    .text_sm()
                    .text_color(rgb(if failed { DANGER } else { TEXT_SOFT }))
                    .when(!running, |d| d.child(div().pt(px(1.)).text_color(rgb(if failed { DANGER } else { ACCENT })).child(icon(if failed { "circle-alert" } else { "circle-check" }))))
                    .child(div().flex_1().min_w_0().child(text))
                    .when(state.status == Status::Done, |d| {
                        d.child(icon_button("reveal", icon("folder-open"), self.t(Key::ExportShowInFinder)).on_click(cx.listener(move |_, _, _, cx| cx.reveal_path(&path))))
                    })
                    .when(!running, |d| {
                        d.child(icon_button("dismiss", icon("x"), self.t(Key::ExportDismiss)).on_click(cx.listener(|this, _, _, cx| {
                            this.cancel_export(cx);
                        })))
                    }),
            )
            .when(running, |d| {
                d.child(div().h(px(4.)).rounded_full().bg(rgb(LINE)).child(div().h_full().rounded_full().bg(rgb(ACCENT)).w(relative(state.progress as f32))))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().text_xs().text_color(rgb(MUTED)).child(timing.unwrap_or_default()))
                            .child(
                                div()
                                    .id("cancel-export")
                                    .px_3()
                                    .py(px(4.))
                                    .rounded(px(R_MD))
                                    .bg(rgb(HOVER))
                                    .text_sm()
                                    .text_color(rgb(TEXT_SOFT))
                                    .cursor_pointer()
                                    .active(|s| s.opacity(0.8))
                                    .child(self.t(Key::ExportCancel))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.cancel_export(cx);
                                    })),
                            ),
                    )
            })
    }

    fn finish_drags(&mut self) {
        self.crop_drag = None;
        self.timeline_drag = None;
        if std::mem::take(&mut self.resizing) {
            settings::set("panelWidth", self.panel_width.into());
        }
    }

    fn panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match self.tab {
            Tab::Controls => self.controls_tab(cx).into_any_element(),
            Tab::Presets => self.presets_tab(cx).into_any_element(),
            Tab::Export => self.export_tab(cx).into_any_element(),
        };
        div()
            .relative()
            .w(px(self.panel_width))
            .my(px(PANEL_MARGIN))
            .mr(px(PANEL_MARGIN))
            .flex()
            .flex_col()
            .rounded(px(R_LG))
            .border_1()
            .border_color(rgb(LINE))
            .bg(rgb(PANEL))
            .overflow_hidden()
            .child(self.tabs(cx))
            .child(div().id("panel-body").flex_1().min_h_0().overflow_y_scroll().px(px(16.)).pb(px(28.)).child(body))
    }
}

impl Render for Zyan {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.update_thumbs(window);
        let has_panel = self.source.is_some() && !self.clean;
        self.with_shortcuts(div(), cx)
            .size_full()
            .relative()
            .flex()
            .bg(rgb(BG))
            .text_color(rgb(TEXT))
            .when(self.resizing, |d| d.cursor_col_resize())
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, window, cx| {
                if this.crop_drag.is_some() {
                    this.drag_crop(e.position, window, cx);
                }
                if this.timeline_drag.is_some() {
                    this.drag_timeline(e.position, cx);
                }
                if this.resizing {
                    // the panel sits against the right margin, so its width is what is left of the pointer
                    let width = window.viewport_size().width - e.position.x - px(PANEL_MARGIN + HANDLE_WIDTH / 2.0);
                    this.panel_width = (width / px(1.0)).clamp(PANEL_MIN, PANEL_MAX);
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.finish_drags()))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, _| this.finish_drags()))
            .when(has_panel && self.has_sidebar(), |d| d.child(self.video_list(cx)))
            .child(self.stage(window, cx))
            .when(has_panel, |d| {
                d.child(
                    div()
                        .id("panel-handle")
                        .w(px(HANDLE_WIDTH))
                        .flex_none()
                        .cursor_col_resize()
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, _| this.resizing = true)),
                )
                .child(self.panel(cx))
            })
            // messages (saved, copied, imported...) show whether or not the panel is there
            .when_some(self.toast.clone(), |d, message| {
                let bottom = if has_panel { TRANSPORT_HEIGHT + 16.0 } else { 28.0 };
                d.child(div().absolute().bottom(px(bottom)).left_0().right_0().flex().justify_center().child(div().px_3().py(px(6.)).rounded_full().bg(rgb(0xffffff)).text_color(rgb(0x0a0a0a)).text_xs().child(message)))
            })
    }
}

impl Drop for Zyan {
    /// Quitting mid-export must not leave ffmpeg processes behind.
    fn drop(&mut self) {
        self.exports.shutdown();
    }
}
