//! The window's outer layer: the dashboard that lists the tools, and whichever tool is open.
//! A tool is a view of its own; to add one, give it an entry in `TOOLS` and a case in `Shell::tool_view`.

use std::path::PathBuf;
use std::time::Duration;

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
            Some(why) => UpdateState::Failed(Update { version: String::new(), notes_url: update::releases_page(), zip_url: String::new(), zip_size: 0, sha256: String::new() }, why),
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

    /// The pill and button left of the settings button; empty when there is nothing to say.
    fn update_banner(&self, lang: Lang, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pill = |text: String, danger: bool| {
            div().px_3().py(px(5.)).rounded(px(R_MD)).text_xs().bg(rgba(if danger { 0xff8a8a1f } else { 0x7b8cff26 })).text_color(rgb(if danger { DANGER } else { TEXT })).child(text)
        };
        let button = |id: &'static str, label: &'static str, primary: bool| {
            div()
                .id(id)
                .px_3()
                .py(px(5.))
                .rounded(px(R_MD))
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .cursor_pointer()
                .when(primary, |d| d.bg(rgb(ACCENT)).text_color(rgb(0x0a0a0a)).hover(|s| s.opacity(0.9)))
                .when(!primary, |d| d.bg(rgb(FIELD)).text_color(rgb(TEXT_SOFT)).hover(|s| s.bg(rgb(HOVER))))
                .active(|s| s.opacity(0.8))
                .child(label)
        };
        let row = div().flex().items_center().gap(px(8.));
        match &self.update {
            UpdateState::Idle => self.note.map(|_| row.child(div().text_xs().text_color(rgb(MUTED)).child(Key::UpdateUpToDate.text(lang))).into_any_element()),
            UpdateState::Available(u) => {
                let (version, go, skip, notes) = (u.version.clone(), u.clone(), u.version.clone(), u.notes_url.clone());
                Some(
                    row.child(
                        pill(i18n::fill(Key::UpdateAvailable.text(lang), &[("version", &version)]), false)
                            .id("update-pill")
                            .cursor_pointer()
                            .tooltip(crate::tooltip::text_tip(Key::UpdateNotes.text(lang)))
                            .on_click(move |_, _, cx| cx.open_url(&notes)),
                    )
                    .child(button("update-skip", Key::UpdateSkip.text(lang), false).on_click(cx.listener(move |this, _, _, cx| this.skip_update(&skip, cx))))
                    .child(
                        button("update-go", Key::UpdateButton.text(lang), true)
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(icon("download"))
                            .on_click(cx.listener(move |this, _, _, cx| this.start_update(go.clone(), cx))),
                    )
                    .into_any_element(),
                )
            }
            UpdateState::Downloading(p) => Some(row.child(pill(i18n::fill(Key::UpdateDownloading.text(lang), &[("n", &format!("{}", (p * 100.0).round()))]), false)).into_any_element()),
            UpdateState::Installing => Some(row.child(pill(Key::UpdateInstalling.text(lang).to_string(), false)).into_any_element()),
            UpdateState::Failed(u, why) => {
                let (retry, notes) = (u.clone(), u.notes_url.clone());
                let message = if why == "busy" { Key::UpdateBusy.text(lang).to_string() } else { i18n::fill(Key::UpdateFailed.text(lang), &[("error", why)]) };
                let mut row = row.child(pill(message, true));
                if !retry.zip_url.is_empty() {
                    row = row.child(button("update-retry", Key::UpdateRetry.text(lang), true).on_click(cx.listener(move |this, _, _, cx| this.start_update(retry.clone(), cx))));
                }
                Some(row.child(button("update-manual", Key::UpdateManual.text(lang), false).on_click(move |_, _, cx| cx.open_url(&notes))).into_any_element())
            }
        }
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
                    .children(self.update_banner(lang, cx))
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
