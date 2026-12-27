//! The window's outer layer: the dashboard that lists the tools, and whichever tool is open.
//! A tool is a view of its own; to add one, give it an entry in `TOOLS` and a case in `Shell::tool_view`.

use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::{icon_button, CheckUpdates, Home, Zyan};
use crate::i18n::{self, Key, Lang};
use crate::icons::icon;
use crate::settings;
use crate::theme::*;
use crate::update::{self, Update};

#[derive(Clone, Copy, PartialEq, Eq)]
enum ToolId {
    VideoStyle,
}

struct Tool {
    id: ToolId,
    name: Key,
    description: Key,
    /// A bundled icon (see `icons.rs`).
    icon: &'static str,
}

const TOOLS: &[Tool] = &[Tool { id: ToolId::VideoStyle, name: Key::ToolVideoStyleName, description: Key::ToolVideoStyleDesc, icon: "film" }];

const CARD_W: f32 = 300.0;

/// Where the update offered in the top right of the dashboard stands.
#[derive(Clone)]
enum UpdateState {
    Idle,
    Available(Update),
    Downloading(f32),
    Installing,
    Failed(Update, String),
}

const CHECK_EVERY: Duration = Duration::from_secs(6 * 3600);

pub struct Shell {
    /// The tool on screen; `None` is the dashboard.
    open: Option<ToolId>,
    video_style: Entity<Zyan>,
    update: UpdateState,
    /// A short note next to the settings button ("up to date" after a manual check).
    note: Option<&'static str>,
}

impl Shell {
    pub fn new(window: &mut Window, cx: &mut Context<Self>, initial: Option<PathBuf>) -> Self {
        let video_style = cx.new(|cx| Zyan::new(window, cx));
        // a tool asks to go home; its language and state changes redraw the dashboard too
        cx.subscribe(&video_style, |this: &mut Self, _, _: &Home, cx| this.go_home(cx)).detach();
        cx.observe(&video_style, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&video_style, |this: &mut Self, _, _: &CheckUpdates, cx| this.check_now(cx)).detach();
        let update = match update::take_failure() {
            // the swap script could not replace the app: offer the manual download
            Some(why) => UpdateState::Failed(Update { version: String::new(), notes_url: update::releases_page(), zip_url: String::new(), zip_size: 0, sha256: String::new(), notes: String::new() }, why),
            None => UpdateState::Idle,
        };
        let mut shell = Shell { open: None, video_style, update, note: None };
        shell.watch_releases(cx);
        // `zyan clip.mp4` goes straight into the tool
        if let Some(path) = initial {
            shell.open_tool(ToolId::VideoStyle, window, cx);
            shell.video_style.update(cx, |zyan, cx| zyan.load(path, cx));
        }
        shell
    }

