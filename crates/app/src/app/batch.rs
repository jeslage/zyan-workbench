//! Batch export: several videos queued up and exported one after another with the same look, size and quality, each with its own trim and crop.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use zyan_engine::edit::{Crop, Edit};
use zyan_engine::export::{ExportOptions, Status};

use super::controls::icon_button;
use super::{bgra_image, is_video, Tab, Zyan};
use zyan_engine::ffmpeg;
use crate::i18n::{self, Key};
use crate::icons::{icon, icon_sm};
use crate::theme::*;

#[derive(Clone, PartialEq)]
pub(super) enum ItemStatus {
    Waiting,
    Running,
    Done,
    /// The first line of what went wrong.
    Failed(String),
}

/// The small first frame shown in the video list.
pub(super) enum Thumb {
    Pending,
    /// The picture and its size.
    Ready(Arc<RenderImage>, u32, u32),
    /// Could not be decoded; the list shows an empty box.
    Failed,
}

pub(super) struct BatchItem {
    pub path: PathBuf,
    /// This video's own trim and crop.
    pub edit: Edit,
    status: ItemStatus,
    thumb: Thumb,
}

/// How wide the list of videos beside the stage is (it shows once there is more than one video).
pub(super) const SIDEBAR_WIDTH: f32 = 188.0;
/// Decoded at twice the height it is shown at.
const THUMB_DECODE_HEIGHT: u32 = 184;

/// A batch that is under way.
pub(super) struct BatchRun {
    out_dir: PathBuf,
    /// The user cancelled; the running export is being stopped and no further ones start.
    cancelled: bool,
}

/// `<dir>/<stem>-zyan.mp4`, numbered when that name is taken.
fn unique_output(dir: &Path, stem: &str) -> PathBuf {
    let mut candidate = dir.join(format!("{stem}-zyan.mp4"));
    let mut n = 2;
    while candidate.exists() || dir.join(format!("{}.part", candidate.file_name().and_then(|n| n.to_str()).unwrap_or(""))).exists() {
        candidate = dir.join(format!("{stem}-zyan-{n}.mp4"));
        n += 1;
    }
    candidate
}

impl Zyan {
    pub(super) fn batch_running(&self) -> bool {
        self.batch.is_some()
    }

    /// Adds videos to the queue (skipping ones already in it and anything that isn't a video).
    pub(super) fn add_to_queue(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        for path in paths {
            if path.is_file() && is_video(&path) && !self.queue.iter().any(|i| i.path == path) {
                // a new video starts with the current crop format (a batch is usually all reels), centred and unzoomed, untrimmed
                let edit = Edit { crop: Crop { format: self.edit.crop.format, ..Crop::default() }, trim: None };
                self.queue.push(BatchItem { path, edit, status: ItemStatus::Waiting, thumb: Thumb::Pending });
            }
        }
        self.load_queue_thumbs(cx);
        cx.notify();
    }

