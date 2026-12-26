//! The transport bar under the preview, the before/after view over it, and the playback shortcuts.

use gpui_kit::component::slider::Slider;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::controls::icon_button;
use super::Zyan;
use crate::i18n::Key;
use crate::player::Command;
use crate::theme::*;

actions!(zyan, [TogglePlay, Back, Forward, BackFar, ForwardFar]);

pub fn bind_keys(cx: &mut App) {
    // not while typing: a text field has the "Input" context and needs the space bar for itself
    let ctx = Some("Zyan && !Input");
    cx.bind_keys([
        KeyBinding::new("space", TogglePlay, ctx),
        KeyBinding::new("left", Back, ctx),
        KeyBinding::new("right", Forward, ctx),
        KeyBinding::new("shift-left", BackFar, ctx),
        KeyBinding::new("shift-right", ForwardFar, ctx),
    ]);
}

fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

impl Zyan {
    pub(super) fn toggle_play(&mut self) {
        self.player.send(if self.playing { Command::Pause } else { Command::Play });
    }

    fn nudge(&mut self, seconds: f64, cx: &mut Context<Self>) {
        let Some(source) = &self.source else { return };
        let to = (self.time + seconds).clamp(0.0, source.duration.max(0.0));
        self.time = to;
        self.player.send(Command::Seek(to));
        cx.notify();
    }

    /// The root's shortcut handlers.
    pub(super) fn with_shortcuts(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.key_context("Zyan")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &TogglePlay, _, _| this.toggle_play()))
            .on_action(cx.listener(|this, _: &Back, _, cx| this.nudge(-1.0, cx)))
            .on_action(cx.listener(|this, _: &Forward, _, cx| this.nudge(1.0, cx)))
            .on_action(cx.listener(|this, _: &BackFar, _, cx| this.nudge(-5.0, cx)))
            .on_action(cx.listener(|this, _: &ForwardFar, _, cx| this.nudge(5.0, cx)))
    }

    fn set_split(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let bounds = self.picture.get();
        if bounds.size.width > px(0.) {
            self.split = ((x - bounds.origin.x) / bounds.size.width).clamp(0.01, 0.99);
            cx.notify();
        }
    }

    /// The processed picture, with the untouched one revealed left of a draggable line while comparing.
    pub(super) fn picture(&self, image: &std::sync::Arc<RenderImage>, w: Pixels, h: Pixels, cx: &mut Context<Self>) -> impl IntoElement {
        let bounds = self.picture.clone();
        let comparing = self.compare.then(|| self.original.clone()).flatten();
        let tag = |text: &'static str| div().px_2().py(px(2.)).rounded_full().bg(rgba(0x00000099)).text_xs().text_color(rgb(0xffffff)).child(text);
        div()
            .id("picture")
            .relative()
            .w(w)
            .h(h)
            .rounded(px(6.))
            .overflow_hidden()
            .child(canvas(move |b, _, _| bounds.set(b), |_, _, _, _| {}).absolute().top_0().left_0().size_full())
            .child(img(image.clone()).w(w).h(h))
            .when_some(comparing, |d, original| {
                let x = w * self.split;
                d.child(div().absolute().top_0().left_0().h(h).w(x).overflow_hidden().child(img(original).flex_none().w(w).h(h)))
                    .child(div().absolute().top(px(8.)).left(px(8.)).child(tag(self.t(Key::CompareBefore))))
                    .child(div().absolute().top(px(8.)).right(px(8.)).child(tag(self.t(Key::CompareAfter))))
                    .child(div().absolute().top_0().left(x - px(1.)).w(px(2.)).h(h).bg(rgb(0xffffff)))
                    .child(div().absolute().top(h / 2. - px(14.)).left(x - px(14.)).size(px(28.)).rounded_full().bg(rgb(0xffffff)).text_color(rgb(0x0a0a0a)).flex().items_center().justify_center().text_xs().child("⟷"))
                    .cursor_col_resize()
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, _, cx| {
                        this.dragging_split = true;
                        this.set_split(e.position.x, cx);
                    }))
                    .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                        if this.dragging_split {
                            this.set_split(e.position.x, cx);
                        }
                    }))
                    .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.dragging_split = false))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, _| this.dragging_split = false))
            })
    }

    pub(super) fn transport(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let duration = self.source.as_ref().map_or(0.0, |s| s.duration);
        let time = |text: String| div().w(px(40.)).flex_none().text_xs().text_color(rgb(MUTED)).child(text);
        let toggle = |id: &'static str, glyph: &'static str, tip: &'static str, on: bool| icon_button(id, glyph, tip).when(on, |d| d.bg(rgb(TAB_ON)).text_color(rgb(0xffffff)));
        div()
            .absolute()
            .left(px(12.))
            .right(px(12.))
            .bottom(px(12.))
            .h(px(56.))
            .px(px(14.))
            .flex()
            .items_center()
            .gap_2()
            .rounded(px(14.))
            .border_1()
            .border_color(rgb(LINE))
            .bg(rgb(PANEL))
            .child(icon_button("play", if self.playing { "⏸" } else { "▶" }, self.t(if self.playing { Key::TrPause } else { Key::TrPlay })).on_click(cx.listener(|this, _, _, _| this.toggle_play())))
            .child(time(clock(self.time)))
            .child(div().flex_1().child(Slider::new(&self.seek)))
            .child(time(clock(duration)))
            .when(self.source.as_ref().is_some_and(|s| s.has_audio), |d| {
                d.child(toggle("mute", if self.muted { "🔇" } else { "🔊" }, self.t(if self.muted { Key::TrUnmute } else { Key::TrMute }), self.muted).on_click(cx.listener(|this, _, _, cx| {
                    this.muted = !this.muted;
                    this.player.send(Command::Mute(this.muted));
                    cx.notify();
                })))
            })
            .child(toggle("loop", "↻", self.t(Key::TrLoop), self.looping).on_click(cx.listener(|this, _, _, cx| {
                this.looping = !this.looping;
                this.player.send(Command::Loop(this.looping));
                cx.notify();
            })))
            .child(toggle("compare", "◐", self.t(Key::TrCompare), self.compare).on_click(cx.listener(|this, _, _, cx| {
                this.compare = !this.compare;
                this.player.send(Command::Compare(this.compare));
                cx.notify();
            })))
            .child(
                div()
                    .id("replace")
                    .w(px(30.))
                    .h(px(30.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_color(rgb(MUTED))
                    .hover(|s| s.bg(rgb(0x26262c)).text_color(rgb(0xffffff)))
                    .child("⤒")
                    .tooltip({
                        let text = self.t(Key::TrReplace);
                        move |window, cx| Tooltip::new(text).build(window, cx)
                    })
                    .on_click(cx.listener(|this, _, _, cx| this.pick_video(cx))),
            )
    }
}
