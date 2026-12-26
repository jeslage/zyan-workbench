//! Trim and crop: the in/out points on the seek bar, and the crop mode where the window to keep is dragged over the whole frame.

use gpui_kit::component::slider::Slider;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use zyan_engine::edit::{Crop, Format, MAX_ZOOM, MIN_TRIM};

use super::controls::icon_button;
use super::{Zyan, HANDLE_WIDTH, PANEL_MARGIN, STAGE_PAD, TRANSPORT_HEIGHT};
use crate::i18n::Key;
use crate::icons::icon;
use crate::player::Command;
use crate::theme::*;

/// A drag of the crop window: where the pointer and the window's centre were when it began.
#[derive(Clone, Copy)]
pub(super) struct CropDrag {
    pointer: Point<Pixels>,
    cx: f64,
    cy: f64,
}

impl Zyan {
    /// Tells the player about the current trim and crop.
    pub(super) fn push_edit(&self) {
        self.player.send(Command::Edit(Box::new(self.edit)));
    }

    fn duration(&self) -> f64 {
        self.source.as_ref().map_or(0.0, |s| s.duration)
    }

    /// Stores a trim, dropping it when it covers the whole video.
    fn set_trim(&mut self, start: f64, end: f64, cx: &mut Context<Self>) {
        self.checkpoint(false);
        let duration = self.duration();
        self.edit.trim = (start > 0.0 || end < duration).then_some((start, end));
        self.push_edit();
        cx.notify();
    }

    pub(super) fn set_in(&mut self, cx: &mut Context<Self>) {
        let duration = self.duration();
        let (_, end) = self.edit.range(duration);
        let start = self.time.clamp(0.0, (duration - MIN_TRIM).max(0.0));
        let end = if end - start < MIN_TRIM { duration } else { end };
        self.set_trim(start, end, cx);
    }

    pub(super) fn set_out(&mut self, cx: &mut Context<Self>) {
        let duration = self.duration();
        let (start, _) = self.edit.range(duration);
        let end = self.time.clamp(MIN_TRIM, duration);
        let start = if end - start < MIN_TRIM { 0.0 } else { start };
        self.set_trim(start, end, cx);
    }

    pub(super) fn clear_trim(&mut self, cx: &mut Context<Self>) {
        self.checkpoint(false);
        self.edit.trim = None;
        self.push_edit();
        cx.notify();
    }

    pub(super) fn toggle_crop(&mut self, cx: &mut Context<Self>) {
        if self.cropping {
            self.leave_crop(cx);
        } else if self.source.is_some() {
            self.cropping = true;
            self.player.send(Command::Pause);
            self.player.send(Command::Adjusting(true));
            cx.notify();
        }
    }

