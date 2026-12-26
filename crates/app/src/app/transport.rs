//! The transport bar under the preview, the before/after view over it, and the playback shortcuts.

use gpui_kit::component::slider::Slider;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::controls::icon_button;
use crate::icons::icon;
use super::Zyan;
use crate::i18n::Key;
use crate::player::Command;
use crate::theme::*;
use crate::tooltip::LiveTip;
use crate::tooltip::text_tip;

actions!(zyan, [Undo, Redo, SetIn, SetOut, CloseCrop, TogglePlay, Back, Forward, BackFar, ForwardFar, StepBack, StepForward]);

pub fn bind_keys(cx: &mut App) {
    // not while typing: a text field has the "Input" context and needs the space bar for itself
    let ctx = Some("Zyan && !Input");
    cx.bind_keys([
        KeyBinding::new("space", TogglePlay, ctx),
        KeyBinding::new("left", Back, ctx),
        KeyBinding::new("right", Forward, ctx),
        KeyBinding::new("shift-left", BackFar, ctx),
        KeyBinding::new("shift-right", ForwardFar, ctx),
        KeyBinding::new(",", StepBack, ctx),
        KeyBinding::new("cmd-z", Undo, ctx),
        KeyBinding::new("cmd-shift-z", Redo, ctx),
        KeyBinding::new("cmd-y", Redo, ctx),
        KeyBinding::new("i", SetIn, ctx),
        KeyBinding::new("o", SetOut, ctx),
        KeyBinding::new("escape", CloseCrop, ctx),
        KeyBinding::new(".", StepForward, ctx),
    ]);
}

/// `m:ss`, and with hundredths while paused so single frames can be told apart.
pub(super) fn clock_precise(seconds: f64) -> String {
    let s = seconds.max(0.0);
    format!("{}:{:05.2}", s as u64 / 60, s % 60.0)
}

pub(super) fn clock(seconds: f64) -> String {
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

    /// One frame back or forward; playback pauses so the frame stays put.
    fn step_frame(&mut self, frames: f64, cx: &mut Context<Self>) {
        let Some(source) = &self.source else { return };
        if self.playing {
            self.player.send(Command::Pause);
        }
        let to = (self.time + frames / source.fps.max(1.0)).clamp(0.0, source.duration.max(0.0));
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
            .on_action(cx.listener(|this, _: &Undo, window, cx| this.undo(window, cx)))
            .on_action(cx.listener(|this, _: &Redo, window, cx| this.redo(window, cx)))
            .on_action(cx.listener(|this, _: &SetIn, _, cx| this.set_in(cx)))
            .on_action(cx.listener(|this, _: &SetOut, _, cx| this.set_out(cx)))
            .on_action(cx.listener(|this, _: &CloseCrop, _, cx| this.leave_crop(cx)))
            .on_action(cx.listener(|this, _: &StepBack, _, cx| this.step_frame(-1.0, cx)))
            .on_action(cx.listener(|this, _: &StepForward, _, cx| this.step_frame(1.0, cx)))
    }

    pub(super) fn transport(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let duration = self.source.as_ref().map_or(0.0, |s| s.duration);
        let time = |text: String, width: f32| div().w(px(width)).flex_none().text_xs().text_color(rgb(MUTED)).child(text);
        let view = cx.entity();
        let live = move |text: fn(&Zyan) -> &'static str| LiveTip { view: view.clone(), text };
        let toggle = |id: &'static str, glyph: &'static str, tip: LiveTip, on: bool| icon_button(id, icon(glyph), tip).when(on, |d| d.bg(rgb(TAB_ON)).text_color(rgb(0xffffff)));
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
            .rounded(px(R_LG))
            .border_1()
            .border_color(rgb(LINE))
            .bg(rgb(PANEL))
            .child(icon_button("play", icon(if self.playing { "pause" } else { "play" }), live(|z| z.t(if z.playing { Key::TrPause } else { Key::TrPlay }))).on_click(cx.listener(|this, _, _, _| this.toggle_play())))
            .child(time(if self.playing { clock(self.time) } else { clock_precise(self.time) }, 52.))
            .child(div().flex_1().relative().child(Slider::new(&self.seek)).children(self.trim_marker()))
            .child(time(clock(duration), 40.))
            .child(self.edit_buttons(cx))
            .when(self.source.as_ref().is_some_and(|s| s.has_audio), |d| {
                d.child(icon_button("mute", icon(if self.muted { "volume-x" } else { "volume-2" }), live(|z| z.t(if z.muted { Key::TrUnmute } else { Key::TrMute }))).on_click(cx.listener(|this, _, _, cx| {
                    this.muted = !this.muted;
                    this.player.send(Command::Mute(this.muted));
                    cx.notify();
                })))
            })
            .child(toggle("loop", "repeat", live(|z| z.t(Key::TrLoop)), self.looping).on_click(cx.listener(|this, _, _, cx| {
                this.looping = !this.looping;
                this.player.send(Command::Loop(this.looping));
                cx.notify();
            })))
            .child(toggle("original", "wand-sparkles", live(|z| z.t(if z.original { Key::TrEffect } else { Key::TrOriginal })), !self.original).on_click(cx.listener(|this, _, _, cx| {
                this.original = !this.original;
                this.player.send(Command::Original(this.original));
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
                    .cursor_pointer().active(|s| s.opacity(0.8))
                    .text_color(rgb(MUTED))
                    .hover(|s| s.bg(rgb(HOVER)).text_color(rgb(0xffffff)))
                    .child(icon("upload"))
                    .tooltip({
                        let text = self.t(Key::TrReplace);
                        text_tip(text)
                    })
                    .on_click(cx.listener(|this, _, _, cx| this.pick_video(cx))),
            )
    }
}
