//! Trim and crop: the in/out points on the seek bar, and the crop mode where the window to keep is dragged over the whole frame.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use zyan_engine::edit::{Crop, Format, MAX_ZOOM, MIN_TRIM};

use super::controls::icon_button;
use super::{Zyan, HANDLE_WIDTH, PANEL_MARGIN, STAGE_PAD, TRANSPORT_HEIGHT};
use crate::i18n::Key;
use crate::icons::icon;
use crate::player::Command;
use crate::theme::*;

/// A drag of the crop window or one of its edges or corners: where the pointer and the crop were when it began.
#[derive(Clone, Copy)]
pub(super) struct CropDrag {
    pointer: Point<Pixels>,
    start: Crop,
    /// -1, 0 or 1 on each axis for the edge or corner being dragged; (0, 0) moves the whole window.
    handle: (i8, i8),
}

impl Zyan {
    /// Tells the player about the current trim and crop, and remembers them for this video.
    pub(super) fn push_edit(&mut self) {
        // the queue keeps each video's edit, so switching videos and the batch use the right one
        if let Some(path) = self.source.as_ref().map(|s| &s.path) {
            if let Some(item) = self.queue.iter_mut().find(|i| &i.path == path) {
                item.edit = self.edit;
            }
        }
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

    fn set_zoom(&mut self, zoom: f64, cx: &mut Context<Self>) {
        self.checkpoint(true);
        self.edit.crop.zoom = zoom.clamp(1.0, MAX_ZOOM);
        self.push_edit();
        cx.notify();
    }

    fn reset_crop(&mut self, cx: &mut Context<Self>) {
        self.checkpoint(false);
        self.edit.crop = Crop::default();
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
        let Some((sw, sh)) = self.source.as_ref().map(|s| (s.width, s.height)) else { return };
        self.checkpoint(true);
        // the pointer's travel as pixels of the frame; the window follows it, or its edge does
        let dx = ((pointer.x - drag.pointer.x) / w) as f64 * sw as f64;
        let dy = ((pointer.y - drag.pointer.y) / h) as f64 * sh as f64;
        self.edit.crop = drag.start.dragged(sw, sh, drag.handle, dx, dy);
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
        // edges (strips) and corners (knobs), centred on the window's border so they sit on the line; later ones on top
        const EDGE: f32 = 14.0;
        const KNOB: f32 = 18.0;
        let handles: Vec<_> = [(0, -1), (0, 1), (-1, 0), (1, 0), (-1, -1), (1, -1), (-1, 1), (1, 1)]
            .into_iter()
            .map(|handle: (i8, i8)| {
                let corner = handle.0 != 0 && handle.1 != 0;
                // along an edge the strip stops where the corner knobs begin
                let bw = if handle.0 == 0 { (kw - px(KNOB)).max(px(0.)) } else if corner { px(KNOB) } else { px(EDGE) };
                let bh = if handle.1 == 0 { (kh - px(KNOB)).max(px(0.)) } else if corner { px(KNOB) } else { px(EDGE) };
                let left = match handle.0 { -1 => x - bw / 2.0, 1 => x + kw - bw / 2.0, _ => x + px(KNOB / 2.0) };
                let top = match handle.1 { -1 => y - bh / 2.0, 1 => y + kh - bh / 2.0, _ => y + px(KNOB / 2.0) };
                let d = div().id(("crop-handle", (handle.0 + 1) as usize * 3 + (handle.1 + 1) as usize)).absolute().left(left).top(top).w(bw).h(bh);
                let d = match handle {
                    (0, _) => d.cursor_ns_resize(),
                    (_, 0) => d.cursor_ew_resize(),
                    (a, b) if a == b => d.cursor_nwse_resize(),
                    _ => d.cursor_nesw_resize(),
                };
                d.when(corner, |d| d.flex().items_center().justify_center().child(div().size(px(9.)).rounded(px(2.)).bg(rgb(0xffffff))))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                        this.crop_drag = Some(CropDrag { pointer: e.position, start: this.edit.crop, handle });
                        cx.stop_propagation();
                    }))
            })
            .collect();
        // the picture and the shading are clipped to rounded corners; the handles sit outside that, half over the border
        let clipped = div()
            .absolute()
            .size_full()
            .rounded(px(R_SM))
            .overflow_hidden()
            .child(img(image.clone()).w(w).h(h))
            .child(dim().top_0().left_0().w(w).h(y))
            .child(dim().top(y + kh).left_0().w(w).h(h - y - kh))
            .child(dim().top(y).left_0().w(x).h(kh))
            .child(dim().top(y).left(x + kw).w(w - x - kw).h(kh))
            .child(div().absolute().top(y).left(x).w(kw).h(kh).border_2().border_color(rgb(0xffffff)));
        div()
            .id("crop-picture")
            .relative()
            .w(w)
            .h(h)
            .cursor_move()
            .child(clipped)
            .children(handles)
            .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, _, _| {
                this.crop_drag = Some(CropDrag { pointer: e.position, start: this.edit.crop, handle: (0, 0) });
            }))
            .on_scroll(cx.listener(|this, e: &ScrollEvent, _, cx| {
                let dy = e.delta.pixel_delta(px(16.)).y / px(1.);
                this.set_zoom(this.edit.crop.zoom * (1.0 + dy as f64 * 0.004), cx);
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
                    .child(button("crop-reset", self.t(Key::CropReset), false).on_click(cx.listener(|this, _, _, cx| this.reset_crop(cx))))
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
