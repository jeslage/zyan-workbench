//! The Presets tab: the user's saved looks (stored in `presets.json`, same format as the earlier versions) and the built-in ones, each with a thumbnail rendered from the loaded video.

use std::sync::Arc;

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::WindowExt as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde::{Deserialize, Serialize};
use zyan_engine::render::Params;
use zyan_engine::storage::{self, Store};
use zyan_engine::styles;

use super::controls::icon_button;
use super::{Tab, Zyan};
use crate::i18n::{self, Key};
use crate::icons::icon;
use crate::theme::*;
use crate::tooltip::text_tip;

pub(super) const THUMB_HEIGHT: u32 = 80;
/// Shown at half the decoded height so it stays sharp on retina screens.
const THUMB_SHOWN: f32 = 40.0;

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Saved {
    name: String,
    params: Params,
}

pub(super) fn load_saved() -> Vec<Saved> {
    storage::read(Store::Presets).and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

pub(super) fn input(window: &mut Window, cx: &mut Context<Zyan>, placeholder: &'static str) -> Entity<InputState> {
    cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
}

/// GPUI wants BGRA.
pub(crate) fn bgra_image(mut px: Vec<u8>, width: u32, height: u32) -> Arc<RenderImage> {
    for p in px.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
    }
    let buf = image::RgbaImage::from_raw(width, height, px).expect("frame size");
    Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(buf)]))
}

fn same(a: &Params, b: &Params) -> bool {
    serde_json::to_value(a).ok() == serde_json::to_value(b).ok()
}

impl Zyan {
    fn persist_saved(&mut self, cx: &mut Context<Self>) {
        let ok = serde_json::to_string_pretty(&self.saved).is_ok_and(|json| storage::write(Store::Presets, &json));
        if !ok {
            self.flash(self.t(Key::PresetsSessionOnly), cx);
        }
        self.thumbs_dirty = true;
    }

    fn name_taken(&self, name: &str, except: Option<&str>) -> bool {
        self.saved.iter().any(|p| Some(p.name.as_str()) != except && p.name.to_lowercase() == name.to_lowercase())
    }

