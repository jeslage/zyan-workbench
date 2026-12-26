//! The Controls tab: style switch, tools, collapsible groups of sliders and the duotone colours.

use std::collections::HashSet;
use std::time::Duration;

use gpui_kit::component::color_picker::{ColorPicker, ColorPickerState};
use gpui_kit::component::input::Input;
use gpui_kit::component::slider::Slider;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use zyan_engine::render::{Params, Style};
use zyan_engine::storage::{self, Store};
use zyan_engine::styles::{self, Control, Group};

use super::Zyan;
use crate::settings;
use crate::i18n::{self, Key, Lang};
use crate::theme::*;
use crate::icons::{icon, icon_sm};
use crate::tooltip::{text_tip, Tip};

pub(super) fn hex_to_hsla(hex: &str) -> Hsla {
    rgb(u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0)).into()
}

pub(super) fn hsla_to_hex(color: Hsla) -> String {
    let c: Rgba = color.into();
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", byte(c.r), byte(c.g), byte(c.b))
}

/// The explicit midtone, or the straight blend of the other two colours, which is what an automatic midtone renders as.
pub(super) fn mid_or_auto(p: &Params) -> String {
    if !p.duo_mid.is_empty() {
        return p.duo_mid.clone();
    }
    let channel = |hex: &str, i: usize| u32::from_str_radix(hex.get(1 + i * 2..3 + i * 2).unwrap_or("00"), 16).unwrap_or(0);
    let mix: Vec<String> = (0..3).map(|i| format!("{:02x}", (channel(&p.duo_dark, i) + channel(&p.duo_light, i)).div_ceil(2))).collect();
    format!("#{}", mix.concat())
}

/// Decimal places that show a slider's step.
fn decimals(step: f64) -> usize {
    (-step.log10()).ceil().max(0.0) as usize
}

