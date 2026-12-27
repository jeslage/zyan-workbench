//! The timeline under the preview: a strip of thumbnails with the playhead as a line over it, and the trim handles
//! at its two ends, pulled in the way the crop window's edges are.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use zyan_engine::edit::MIN_TRIM;
use zyan_engine::decoder::Decoder;

use super::{bgra_image, Zyan};
use crate::theme::*;

/// Thumbnails along the strip. The strip stretches them to its width, so this only sets how fine the picture is.
const TILES: usize = 14;
/// Decoders working on the tiles at once.
const LANES: usize = 4;
/// Tiles are decoded this tall (about twice what they are shown at, for sharp screens).
const TILE_HEIGHT: u32 = 96;
const STRIP_HEIGHT: f32 = 46.0;
const HANDLE: f32 = 12.0;

/// What a drag on the timeline is moving. The pixels are how far the pointer was from the edge it took hold of.
#[derive(Clone, Copy)]
pub(super) enum TimelineDrag {
    Scrub,
    TrimIn(Pixels),
    TrimOut(Pixels),
}

impl Zyan {
    /// Decodes the thumbnails of the open video one after another, in the background, so the strip fills in as they arrive.
    pub(super) fn load_strip(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for old in self.strip.drain(..).flatten() {
            let _ = window.drop_image(old);
        }
        self.strip = vec![None; TILES];
        self.strip_gen += 1;
        let generation = self.strip_gen;
        let Some((path, duration)) = self.source.as_ref().map(|s| (s.path.to_string_lossy().into_owned(), s.duration)) else { return };
        cx.spawn_in(window, async move |this, cx| {
            // a few decoders share the tiles (every other one, and so on) and hand each over as it is done; a keyframe of a
            // heavy clip can take half a second, so one decoder alone would leave the strip empty for seconds
            let (tx, rx) = async_channel::unbounded();
            for lane in 0..LANES {
                let (tx, path) = (tx.clone(), path.clone());
                cx.background_executor()
                    .spawn(async move {
                        let Ok(mut decoder) = Decoder::open_single_thread(&path, TILE_HEIGHT) else { return };
                        for i in (lane..TILES).step_by(LANES) {
                            let time = (i as f64 + 0.5) / TILES as f64 * duration;
                            let frame = decoder.keyframe_at(time).ok().flatten().map(|f| (f.rgba, decoder.width, decoder.height));
                            if tx.send((i, frame)).await.is_err() {
                                break;
                            }
                        }
                    })
                    .detach();
            }
            drop(tx);
            while let Ok((i, frame)) = rx.recv().await {
                let alive = this.update(cx, |this, cx| {
                    if this.strip_gen != generation {
                        return false;
                    }
                    if let Some((rgba, w, h)) = frame {
                        this.strip[i] = Some(bgra_image(rgba, w, h));
                        cx.notify();
                    }
                    true
                });
                if !alive.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    /// Moves what the drag holds to the pointer: the playhead, or one end of the trim.
    pub(super) fn drag_timeline(&mut self, pointer: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = self.timeline_drag else { return };
        let bounds = self.timeline_bounds.get();
        let duration = self.duration();
        let Some(fps) = self.source.as_ref().map(|s| s.fps.max(1.0)) else { return };
        if bounds.size.width <= px(0.) || duration <= 0.0 {
            return;
        }
        let at = |grab: Pixels| (((pointer.x - grab - bounds.origin.x) / bounds.size.width) as f64).clamp(0.0, 1.0) * duration;
        let (start, end) = self.edit.range(duration);
        let seek_to = match drag {
            TimelineDrag::Scrub => at(px(0.)),
            TimelineDrag::TrimIn(grab) => {
                let start = at(grab).min(end - MIN_TRIM).max(0.0);
                self.set_trim_live(start, end, duration);
                start
            }
            TimelineDrag::TrimOut(grab) => {
                let end = at(grab).max(start + MIN_TRIM).min(duration);
                self.set_trim_live(start, end, duration);
                // the end is exclusive, so show the last frame that is kept
                (end - 1.0 / fps).max(start)
            }
        };
        self.time = seek_to;
        self.player.send(crate::player::Command::Seek(seek_to));
        cx.notify();
    }

    fn set_trim_live(&mut self, start: f64, end: f64, duration: f64) {
        self.checkpoint(true);
        self.edit.trim = (start > 0.0 || end < duration).then_some((start, end));
        self.push_edit();
    }

    pub(super) fn timeline(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let duration = self.duration().max(0.001);
        let (start, end) = self.edit.range(duration);
        let (f_start, f_end, f_now) = ((start / duration) as f32, (end / duration) as f32, (self.time / duration).clamp(0.0, 1.0) as f32);
        let trimmed = self.edit.trim.is_some();
        let bounds = self.timeline_bounds.clone();
        let dim = || div().absolute().top_0().bottom_0().bg(rgba(0x000000b8));
        let tiles = div().absolute().size_full().flex().children(self.strip.iter().map(|tile| {
            div().flex_1().min_w_0().h_full().overflow_hidden().when_some(tile.clone(), |d, image| d.child(img(image).size_full().object_fit(ObjectFit::Cover)))
        }));
        let handle = |id: &'static str, left_edge: bool| {
            let d = div()
                .id(id)
                .absolute()
                .top_0()
                .bottom_0()
                .w(px(HANDLE))
                .cursor_ew_resize()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(ACCENT))
                .child(div().w(px(2.)).h(px(16.)).rounded_full().bg(rgb(0x0a0a0a)));
            // the handle sits outside the kept stretch, against its edge, so the playhead can reach the very ends of it
            let d = if left_edge { d.left(relative(f_start)).ml(px(-HANDLE)).rounded_l(px(R_SM)) } else { d.left(relative(f_end)).rounded_r(px(R_SM)) };
            let bounds = bounds.clone();
            d.on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                // the strip underneath would take this as a scrub
                cx.stop_propagation();
                // trimming is done on a still frame
                this.player.send(crate::player::Command::Pause);
                let b = bounds.get();
                let edge = b.origin.x + b.size.width * if left_edge { f_start } else { f_end };
                let grab = e.position.x - edge;
                this.timeline_drag = Some(if left_edge { TimelineDrag::TrimIn(grab) } else { TimelineDrag::TrimOut(grab) });
            }))
        };
        // the outer box leaves room at both ends for the handles when nothing is trimmed; the track is what the times map onto
        div().w_full().h(px(STRIP_HEIGHT)).flex_none().px(px(HANDLE)).child(div()
            .id("timeline")
            .relative()
            .size_full()
            .cursor_pointer()
            .child(
                div()
                    .absolute()
                    .size_full()
                    .rounded(px(R_SM))
                    .overflow_hidden()
                    .bg(rgb(FIELD))
                    .child(tiles)
                    .child(dim().left_0().w(relative(f_start)))
                    .child(dim().right_0().w(relative(1.0 - f_end)))
                    // the kept stretch is framed along the top and bottom between the handles
                    .when(trimmed, |d| d.child(div().absolute().top_0().h(px(2.)).left(relative(f_start)).w(relative(f_end - f_start)).bg(rgb(ACCENT))).child(div().absolute().bottom_0().h(px(2.)).left(relative(f_start)).w(relative(f_end - f_start)).bg(rgb(ACCENT)))),
            )
            .child(handle("trim-in", true))
            .child(handle("trim-out", false))
            // the playhead reaches a little past the strip so it can be seen against the thumbnails
            .child(div().absolute().top(px(-4.)).bottom(px(-4.)).left(relative(f_now)).ml(px(-1.)).w(px(2.)).rounded_full().bg(rgb(0xffffff)))
            .child(canvas(move |b, _, _| bounds.set(b), |_, _, _, _| {}).absolute().size_full())
            .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, _, cx| {
                this.timeline_drag = Some(TimelineDrag::Scrub);
                this.drag_timeline(e.position, cx);
            })))
    }
}
