//! The Presets tab: the user's saved looks (stored in `presets.json`, same format as the earlier versions) and the built-in ones, each with a thumbnail rendered from the loaded video.

use std::sync::Arc;

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::WindowExt as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde::{Deserialize, Serialize};
use zyan_engine::render::Params;
use std::path::PathBuf;

use zyan_engine::presetfile;
use zyan_engine::storage::{self, Store};
use zyan_engine::styles;

use super::controls::icon_button;
use super::{Tab, Zyan};
use crate::i18n::{self, Key};
use crate::icons::{icon, icon_sm};
use crate::theme::*;
use crate::tooltip::text_tip;

/// Decoded at twice the shown height so thumbnails stay sharp on retina screens.
pub(super) const THUMB_HEIGHT: u32 = 164;
/// Two cards fit side by side in the panel.
const CARD_WIDTH: f32 = 144.0;
const CARD_GAP: f32 = 8.0;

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

    /// Asks where to put a preset file, then writes it.
    fn export_preset_file(&mut self, name: String, params: Params, cx: &mut Context<Self>) {
        let dir = std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Downloads")).filter(|d| d.is_dir()).or_else(|| std::env::var_os("HOME").map(PathBuf::from)).unwrap_or_default();
        let file_name: String = name.chars().map(|c| if matches!(c, '/' | ':' | '\\') { '-' } else { c }).collect();
        let picked = cx.prompt_for_new_path(&dir, Some(&format!("{file_name}.{}", presetfile::EXTENSION)));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(mut out))) = picked.await else { return };
            out.set_extension(presetfile::EXTENSION);
            let written = presetfile::to_text(&name, &params).and_then(|text| std::fs::write(&out, text).map_err(|e| e.to_string()));
            this.update(cx, |this, cx| {
                let message = match written {
                    Ok(()) => i18n::fill(this.t(Key::ExportSaved), &[("file", out.file_name().and_then(|n| n.to_str()).unwrap_or(""))]),
                    Err(e) => i18n::fill(this.t(Key::ExportToast), &[("error", &e)]),
                };
                this.flash(&message, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Adds the presets found in the given files (from the file picker or a drop), renaming any that collide with an existing name.
    pub(super) fn import_preset_files(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let mut added = 0;
        for path in paths {
            let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            // a preset file is tiny; anything big is not one
            let text = std::fs::metadata(&path).ok().filter(|m| m.len() < 2_000_000).and_then(|_| std::fs::read_to_string(&path).ok());
            let Some(Ok(presets)) = text.map(|t| presetfile::parse(&t, &stem)) else { continue };
            for (name, params) in presets {
                let mut unique = name.clone();
                let mut n = 2;
                while self.name_taken(&unique, None) {
                    unique = format!("{name} {n}");
                    n += 1;
                }
                self.saved.push(Saved { name: unique, params });
                added += 1;
            }
        }
        if added > 0 {
            self.persist_saved(cx);
            self.flash(&i18n::fill(self.t(Key::PresetsImported), &[("n", &added.to_string())]), cx);
        } else {
            self.flash(self.t(Key::PresetsImportFailed), cx);
        }
        cx.notify();
    }

    pub(super) fn pick_preset_files(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: None });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await {
                this.update(cx, |this, cx| this.import_preset_files(paths, cx)).ok();
            }
        })
        .detach();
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

    /// One preset as a thumbnail with its name underneath. Saved presets show share, rename and delete over the thumbnail while hovered.
    fn preset_card(&self, id: String, key: usize, label: String, params: &Params, saved_name: Option<&str>, cx: &mut Context<Self>) -> Div {
        let tag = match params.style {
            zyan_engine::render::Style::Blob => Key::StyleBlob,
            zyan_engine::render::Style::Trails => Key::StyleTrails,
        };
        let load = params.clone();
        let active = same(params, &self.params);
        let group = SharedString::from(format!("card-{key}"));
        let renaming = saved_name.is_some() && self.renaming.as_deref() == saved_name;
        let thumb = div()
            .id(("load", key))
            .relative()
            .w(px(CARD_WIDTH))
            .h(px(CARD_WIDTH * 9.0 / 16.0))
            .rounded(px(R_MD))
            .overflow_hidden()
            .border_2()
            .border_color(rgb(if active { ACCENT } else { LINE }))
            .bg(rgb(FIELD))
            .cursor_pointer()
            .active(|s| s.opacity(0.85))
            .when_some(self.thumbs.get(&id).cloned(), |d, image| d.child(img(image).size_full().object_fit(ObjectFit::Cover)))
            .child(div().absolute().left(px(5.)).bottom(px(5.)).px(px(6.)).py(px(1.)).rounded_full().bg(rgba(0x000000a0)).text_xs().text_color(rgb(TEXT_SOFT)).child(self.t(tag)))
            .tooltip(text_tip(self.t(Key::PresetsLoad)))
            .on_click(cx.listener(move |this, _, window, cx| this.apply(load.clone(), window, cx)));
        let thumb = match saved_name {
            Some(name) => {
                let (rename_name, delete_name) = (name.to_string(), name.to_string());
                thumb.child(
                    div()
                        .id(("tools", key))
                        .absolute()
                        .top(px(4.))
                        .right(px(4.))
                        .flex()
                        .rounded(px(R_SM))
                        .bg(rgba(0x000000d0))
                        // blocks the thumbnail's click, but that also takes the pointer off the card, so the strip keeps itself visible
                        .occlude()
                        .opacity(0.)
                        .group_hover(group.clone(), |s| s.opacity(1.))
                        .hover(|s| s.opacity(1.))
                        .child(icon_button(("share", key), icon_sm("share"), self.t(Key::PresetsShare)).w(px(24.)).h(px(24.)).on_click(cx.listener({
                            let (name, params) = (name.to_string(), params.clone());
                            move |this, _, _, cx| this.export_preset_file(name.clone(), params.clone(), cx)
                        })))
                        .child(icon_button(("rename", key), icon_sm("pencil"), self.t(Key::PresetsRename)).w(px(24.)).h(px(24.)).on_click(cx.listener(move |this, _, window, cx| this.start_rename(&rename_name, window, cx))))
                        .child(icon_button(("delete", key), icon_sm("trash"), self.t(Key::PresetsDelete)).w(px(24.)).h(px(24.)).on_click(cx.listener(move |this, _, window, cx| this.confirm_delete(delete_name.clone(), window, cx)))),
                )
            }
            None => thumb,
        };
        div()
            .group(group)
            .w(px(CARD_WIDTH))
            .flex()
            .flex_col()
            .gap(px(5.))
            .child(thumb)
            .child(if renaming {
                div().child(Input::new(&self.rename_input)).into_any_element()
            } else {
                div().w_full().overflow_hidden().whitespace_nowrap().text_ellipsis().text_xs().text_color(rgb(LABEL)).child(label).into_any_element()
            })
    }

    pub(super) fn presets_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let name = self.name_input.read(cx).value();
        let overwrite = !name.trim().is_empty() && self.name_taken(name.trim(), None);
        let can_save = !name.trim().is_empty();
        let heading = |key: Key| div().text_xs().text_color(rgb(MUTED)).pt_4().pb_1().child(self.t(key).to_uppercase());

        let mine: Vec<_> = self.saved.iter().enumerate().map(|(i, p)| self.preset_card(format!("c:{}", p.name), i, p.name.clone(), &p.params, Some(&p.name), cx)).collect();
        let built_in: Vec<_> = styles::STYLES.iter().flat_map(|s| styles::presets(*s)).enumerate().map(|(i, (n, p))| self.preset_card(format!("b:{n}"), 1000 + i, self.t(i18n::preset(n)).to_string(), &p, None, cx)).collect();
        let grid = |cards: Vec<Div>| div().flex().flex_wrap().gap(px(CARD_GAP)).children(cards);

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
                    )
                    .child(icon_button("import-preset", icon("folder-open"), self.t(Key::PresetsImport)).on_click(cx.listener(|this, _, _, cx| this.pick_preset_files(cx)))),
            )
            .child(heading(Key::PresetsMine))
            .when(self.saved.is_empty(), |d| d.child(div().text_xs().text_color(rgb(FAINT)).child(self.t(Key::PresetsEmpty))))
            .when(!self.saved.is_empty(), |d| d.child(grid(mine)))
            .child(heading(Key::PresetsBuiltInTitle))
            .child(grid(built_in))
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