pub(super) fn icon_button(id: impl Into<ElementId>, glyph: impl IntoElement, tip: impl Tip) -> Stateful<Div> {
    div()
        .id(id)
        .w(px(30.))
        .h(px(30.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(R_SM))
        .cursor_pointer().active(|s| s.opacity(0.8))
        .text_color(rgb(MUTED))
        .hover(|s| s.bg(rgb(HOVER)).text_color(rgb(0xffffff)))
        .active(|s| s.bg(rgb(PRESSED)))
        .child(glyph)
        .tooltip(tip.builder())
}

impl Zyan {
    pub(super) fn controls_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let style = self.params.style;
        let controls = styles::controls(style);
        let defaults = styles::defaults(style);
        let mut groups: Vec<Group> = Vec::new();
        for c in &controls {
            if !groups.contains(&c.group) {
                groups.push(c.group);
            }
        }
        let switch = div().flex().p(px(3.)).gap(px(2.)).rounded(px(R_MD)).bg(rgb(FIELD)).children([(Style::Blob, Key::StyleBlob), (Style::Trails, Key::StyleTrails)].map(|(s, key)| {
            div()
                .id(key.text(Lang::En))
                .px_3()
                .py(px(5.))
                .rounded(px(R_SM))
                .text_xs()
                .cursor_pointer().active(|s| s.opacity(0.8))
                .when(style == s, |d| d.bg(rgb(ACCENT)).text_color(rgb(0x0a0a0a)).font_weight(FontWeight::SEMIBOLD))
                .when(style != s, |d| d.text_color(rgb(MUTED)).hover(|s| s.text_color(rgb(0xffffff))))
                .child(self.t(key))
                .on_click(cx.listener(move |this, _, window, cx| this.switch_style(s, window, cx)))
        }));
        let tools = div()
            .flex()
            .gap(px(2.))
            .child(icon_button("undo", icon("undo-2"), self.t(Key::ToolUndo)).when(!self.history.can_undo(), |d| d.opacity(0.35)).on_click(cx.listener(|this, _, window, cx| this.undo(window, cx))))
            .child(icon_button("redo", icon("redo-2"), self.t(Key::ToolRedo)).when(!self.history.can_redo(), |d| d.opacity(0.35)).on_click(cx.listener(|this, _, window, cx| this.redo(window, cx))))
            .child(icon_button("reset-all", icon("rotate-ccw"), self.t(Key::ToolResetAll)).on_click(cx.listener(|this, _, window, cx| {
                let defaults = styles::defaults(this.params.style);
                this.apply(defaults, window, cx);
            })))
            .child(icon_button("copy", icon("copy"), self.t(Key::ToolCopy)).on_click(cx.listener(|this, _, _, cx| {
                match serde_json::to_string_pretty(&this.params) {
                    Ok(json) => {
                        cx.write_to_clipboard(ClipboardItem::new_string(json));
                        this.flash(this.t(Key::ToolCopied), cx);
                    }
                    Err(_) => this.flash(this.t(Key::ToolCopyFailed), cx),
                }
            })))
            .child(icon_button("paste", icon("clipboard-paste"), self.t(Key::ToolPaste)).on_click(cx.listener(|this, _, window, cx| this.paste_settings(window, cx))));
        div()
            .flex()
            .flex_col()
            .child(div().flex().justify_between().items_center().pt(px(10.)).child(switch).child(tools))
            .children(groups.into_iter().enumerate().map(|(i, g)| self.group(i, g, &controls, &defaults, cx)))
    }

    /// Merges the clipboard's JSON over the current settings, like the old copy/paste of the web UI.
    fn paste_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pasted = cx.read_from_clipboard().and_then(|c| c.text()).and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok());
        let merged = pasted.as_ref().and_then(|v| v.as_object()).and_then(|over| {
            let mut base = serde_json::to_value(&self.params).ok()?;
            base.as_object_mut()?.extend(over.clone());
            serde_json::from_value::<Params>(base).ok()
        });
        match merged {
            Some(params) => {
                self.apply(params, window, cx);
                self.flash(self.t(Key::ToolPasted), cx);
            }
            None => self.flash(self.t(Key::ToolInvalidJson), cx),
        }
    }

    fn group(&self, index: usize, group: Group, controls: &[Control], defaults: &Params, cx: &mut Context<Self>) -> impl IntoElement {
        let open = !self.closed.contains(&group);
        div()
            .flex()
            .flex_col()
            .border_b_1()
            .border_color(rgb(0x1c1c21))
            .pt(px(4.))
            .pb(px(8.))
            .child(
                div()
                    .id(("group", index))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .py(px(if self.compact { 6. } else { 10. }))
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .cursor_pointer().active(|s| s.opacity(0.8))
                    .hover(|s| s.text_color(rgb(0xffffff)))
                    .child(icon_sm(if open { "chevron-down" } else { "chevron-right" }))
                    .child(self.t(i18n::group_title(group)).to_uppercase())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.closed.remove(&group) {
                            this.closed.insert(group);
                        }
                        let names: Vec<String> = this.closed.iter().map(|g| format!("{g:?}")).collect();
                        settings::set("closedGroups", names.into());
                        cx.notify();
                    })),
            )
            .when(open, |d| {
                d.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(if self.compact { 8. } else { 14. }))
                        .pt(px(4.))
                        .children(controls.iter().filter(|c| c.group == group).map(|c| self.slider_row(c, defaults.get(c.key).unwrap_or_default(), cx)))
                        .when(group == Group::Duotone, |d| d.child(self.duotone_colors(cx))),
                )
            })
    }

    fn slider_row(&self, c: &Control, default: f64, cx: &mut Context<Self>) -> impl IntoElement {
        let key = c.key;
        let value = self.params.get(key).unwrap_or_default();
        let info = self.t(i18n::control_info(c.group, key));
        div()
            .flex()
            .flex_col()
            .gap(px(if self.compact { 2. } else { 6. }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_sm()
                    .child(
                        div()
                            .id(SharedString::from(format!("label-{key}")))
                            .text_color(rgb(LABEL))
                            .child(self.t(i18n::control_label(c.group, key)))
                            .tooltip({
                                let tip = self.t(Key::SliderDblclick);
                                text_tip(tip)
                            })
                            .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                                if ev.click_count() >= 2 {
                                    this.set_param(key, default, window, cx);
                                }
                            })),
                    )
                    .when((value - default).abs() > 1e-9, |d| {
                        d.child(
                            div()
                                .id(SharedString::from(format!("reset-{key}")))
                                .px(px(4.))
                                .text_color(rgb(ACCENT))
                                .cursor_pointer().active(|s| s.opacity(0.8))
                                .hover(|s| s.text_color(rgb(0xffffff)))
                                .child(icon_sm("rotate-ccw"))
                                .tooltip({
                                    let tip = self.t(Key::SliderReset);
                                    text_tip(tip)
                                })
                                .on_click(cx.listener(move |this, _, window, cx| this.set_param(key, default, window, cx))),
                        )
                    })
                    .child(
                        div()
                            .id(SharedString::from(format!("info-{key}")))
                            .text_color(rgb(FAINT))
                            .hover(|s| s.text_color(rgb(TEXT_SOFT)))
                            .child(icon_sm("info"))
                            .tooltip(text_tip(info)),
                    )
                    .child(div().flex_1())
                    .child(self.value_field(c, value, cx)),
            )
            .child(Slider::new(&self.sliders[key]))
    }

    fn duotone_colors(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let names = [Key::DuoShadows, Key::DuoMidtones, Key::DuoHighlights];
        let auto = self.params.duo_mid.is_empty();
        div()
            .flex()
            .items_start()
            .justify_between()
            .gap_1()
            .when(self.params.duotone <= 0.0, |d| d.opacity(0.55))
            .children(self.duo.iter().zip(names).enumerate().map(|(i, (picker, name))| {
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1()
                    .child(self.colour_picker(picker))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .text_xs()
                            .text_color(rgb(TEXT_SOFT))
                            .child(self.t(name))
                            .when(i == 1 && auto, |d| d.child(div().text_color(rgb(FAINT)).child(format!("· {}", self.t(Key::DuoAuto)))))
                            .when(i == 1 && !auto, |d| {
                                d.child(
                                    div()
                                        .id("mid-auto")
                                        .cursor_pointer().active(|s| s.opacity(0.8))
                                        .text_color(rgb(ACCENT))
                                        .child(icon_sm("rotate-ccw"))
                                        .tooltip({
                                            let tip = self.t(Key::CpReset);
                                            text_tip(tip)
                                        })
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            let mut params = this.params.clone();
                                            params.duo_mid.clear();
                                            this.apply(params, window, cx);
                                        })),
                                )
                            }),
                    )
            }))
            .child(icon_button("duo-swap", icon("arrow-left-right"), self.t(Key::DuoSwap)).mt(px(4.)).on_click(cx.listener(|this, _, window, cx| {
                let mut params = this.params.clone();
                std::mem::swap(&mut params.duo_dark, &mut params.duo_light);
                this.apply(params, window, cx);
            })))
    }
}