    /// Saves the current look under the typed name, replacing a preset with the same name.
    fn save_preset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name_input.read(cx).value().trim().to_string();
        if name.is_empty() {
            return;
        }
        let existed = self.name_taken(&name, None);
        self.saved.retain(|p| p.name.to_lowercase() != name.to_lowercase());
        self.saved.push(Saved { name, params: self.params.clone() });
        self.persist_saved(cx);
        self.name_input.update(cx, |s, cx| s.set_value("", window, cx));
        self.flash(self.t(if existed { Key::PresetsUpdated } else { Key::PresetsSaved }), cx);
    }

    fn overwrite_preset(&mut self, name: &str, cx: &mut Context<Self>) {
        let params = self.params.clone();
        if let Some(p) = self.saved.iter_mut().find(|p| p.name == name) {
            p.params = params;
        }
        self.persist_saved(cx);
        self.flash(self.t(Key::PresetsUpdated), cx);
        cx.notify();
    }

    fn start_rename(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.renaming = Some(name.to_string());
        self.rename_input.update(cx, |s, cx| {
            s.set_value(name.to_string(), window, cx);
            s.focus(window, cx);
        });
        cx.notify();
    }

    pub(super) fn commit_rename(&mut self, cx: &mut Context<Self>) {
        let Some(old) = self.renaming.take() else { return };
        let to = self.rename_input.read(cx).value().trim().to_string();
        if !to.is_empty() && to != old {
            if self.name_taken(&to, Some(&old)) {
                self.flash(self.t(Key::PresetsNameUsed), cx);
            } else if let Some(p) = self.saved.iter_mut().find(|p| p.name == old) {
                p.name = to;
                self.persist_saved(cx);
            }
        }
        cx.notify();
    }

    fn confirm_delete(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity();
        let lang = self.lang;
        window.open_dialog(cx, move |dialog, _, _| {
            let this = this.clone();
            let target = name.clone();
            let button = |id: &'static str, label: &'static str, primary: bool| {
                div()
                    .id(id)
                    .px_3()
                    .py(px(6.))
                    .rounded(px(R_MD))
                    .text_sm()
                    .cursor_pointer().active(|s| s.opacity(0.8))
                    .bg(rgb(if primary { DANGER_FILL } else { FIELD }))
                    .text_color(rgb(if primary { 0xffffff } else { TEXT_SOFT }))
                    .child(label)
            };
            let footer = div()
                .flex()
                .justify_end()
                .gap_2()
                .child(button("cancel-delete", Key::ExportCancel.text(lang), false).on_click(|_, window, cx| window.close_dialog(cx)))
                .child(button("confirm-delete", Key::PresetsDelete.text(lang), true).on_click(move |_, window, cx| {
                    this.update(cx, |this, cx| {
                        this.saved.retain(|p| p.name != target);
                        this.persist_saved(cx);
                        cx.notify();
                    });
                    window.close_dialog(cx);
                }));
            dialog
                .title(Key::PresetsDelete.text(lang))
                .child(i18n::fill(Key::PresetsDeleteConfirm.text(lang), &[("name", &name)]))
                .footer(footer)
        });
    }

    /// Re-renders the thumbnails when the video or the list changed; only while the tab is open.
    pub(super) fn update_thumbs(&mut self, window: &mut Window) {
        if !self.thumbs_dirty || self.tab != Tab::Presets {
            return;
        }
        let (Some(frame), Some(renderer)) = (&self.thumb_source, &mut self.renderer) else { return };
        self.thumbs_dirty = false;
        for (_, old) in self.thumbs.drain() {
            let _ = window.drop_image(old);
        }
        let built_in: Vec<_> = styles::STYLES.iter().flat_map(|s| styles::presets(*s)).map(|(n, p)| (format!("b:{n}"), p)).collect();
        let entries = self.saved.iter().map(|p| (format!("c:{}", p.name), &p.params)).chain(built_in.iter().map(|(id, p)| (id.clone(), p)));
        for (id, params) in entries {
            renderer.reset_history();
            let px = renderer.render(&frame.rgba, frame.width, frame.height, params, 0.0, 0.0);
            self.thumbs.insert(id, bgra_image(px, frame.width, frame.height));
        }
    }

    fn preset_row(&self, id: String, key: usize, label: String, params: &Params, cx: &mut Context<Self>) -> Stateful<Div> {
        let thumb = self.thumb_source.as_ref().map(|f| f.width as f32 / f.height as f32).unwrap_or(16.0 / 9.0);
        let tag = match params.style {
            zyan_engine::render::Style::Blob => Key::StyleBlob,
            zyan_engine::render::Style::Trails => Key::StyleTrails,
        };
        let load = params.clone();
        div()
            .id(("preset", key))
            .flex()
            .items_center()
            .gap_2()
            .p(px(6.))
            .rounded(px(R_MD))
            .bg(rgb(if same(params, &self.params) { TAB_ON } else { FIELD }))
            .child(
                div()
                    .id(("load", key))
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_2()
                    .cursor_pointer().active(|s| s.opacity(0.8))
                    .child(
                        div()
                            .w(px(THUMB_SHOWN * thumb.clamp(0.6, 1.8)))
                            .h(px(THUMB_SHOWN))
                            .flex_none()
                            .rounded(px(R_SM - 1.))
                            .overflow_hidden()
                            .bg(rgb(BG))
                            .when_some(self.thumbs.get(&id).cloned(), |d, image| d.child(img(image).size_full().object_fit(ObjectFit::Cover))),
                    )
                    .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().text_sm().text_color(rgb(LABEL)).child(label))
                    .tooltip({
                        let text = self.t(Key::PresetsLoad);
                        text_tip(text)
                    })
                    .on_click(cx.listener(move |this, _, window, cx| this.apply(load.clone(), window, cx))),
            )
            .child(div().text_xs().text_color(rgb(FAINT)).child(self.t(tag)))
    }

    pub(super) fn presets_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let name = self.name_input.read(cx).value();
        let overwrite = !name.trim().is_empty() && self.name_taken(name.trim(), None);
        let can_save = !name.trim().is_empty();
        let heading = |key: Key| div().text_xs().text_color(rgb(MUTED)).pt_4().pb_1().child(self.t(key).to_uppercase());

        let mine: Vec<_> = self.saved.iter().enumerate().map(|(i, p)| {
            let mut row = self.preset_row(format!("c:{}", p.name), i, p.name.clone(), &p.params, cx);
            let (overwrite_name, rename_name, delete_name) = (p.name.clone(), p.name.clone(), p.name.clone());
            let editing = self.renaming.as_deref() == Some(p.name.as_str());
            if editing {
                row = row.child(div().flex_1().child(Input::new(&self.rename_input)));
            }
            row.child(
                div()
                    .flex()
                    .child(icon_button(("overwrite", i), icon("arrow-down-to-line"), self.t(Key::PresetsOverwrite)).on_click(cx.listener(move |this, _, _, cx| this.overwrite_preset(&overwrite_name, cx))))
                    .child(icon_button(("rename", i), icon("pencil"), self.t(Key::PresetsRename)).on_click(cx.listener(move |this, _, window, cx| this.start_rename(&rename_name, window, cx))))
                    .child(icon_button(("delete", i), icon("trash"), self.t(Key::PresetsDelete)).on_click(cx.listener(move |this, _, window, cx| this.confirm_delete(delete_name.clone(), window, cx)))),
            )
        }).collect();
        let built_in: Vec<_> = styles::STYLES.iter().flat_map(|s| styles::presets(*s)).enumerate().map(|(i, (n, p))| self.preset_row(format!("b:{n}"), 1000 + i, self.t(i18n::preset(n)).to_string(), &p, cx)).collect();

        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .gap_2()
                    .pt_3()
                    .child(div().flex_1().child(Input::new(&self.name_input)))
                    .child(
                        div()
                            .id("save")
                            .px_3()
                            .flex()
                            .items_center()
                            .rounded(px(R_MD))
                            .text_sm()
                            .bg(rgb(if can_save { ACCENT } else { FIELD }))
                            .text_color(rgb(if can_save { 0x0a0a0a } else { FAINT }))
                            .when(can_save, |d| d.cursor_pointer().active(|s| s.opacity(0.8)).on_click(cx.listener(|this, _, window, cx| this.save_preset(window, cx))))
                            .child(self.t(if overwrite { Key::PresetsUpdate } else { Key::PresetsSave })),
                    ),
            )
            .child(heading(Key::PresetsMine))
            .when(self.saved.is_empty(), |d| d.child(div().text_xs().text_color(rgb(FAINT)).child(self.t(Key::PresetsEmpty))))
            .children(mine)
            .child(heading(Key::PresetsBuiltInTitle))
            .children(built_in)
    }

    pub(super) fn wire_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.subscribe_in(&self.name_input.clone(), window, |this: &mut Self, _, ev: &InputEvent, window, cx| match ev {
            InputEvent::PressEnter { .. } => this.save_preset(window, cx),
            _ => cx.notify(),
        })
        .detach();
        cx.subscribe_in(&self.rename_input.clone(), window, |this: &mut Self, _, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                this.commit_rename(cx);
            }
        })
        .detach();
        cx.subscribe_in(&self.value_input.clone(), window, |this: &mut Self, _, ev: &InputEvent, window, cx| {
            if matches!(ev, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                this.commit_value(window, cx);
            }
        })
        .detach();
    }
}