    /// A first look shortly after launch, then every few hours while the app stays open.
    fn watch_releases(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(4)).await;
            loop {
                let found = cx.background_spawn(async { update::check() }).await;
                if this.update(cx, |this, cx| this.found(found, false, cx)).is_err() {
                    break;
                }
                cx.background_executor().timer(CHECK_EVERY).await;
            }
        })
        .detach();
    }

    fn check_now(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let found = cx.background_spawn(async { update::check() }).await;
            this.update(cx, |this, cx| this.found(found, true, cx)).ok();
        })
        .detach();
    }

    fn found(&mut self, found: Option<Update>, manual: bool, cx: &mut Context<Self>) {
        // a download or a failure message in progress is not replaced by a background check
        if !matches!(self.update, UpdateState::Idle | UpdateState::Available(_)) {
            return;
        }
        // a skipped version stays hidden until a newer one comes out; the manual check in the settings shows it again
        let skipped = settings::get("skippedVersion").and_then(|v| v.as_str().map(str::to_string));
        self.update = match found {
            Some(u) if manual || skipped.as_deref() != Some(u.version.as_str()) => UpdateState::Available(u),
            _ => UpdateState::Idle,
        };
        if manual && matches!(self.update, UpdateState::Idle) {
            self.note = Some("up-to-date");
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_secs(4)).await;
                this.update(cx, |this, cx| {
                    this.note = None;
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
        cx.notify();
    }

    fn start_update(&mut self, update: Update, cx: &mut Context<Self>) {
        if self.video_style.read(cx).is_exporting() || !update::can_install() {
            // a running export is never cut short, and a build run from cargo can't replace itself
            if update::can_install() {
                self.update = UpdateState::Failed(update, "busy".into());
            } else {
                cx.open_url(&update.notes_url);
            }
            cx.notify();
            return;
        }
        self.update = UpdateState::Downloading(0.0);
        cx.notify();
        let (tx, rx) = async_channel::unbounded::<f32>();
        let job = cx.background_spawn({
            let update = update.clone();
            async move { update::install(&update, |p| { tx.try_send(p).ok(); }) }
        });
        cx.spawn(async move |this, cx| {
            while let Ok(p) = rx.recv().await {
                this.update(cx, |this, cx| {
                    if let UpdateState::Downloading(shown) = &mut this.update {
                        *shown = p;
                        cx.notify();
                    }
                })
                .ok();
            }
            let result = job.await;
            this.update(cx, |this, cx| match result {
                Ok(()) => {
                    this.update = UpdateState::Installing;
                    cx.notify();
                    // no ffmpeg process or `.part` file may outlive the app
                    this.video_style.update(cx, |zyan, _| zyan.stop_for_quit());
                    cx.quit();
                }
                Err(error) => {
                    this.update = UpdateState::Failed(update, error);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn skip_update(&mut self, version: &str, cx: &mut Context<Self>) {
        settings::set("skippedVersion", version.into());
        self.update = UpdateState::Idle;
        cx.notify();
    }

    /// The one button in the top right: only there while a new version is known (or an update is under way).
    fn update_button(&self, lang: Lang, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (label, failed, busy) = match &self.update {
            UpdateState::Idle => {
                return self.note.map(|_| div().text_xs().text_color(rgb(MUTED)).child(Key::UpdateUpToDate.text(lang)).into_any_element());
            }
            UpdateState::Available(_) => (Key::UpdateButton.text(lang).to_string(), false, false),
            UpdateState::Downloading(p) => (i18n::fill(Key::UpdateDownloading.text(lang), &[("n", &format!("{}", (p * 100.0).round()))]), false, true),
            UpdateState::Installing => (Key::UpdateInstalling.text(lang).to_string(), false, true),
            UpdateState::Failed(..) => (Key::UpdateFailedTitle.text(lang).to_string(), true, false),
        };
        Some(
            div()
                .id("update-button")
                .flex()
                .items_center()
                .gap(px(6.))
                .px_3()
                .py(px(5.))
                .rounded(px(R_MD))
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .when(!busy, |d| d.cursor_pointer().active(|s| s.opacity(0.8)).hover(|s| s.opacity(0.9)))
                .when(failed, |d| d.bg(rgba(0xff8a8a26)).text_color(rgb(DANGER)))
                .when(!failed, |d| d.bg(rgb(ACCENT)).text_color(rgb(0x0a0a0a)))
                .child(icon("download"))
                .child(label)
                .on_click(cx.listener(|this, _, window, cx| this.open_update_dialog(window, cx)))
                .into_any_element(),
        )
    }

    /// The version, what changed, and Close / Update now. It follows the update's state, so the button turns into the progress.
    fn open_update_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity();
        window.open_dialog(cx, move |dialog, _, cx| {
            let shell = this.read(cx);
            let lang = shell.lang(cx);
            let state = shell.update.clone();
            let button = |id: &'static str, label: String, primary: bool, enabled: bool| {
                div()
                    .id(id)
                    .px_3()
                    .py(px(6.))
                    .rounded(px(R_MD))
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(enabled, |d| d.cursor_pointer().active(|s| s.opacity(0.8)))
                    .when(!enabled, |d| d.opacity(0.5))
                    .bg(rgb(if primary { ACCENT } else { FIELD }))
                    .text_color(rgb(if primary { 0x0a0a0a } else { TEXT_SOFT }))
                    .child(label)
            };
            let (update, error, primary) = match &state {
                UpdateState::Available(u) => (Some(u.clone()), None, None),
                UpdateState::Failed(u, why) => (Some(u.clone()), Some(why.clone()), None),
                UpdateState::Downloading(p) => (None, None, Some(button("update-now", i18n::fill(Key::UpdateDownloading.text(lang), &[("n", &format!("{}", (p * 100.0).round()))]), true, false))),
                UpdateState::Installing => (None, None, Some(button("update-now", Key::UpdateInstalling.text(lang).to_string(), true, false))),
                UpdateState::Idle => (None, None, None),
            };
            let version = update.as_ref().map(|u| u.version.clone()).unwrap_or_default();
            let title = if error.is_some() && version.is_empty() { Key::UpdateFailedTitle.text(lang).to_string() } else { i18n::fill(Key::UpdateAvailable.text(lang), &[("version", &version)]) };
            let mut footer = div().flex().justify_end().gap_2();
            if let Some(button) = primary {
                footer = footer.child(button);
            }
            if let (Some(u), None, UpdateState::Available(_)) = (&update, &error, &state) {
                let (this, version) = (this.clone(), u.version.clone());
                footer = footer.child(button("update-skip", Key::UpdateSkip.text(lang).to_string(), false, true).on_click(move |_, window, cx| {
                    this.update(cx, |this, cx| this.skip_update(&version, cx));
                    window.close_dialog(cx);
                }));
            }
            if let Some(u) = &update {
                let (go, notes_url) = (u.clone(), u.notes_url.clone());
                if error.is_some() {
                    footer = footer.child(button("update-manual", Key::UpdateManual.text(lang).to_string(), false, true).on_click(move |_, _, cx| cx.open_url(&notes_url)));
                }
                if !go.zip_url.is_empty() {
                    let label = if error.is_some() { Key::UpdateRetry } else { Key::UpdateNow };
                    let this = this.clone();
                    footer = footer.child(button("update-now", label.text(lang).to_string(), true, true).on_click(move |_, _, cx| {
                        let go = go.clone();
                        this.update(cx, |this, cx| this.start_update(go, cx));
                    }));
                }
            }
            let message = error.map(|why| if why == "busy" { Key::UpdateBusy.text(lang).to_string() } else { i18n::fill(Key::UpdateFailed.text(lang), &[("error", &why)]) });
            let notes = update.as_ref().map(|u| update::note_lines(&u.notes)).unwrap_or_default();
            dialog.title(title).child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .when_some(message, |d, m| d.child(div().text_sm().text_color(rgb(DANGER)).child(m)))
                    .when(!notes.is_empty(), |d| {
                        d.child(div().text_xs().text_color(rgb(MUTED)).child(Key::UpdateNotes.text(lang))).child(
                            div().id("update-notes").max_h(px(280.)).overflow_y_scroll().flex().flex_col().gap(px(4.)).children(notes.into_iter().map(|line| match line {
                                update::NoteLine::Heading(h) => div().mt_2().text_sm().font_weight(FontWeight::SEMIBOLD).child(h).into_any_element(),
                                update::NoteLine::Item(i) => div().flex().gap(px(8.)).text_sm().text_color(rgb(TEXT_SOFT)).child(div().child("•")).child(div().flex_1().child(i)).into_any_element(),
                            })),
                        )
                    }),
            ).footer(footer)
        });
    }

    fn lang(&self, cx: &App) -> Lang {
        self.video_style.read(cx).lang()
    }

    fn open_tool(&mut self, id: ToolId, window: &mut Window, cx: &mut Context<Self>) {
        self.open = Some(id);
        self.tool_entity(id).update(cx, |zyan, cx| zyan.focus(window, cx));
        cx.notify();
    }

    fn go_home(&mut self, cx: &mut Context<Self>) {
        self.video_style.update(cx, |zyan, _| zyan.pause());
        self.open = None;
        cx.notify();
    }

    fn tool_entity(&self, id: ToolId) -> &Entity<Zyan> {
        match id {
            ToolId::VideoStyle => &self.video_style,
        }
    }

    fn card(&self, tool: &'static Tool, lang: Lang, cx: &mut Context<Self>) -> impl IntoElement {
        let id = tool.id;
        div()
            .id(tool.icon)
            .w(px(CARD_W))
            .p(px(20.))
            .flex()
            .flex_col()
            .gap(px(14.))
            .rounded(px(R_LG))
            .border_1()
            .border_color(rgb(LINE))
            .bg(rgb(PANEL))
            .cursor_pointer()
            .hover(|s| s.border_color(rgb(ACCENT)).bg(rgb(TAB_ON)))
            .active(|s| s.opacity(0.9))
            .child(div().size(px(44.)).flex_none().flex().items_center().justify_center().rounded(px(R_MD)).bg(rgba(0x7b8cff26)).text_color(rgb(ACCENT)).child(Icon::empty().path(format!("icons/{}.svg", tool.icon)).with_size(px(22.))))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(div().text_base().font_weight(FontWeight::SEMIBOLD).text_color(rgb(TEXT)).child(tool.name.text(lang)))
                    .child(div().text_sm().text_color(rgb(MUTED)).child(tool.description.text(lang))),
            )
            .child(div().flex().items_center().gap(px(4.)).text_xs().text_color(rgb(ACCENT)).child(Key::ToolOpen.text(lang)).child(icon("chevron-right")))
            .on_click(cx.listener(move |this, _, window, cx| this.open_tool(id, window, cx)))
    }

    /// A quiet slot after the real tools, so a single card doesn't look like the whole app.
    fn more_card(&self, lang: Lang) -> impl IntoElement {
        div()
            .w(px(CARD_W))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(10.))
            .rounded(px(R_LG))
            .border_2()
            .border_dashed()
            .border_color(rgb(LINE))
            .text_color(rgb(FAINT))
            .child(icon("plus"))
            .child(div().text_sm().child(Key::DashboardMore.text(lang)))
    }

    fn dashboard(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.lang(cx);
        let video = self.video_style.clone();
        div()
            .id("dashboard")
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .items_center()
            .overflow_hidden()
            .drag_over::<ExternalPaths>(|style, _, _, _| style.bg(rgba(0x7b8cff12)))
            .on_drop(cx.listener(move |this, paths: &ExternalPaths, window, cx| {
                this.open_tool(ToolId::VideoStyle, window, cx);
                let paths = paths.paths().to_vec();
                video.update(cx, |zyan, cx| zyan.drop_paths(&paths, cx));
            }))
            // the title bar is transparent, so this strip is what the window is dragged by
            .child(div().absolute().top_0().left_0().right_0().h(px(36.)).window_control_area(WindowControlArea::Drag))
            .child(
                div()
                    .absolute()
                    .top(px(crate::app::TOPBAR_CENTER - 15.))
                    .right(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .children(self.update_button(lang, cx))
                    .child(icon_button("settings-dashboard", icon("settings"), Key::SettingsTitle.text(lang)).on_click(cx.listener(|this, _, window, cx| {
                        this.video_style.update(cx, |zyan, cx| zyan.open_settings(window, cx));
                    }))),
            )
            .child(
                div()
                    .id("dashboard-scroll")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .px(px(48.))
                    .pt(px(88.))
                    .pb(px(48.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(
                        div()
                            .w_full()
                            .max_w(px(CARD_W * 3. + 48.))
                            .flex()
                            .flex_col()
                            .gap(px(32.))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.))
                                    .child(div().text_2xl().font_weight(FontWeight::SEMIBOLD).child(Key::DashboardTitle.text(lang)))
                                    .child(div().text_sm().text_color(rgb(MUTED)).child(Key::DashboardSubtitle.text(lang))),
                            )
                            .child(div().flex().flex_wrap().gap(px(24.)).children(TOOLS.iter().map(|t| self.card(t, lang, cx).into_any_element())).child(self.more_card(lang)))
                    ),
            )
    }
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match self.open {
            Some(id) => div().size_full().child(self.tool_entity(id).clone()).into_any_element(),
            None => self.dashboard(cx).into_any_element(),
        };
        div().size_full().bg(rgb(BG)).text_color(rgb(TEXT)).child(content)
    }
}