const RECENT_MAX: usize = 10;

fn all_groups() -> Vec<Group> {
    let mut groups = Vec::new();
    for c in styles::STYLES.iter().flat_map(|s| styles::controls(*s)) {
        if !groups.contains(&c.group) {
            groups.push(c.group);
        }
    }
    groups
}

/// The groups the user collapsed last time (stored by name, so reordering the enum can't scramble them).
pub(super) fn load_closed() -> HashSet<Group> {
    let names: Vec<String> = settings::get("closedGroups").and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
    all_groups().into_iter().filter(|g| names.contains(&format!("{g:?}"))).collect()
}

pub(super) fn load_recent() -> Vec<String> {
    storage::read(Store::RecentColors).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn control(key: &str) -> Option<Control> {
    styles::STYLES.iter().flat_map(|s| styles::controls(*s)).find(|c| c.key == key)
}

impl Zyan {
    /// Remembers a picked colour once the pointer has settled on it, so a drag across the spectrum doesn't fill the list.
    pub(super) fn note_recent(&mut self, hex: String, cx: &mut Context<Self>) {
        self.recent_gen += 1;
        let generation = self.recent_gen;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(800)).await;
            this.update(cx, |this, cx| {
                if this.recent_gen != generation {
                    return;
                }
                this.recent.retain(|c| !c.eq_ignore_ascii_case(&hex));
                this.recent.insert(0, hex);
                this.recent.truncate(RECENT_MAX);
                if let Ok(json) = serde_json::to_string(&this.recent) {
                    storage::write(Store::RecentColors, &json);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn start_edit(&mut self, key: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(c) = control(key) else { return };
        let text = format!("{:.*}", decimals(c.step), self.params.get(key).unwrap_or_default());
        self.editing = Some(key);
        self.value_input.update(cx, |s, cx| {
            s.set_value(text, window, cx);
            s.focus(window, cx);
        });
        cx.notify();
    }

    /// Applies the typed number, clamped to the control's range; anything that isn't a number is dropped.
    pub(super) fn commit_value(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = self.editing.take() else { return };
        let typed = self.value_input.read(cx).value().trim().replace(',', ".");
        if let (Ok(v), Some(c)) = (typed.parse::<f64>(), control(key)) {
            if v.is_finite() {
                self.set_param(key, v.clamp(c.min, c.max), window, cx);
            }
        }
        cx.notify();
    }

    fn value_field(&self, c: &Control, value: f64, cx: &mut Context<Self>) -> AnyElement {
        let key = c.key;
        if self.editing == Some(key) {
            return div()
                .w(px(64.))
                .h(px(22.))
                .overflow_hidden()
                .rounded(px(R_SM))
                .border_1()
                .border_color(rgb(ACCENT))
                .bg(rgb(FIELD))
                .text_xs()
                .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                    if ev.keystroke.key == "escape" {
                        this.editing = None;
                        cx.notify();
                    }
                }))
                .child(Input::new(&self.value_input).appearance(false))
                .into_any_element();
        }
        div()
            .id(SharedString::from(format!("value-{key}")))
            .h(px(22.))
            .flex()
            .items_center()
            .px(px(6.))
            .rounded(px(R_SM))
            .text_xs()
            .text_color(rgb(0xffffff))
            .cursor_text()
            .hover(|s| s.bg(rgb(HOVER)))
            .child(format!("{:.*}", decimals(c.step), value))
            .on_click(cx.listener(move |this, _, window, cx| this.start_edit(key, window, cx)))
            .into_any_element()
    }
}

impl Zyan {
    fn colour_picker(&self, picker: &Entity<ColorPickerState>) -> ColorPicker {
        let picker = ColorPicker::new(picker);
        if self.recent.is_empty() {
            picker
        } else {
            picker.featured_colors(self.recent.iter().map(|hex| hex_to_hsla(hex)).collect())
        }
    }
}