    pub(super) fn pick_queue_videos(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: None });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await {
                this.update(cx, |this, cx| this.add_to_queue(paths, cx)).ok();
            }
        })
        .detach();
    }

    /// Asks for the output folder, then works through the queue.
    pub(super) fn start_batch(&mut self, cx: &mut Context<Self>) {
        if self.batch.is_some() || !self.queue.iter().any(|i| i.status != ItemStatus::Done) {
            return;
        }
        let picked = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(out_dir) = paths.into_iter().next() else { return };
            this.update(cx, |this, cx| {
                for item in &mut this.queue {
                    if matches!(item.status, ItemStatus::Failed(_)) {
                        item.status = ItemStatus::Waiting;
                    }
                }
                this.batch = Some(BatchRun { out_dir: out_dir.clone(), cancelled: false });
                this.batch_dir = Some(out_dir);
                this.run_next(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Starts the next waiting video, or ends the batch.
    fn run_next(&mut self, cx: &mut Context<Self>) {
        loop {
            let Some(run) = &self.batch else { return };
            let Some(index) = self.queue.iter().position(|i| i.status == ItemStatus::Waiting).filter(|_| !run.cancelled) else {
                self.finish_batch(cx);
                return;
            };
            let out = unique_output(&run.out_dir, &self.queue[index].path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
            let opts = ExportOptions {
                input_path: self.queue[index].path.to_string_lossy().into_owned(),
                output_path: out.to_string_lossy().into_owned(),
                params: self.params.clone(),
                edit: self.queue[index].edit,
                short_side: Some(self.export_height),
                fps: (self.export_fps > 0).then_some(self.export_fps as f64),
                quality: self.export_quality,
                encoder: self.export_encoder,
            };
            match self.exports.start(opts) {
                Ok(state) => {
                    self.queue[index].status = ItemStatus::Running;
                    self.export = state;
                    self.export_started = Some(std::time::Instant::now());
                    self.watch_export(cx);
                    cx.notify();
                    return;
                }
                Err(e) => self.queue[index].status = ItemStatus::Failed(e.lines().next().unwrap_or("").to_string()),
            }
        }
    }

    /// Called when an export stops running: records how the queued video went and moves on.
    pub(super) fn on_export_finished(&mut self, cx: &mut Context<Self>) {
        let Some(run) = &self.batch else { return };
        let cancelled = run.cancelled;
        if let Some(item) = self.queue.iter_mut().find(|i| i.status == ItemStatus::Running) {
            item.status = match self.export.status {
                Status::Done => ItemStatus::Done,
                Status::Error => ItemStatus::Failed(self.export.error.as_deref().unwrap_or("").lines().next().unwrap_or("").to_string()),
                // cancelled: it goes back to waiting, for the next run
                _ => ItemStatus::Waiting,
            };
        }
        if cancelled {
            self.finish_batch(cx);
        } else {
            self.run_next(cx);
        }
    }

    fn finish_batch(&mut self, cx: &mut Context<Self>) {
        let cancelled = self.batch.take().is_some_and(|b| b.cancelled);
        if !cancelled {
            let ok = self.queue.iter().filter(|i| i.status == ItemStatus::Done).count();
            let failed = self.queue.iter().filter(|i| matches!(i.status, ItemStatus::Failed(_))).count();
            let message = if failed == 0 {
                i18n::fill(self.t(Key::QueueDone), &[("ok", &ok.to_string())])
            } else {
                i18n::fill(self.t(Key::QueueDoneFailed), &[("ok", &ok.to_string()), ("failed", &failed.to_string())])
            };
            self.flash(&message, cx);
        }
        cx.notify();
    }

    /// Stops the running export, and the batch with it (finished files stay).
    pub(super) fn cancel_export(&mut self, cx: &mut Context<Self>) {
        if let Some(run) = &mut self.batch {
            run.cancelled = true;
        }
        self.exports.cancel();
        self.export = self.exports.state();
        cx.notify();
    }

    fn status_icon(&self, status: &ItemStatus) -> impl IntoElement {
        match status {
            ItemStatus::Waiting => div().text_color(rgb(FAINT)).child(icon_sm("circle")),
            ItemStatus::Running => div().text_color(rgb(ACCENT)).child(icon_sm("loader-circle")),
            ItemStatus::Done => div().text_color(rgb(ACCENT)).child(icon_sm("circle-check")),
            ItemStatus::Failed(_) => div().text_color(rgb(DANGER)).child(icon_sm("circle-alert")),
        }
    }

    /// The batch section of the Export tab.
    pub(super) fn queue_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let running = self.batch_running();
        let done = self.queue.iter().filter(|i| i.status == ItemStatus::Done).count();
        let pending = self.queue.iter().any(|i| i.status != ItemStatus::Done);
        let rows = self.queue.iter().enumerate().map(|(i, item)| {
            let name = item.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(self.status_icon(&item.status))
                        .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().text_sm().text_color(rgb(if item.status == ItemStatus::Waiting { MUTED } else { LABEL })).child(name))
                        .when(item.status != ItemStatus::Running, |d| {
                            d.child(icon_button(("queue-remove", i), icon_sm("x"), self.t(Key::QueueRemove)).w(px(22.)).h(px(22.)).on_click(cx.listener(move |this, _, window, cx| this.remove_from_queue(i, window, cx))))
                        }),
                )
                .when_some(match &item.status { ItemStatus::Failed(e) if !e.is_empty() => Some(e.clone()), _ => None }, |d, e| d.child(div().pl(px(22.)).text_xs().text_color(rgb(DANGER)).child(e)))
        });
        let button = |id: &'static str, label: &'static str, primary: bool, enabled: bool| {
            div()
                .id(id)
                .px_3()
                .py(px(6.))
                .rounded(px(R_MD))
                .text_sm()
                .bg(rgb(if primary && enabled { ACCENT } else { FIELD }))
                .text_color(rgb(if primary && enabled { 0x0a0a0a } else if enabled { TEXT_SOFT } else { FAINT }))
                .when(enabled, |d| d.cursor_pointer().active(|s| s.opacity(0.8)).hover(|s| s.bg(rgb(if primary { ACCENT } else { HOVER }))))
                .child(label)
        };
        div()
            .mt_4()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_xs().text_color(rgb(MUTED)).child(self.t(Key::QueueTitle).to_uppercase()))
            .when(self.queue.is_empty(), |d| d.child(div().text_xs().text_color(rgb(FAINT)).child(self.t(Key::QueueHint))))
            .when(!self.queue.is_empty(), |d| {
                d.child(div().p_3().rounded(px(R_MD + 2.)).bg(rgb(FIELD)).flex().flex_col().gap(px(6.)).children(rows))
            })
            .when(running, |d| d.child(div().text_xs().text_color(rgb(MUTED)).child(i18n::fill(self.t(Key::QueueProgress), &[("done", &done.to_string()), ("total", &self.queue.len().to_string())]))))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(button("queue-add", self.t(Key::QueueAdd), false, !running).on_click(cx.listener(|this, _, _, cx| {
                        if this.batch.is_none() {
                            this.pick_queue_videos(cx);
                        }
                    })))
                    .child(button("queue-export", self.t(Key::QueueExport), true, !running && pending).on_click(cx.listener(|this, _, _, cx| this.start_batch(cx))))
                    .when(!self.queue.is_empty() && !running, |d| {
                        d.child(button("queue-clear", self.t(Key::RecentClear), false, true).on_click(cx.listener(|this, _, window, cx| {
                            for item in this.queue.drain(..) {
                                if let Thumb::Ready(image, ..) = item.thumb {
                                    let _ = window.drop_image(image);
                                }
                            }
                            cx.notify();
                        })))
                    })
                    .when(!running && self.batch_dir.is_some() && done > 0, |d| {
                        let dir = self.batch_dir.clone().unwrap_or_default();
                        d.child(icon_button("queue-reveal", icon("folder-open"), self.t(Key::ExportShowInFinder)).on_click(cx.listener(move |_, _, _, cx| cx.reveal_path(&dir))))
                    }),
            )
    }

    /// Takes a video out of the list (the one open in the preview stays open).
    fn remove_from_queue(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.batch.is_none() && index < self.queue.len() {
            if let Thumb::Ready(image, ..) = self.queue.remove(index).thumb {
                let _ = window.drop_image(image);
            }
            cx.notify();
        }
    }

    /// Decodes the first frame of each queued video, one after another, for the list beside the stage.
    fn load_queue_thumbs(&mut self, cx: &mut Context<Self>) {
        if self.thumbs_busy {
            return;
        }
        self.thumbs_busy = true;
        cx.spawn(async move |this, cx| loop {
            let next = this.update(cx, |this, _| this.queue.iter().find(|i| matches!(i.thumb, Thumb::Pending)).map(|i| i.path.clone())).ok().flatten();
            let Some(path) = next else {
                this.update(cx, |this, _| this.thumbs_busy = false).ok();
                break;
            };
            let input = path.to_string_lossy().into_owned();
            let frame = cx.background_executor().spawn(async move { ffmpeg::frame_at(&input, 0.0, THUMB_DECODE_HEIGHT).ok() }).await;
            let updated = this.update(cx, |this, cx| {
                if let Some(item) = this.queue.iter_mut().find(|i| i.path == path) {
                    item.thumb = match frame {
                        Some(f) => Thumb::Ready(bgra_image(f.rgba, f.width, f.height), f.width, f.height),
                        None => Thumb::Failed,
                    };
                }
                cx.notify();
            });
            if updated.is_err() {
                break;
            }
        })
        .detach();
    }

    /// Whether the list of videos is showing: only when there is more than one to choose from.
    pub(super) fn has_sidebar(&self) -> bool {
        self.queue.len() > 1 && self.source.is_some()
    }

    /// The list of queued videos beside the stage; clicking one opens it in the preview.
    pub(super) fn video_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.source.as_ref().map(|s| s.path.clone());
        let cards = self.queue.iter().enumerate().map(|(i, item)| {
            let active = open.as_ref() == Some(&item.path);
            let name = item.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let target = item.path.clone();
            let badge = match &item.status {
                ItemStatus::Waiting => None,
                other => Some(self.status_icon(other)),
            };
            div()
                .id(("video", i))
                .flex()
                .flex_col()
                .gap(px(5.))
                .p(px(5.))
                .rounded(px(R_MD))
                .border_1()
                .border_color(rgb(if active { ACCENT } else { PANEL }))
                .bg(rgb(if active { TAB_ON } else { PANEL }))
                .cursor_pointer()
                .active(|s| s.opacity(0.85))
                .hover(|s| s.bg(rgb(TAB_ON)))
                .group(SharedString::from(format!("video-{i}")))
                .child(
                    div()
                        .relative()
                        .w_full()
                        .h(px((SIDEBAR_WIDTH - 24.0 - 12.0) * 9.0 / 16.0))
                        .rounded(px(R_SM))
                        .overflow_hidden()
                        .bg(rgb(FIELD))
                        .flex()
                        .items_center()
                        .justify_center()
                        .when_some(match &item.thumb { Thumb::Ready(image, w, h) => Some((image.clone(), *w, *h)), _ => None }, |d, (image, w, h)| {
                            // the part of the frame this video's crop keeps, fitted by hand: shown whole, letterboxed
                            let (box_w, box_h) = (SIDEBAR_WIDTH - 24.0 - 12.0, (SIDEBAR_WIDTH - 24.0 - 12.0) * 9.0 / 16.0);
                            let r = item.edit.crop.rect(w, h);
                            let scale = (box_w / r.w as f32).min(box_h / r.h as f32);
                            d.child(
                                div()
                                    .relative()
                                    .w(px(r.w as f32 * scale))
                                    .h(px(r.h as f32 * scale))
                                    .overflow_hidden()
                                    .child(div().absolute().left(px(-(r.x as f32) * scale)).top(px(-(r.y as f32) * scale)).child(img(image).w(px(w as f32 * scale)).h(px(h as f32 * scale)))),
                            )
                        })
                        .when_some(badge, |d, badge| d.child(div().absolute().bottom(px(4.)).right(px(4.)).p(px(3.)).rounded_full().bg(rgba(0x000000b0)).child(badge)))
                        .when(!self.batch_running(), |d| {
                            d.child(
                                div()
                                    .id(("video-tools", i))
                                    .absolute()
                                    .top(px(4.))
                                    .right(px(4.))
                                    .rounded(px(R_SM))
                                    .bg(rgba(0x000000d0))
                                    .occlude()
                                    .opacity(0.)
                                    .group_hover(SharedString::from(format!("video-{i}")), |s| s.opacity(1.))
                                    .hover(|s| s.opacity(1.))
                                    .child(icon_button(("video-remove", i), icon_sm("x"), self.t(Key::QueueRemove)).w(px(22.)).h(px(22.)).on_click(cx.listener(move |this, _, window, cx| this.remove_from_queue(i, window, cx)))),
                            )
                        }),
                )
                .child(div().w_full().overflow_hidden().whitespace_nowrap().text_ellipsis().text_xs().text_color(rgb(if active { TEXT } else { MUTED })).child(name))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.source.as_ref().map(|s| &s.path) != Some(&target) {
                        this.load(target.clone(), cx);
                    }
                }))
        });
        div()
            .w(px(SIDEBAR_WIDTH))
            .flex_none()
            .mt(px(44.))
            .mb(px(12.))
            .ml(px(12.))
            .flex()
            .flex_col()
            .rounded(px(R_LG))
            .border_1()
            .border_color(rgb(LINE))
            .bg(rgb(PANEL))
            .overflow_hidden()
            .child(div().px(px(12.)).pt(px(12.)).pb(px(6.)).text_xs().text_color(rgb(MUTED)).child(format!("{} · {}", self.t(Key::VideosTitle).to_uppercase(), self.queue.len())))
            .child(div().id("video-list").flex_1().min_h_0().overflow_y_scroll().px(px(6.)).pb(px(8.)).flex().flex_col().gap(px(2.)).children(cards))
    }

    /// Opens the dropped or picked videos: the first in the preview. Every video that gets opened joins the list (see `Loaded`),
    /// so opening one after another builds it up; several at once are added together.
    pub(super) fn open_videos(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let videos: Vec<PathBuf> = paths.into_iter().filter(|p| is_video(p)).collect();
        let Some(first) = videos.first().cloned() else { return };
        if videos.len() > 1 {
            self.add_to_queue(videos, cx);
            self.tab = Tab::Export;
        }
        self.load(first, cx);
    }
}