    pub(super) fn leave_crop(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.cropping) {
            self.crop_drag = None;
            self.player.send(Command::Adjusting(false));
            cx.notify();
        }
    }

    fn set_format(&mut self, format: Format, cx: &mut Context<Self>) {
        self.checkpoint(false);
        self.edit.crop.format = format;
        self.push_edit();
        cx.notify();
    }

    pub(super) fn set_zoom(&mut self, zoom: f64, window: &mut Window, cx: &mut Context<Self>) {
        self.checkpoint(true);
        self.edit.crop.zoom = zoom.clamp(1.0, MAX_ZOOM);
        self.zoom.update(cx, |s, cx| s.set_value(self.edit.crop.zoom as f32, window, cx));
        self.push_edit();
        cx.notify();
    }

    fn reset_crop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.checkpoint(false);
        self.edit.crop = Crop::default();
        self.zoom.update(cx, |s, cx| s.set_value(1.0, window, cx));
        self.push_edit();
        cx.notify();
    }

    /// The crop differs from the whole frame.
    pub(super) fn is_cropped(&self) -> bool {
        !self.edit.crop.is_identity()
    }

    /// How big the picture is drawn: as large as fits beside the panel and above the transport bar.
    pub(super) fn picture_size(&self, window: &Window) -> (Pixels, Pixels) {
        let (fw, fh) = self.frame_size;
        let view = window.viewport_size();
        let list = if self.has_sidebar() { super::batch::SIDEBAR_WIDTH + 12.0 } else { 0.0 };
        let avail_w = (view.width - px(self.panel_width + HANDLE_WIDTH + PANEL_MARGIN + list + STAGE_PAD * 2.0)).max(px(0.));
        let avail_h = (view.height - px(TRANSPORT_HEIGHT + STAGE_PAD * 2.0)).max(px(0.));
        let aspect = fw.max(1) as f32 / fh.max(1) as f32;
        let w = avail_w.min(avail_h * aspect);
        (w, w / aspect)
    }

    pub(super) fn drag_crop(&mut self, pointer: Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        let Some(drag) = self.crop_drag else { return };
        let (w, h) = self.picture_size(window);
        if w <= px(0.) || h <= px(0.) {
            return;
        }
        self.checkpoint(true);
        // the window follows the pointer
        self.edit.crop.cx = (drag.cx + ((pointer.x - drag.pointer.x) / w) as f64).clamp(0.0, 1.0);
        self.edit.crop.cy = (drag.cy + ((pointer.y - drag.pointer.y) / h) as f64).clamp(0.0, 1.0);
        self.push_edit();
        cx.notify();
    }

    /// The picture while cropping: the whole frame, dimmed outside the window that will be kept, which can be dragged and zoomed.
    pub(super) fn crop_picture(&self, image: &std::sync::Arc<RenderImage>, w: Pixels, h: Pixels, cx: &mut Context<Self>) -> impl IntoElement {
        let source = self.source.as_ref();
        let (sw, sh) = source.map_or((1, 1), |s| (s.width, s.height));
        let r = self.edit.crop.rect(sw, sh);
        let (x, y) = (w * (r.x as f32 / sw as f32), h * (r.y as f32 / sh as f32));
        let (kw, kh) = (w * (r.w as f32 / sw as f32), h * (r.h as f32 / sh as f32));
        let dim = || div().absolute().bg(rgba(0x000000a0));
        div()
            .id("crop-picture")
            .relative()
            .w(w)
            .h(h)
            .rounded(px(R_SM))
            .overflow_hidden()
            .cursor_move()
            .child(img(image.clone()).w(w).h(h))
            .child(dim().top_0().left_0().w(w).h(y))
            .child(dim().top(y + kh).left_0().w(w).h(h - y - kh))
            .child(dim().top(y).left_0().w(x).h(kh))
            .child(dim().top(y).left(x + kw).w(w - x - kw).h(kh))
            .child(div().absolute().top(y).left(x).w(kw).h(kh).border_2().border_color(rgb(0xffffff)))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, _, _| {
                this.crop_drag = Some(CropDrag { pointer: e.position, cx: this.edit.crop.cx, cy: this.edit.crop.cy });
            }))
            .on_scroll(cx.listener(|this, e: &ScrollEvent, window, cx| {
                let dy = e.delta.pixel_delta(px(16.)).y / px(1.);
                this.set_zoom(this.edit.crop.zoom * (1.0 + dy as f64 * 0.004), window, cx);
            }))
    }

    /// Format, zoom and the way out, floating above the transport bar while cropping.
    pub(super) fn crop_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let current = self.edit.crop.format;
        let chip = |format: Format, label: &'static str| {
            let on = format == current;
            div()
                .id(label)
                .px(px(10.))
                .py(px(5.))
                .rounded(px(R_SM))
                .text_xs()
                .cursor_pointer()
                .active(|s| s.opacity(0.8))
                .bg(rgb(if on { ACCENT } else { FIELD }))
                .text_color(rgb(if on { 0x0a0a0a } else { TEXT_SOFT }))
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| this.set_format(format, cx)))
        };
        let button = |id: &'static str, label: &'static str, primary: bool| {
            div()
                .id(id)
                .px_3()
                .py(px(5.))
                .rounded(px(R_SM))
                .text_xs()
                .cursor_pointer()
                .active(|s| s.opacity(0.8))
                .bg(rgb(if primary { ACCENT } else { HOVER }))
                .text_color(rgb(if primary { 0x0a0a0a } else { TEXT_SOFT }))
                .child(label)
        };
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(TRANSPORT_HEIGHT + 4.))
            .flex()
            .justify_center()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py(px(8.))
                    .rounded(px(R_LG))
                    .border_1()
                    .border_color(rgb(LINE))
                    .bg(rgb(PANEL))
                    .child(chip(Format::Original, self.t(Key::FormatOriginal)))
                    .child(chip(Format::Reel, "9:16"))
                    .child(chip(Format::Portrait, "4:5"))
                    .child(chip(Format::Square, "1:1"))
                    .child(chip(Format::Wide, "16:9"))
                    .child(div().ml_2().text_xs().text_color(rgb(MUTED)).child(self.t(Key::CropZoom)))
                    .child(div().w(px(120.)).child(Slider::new(&self.zoom)))
                    .child(button("crop-reset", self.t(Key::CropReset), false).on_click(cx.listener(|this, _, window, cx| this.reset_crop(window, cx))))
                    .child(button("crop-done", self.t(Key::CropDone), true).on_click(cx.listener(|this, _, _, cx| this.leave_crop(cx)))),
            )
    }

    /// The trimmed stretch of the seek bar, drawn under it.
    pub(super) fn trim_marker(&self) -> Option<impl IntoElement> {
        let duration = self.duration();
        let (start, end) = self.edit.trim?;
        if duration <= 0.0 {
            return None;
        }
        Some(div().absolute().bottom(px(1.)).left(relative((start / duration) as f32)).w(relative(((end - start) / duration) as f32)).h(px(3.)).rounded_full().bg(rgb(ACCENT)))
    }

    /// The buttons for the crop and trim, for the transport bar.
    pub(super) fn edit_buttons(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let trimmed = self.edit.trim.is_some();
        let on = |d: Stateful<Div>, active: bool| d.when(active, |d| d.bg(rgb(TAB_ON)).text_color(rgb(0xffffff)));
        div()
            .flex()
            .items_center()
            .child(on(icon_button("set-in", icon("arrow-left-to-line"), self.t(Key::TrSetIn)), trimmed).on_click(cx.listener(|this, _, _, cx| this.set_in(cx))))
            .child(on(icon_button("set-out", icon("arrow-right-to-line"), self.t(Key::TrSetOut)), trimmed).on_click(cx.listener(|this, _, _, cx| this.set_out(cx))))
            .when(trimmed, |d| d.child(icon_button("clear-trim", icon("x"), self.t(Key::TrClearTrim)).on_click(cx.listener(|this, _, _, cx| this.clear_trim(cx)))))
            .child(icon_button("still", icon("camera"), self.t(Key::TrStill)).on_click(cx.listener(|this, _, _, cx| this.save_still(cx))))
            .child(on(icon_button("crop", icon("crop"), self.t(Key::TrCrop)), self.cropping || self.is_cropped()).on_click(cx.listener(|this, _, _, cx| this.toggle_crop(cx))))
    }
}
