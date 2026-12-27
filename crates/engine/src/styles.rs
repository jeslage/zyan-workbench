//! What each style offers the UI: its defaults, its controls and its built-in presets (src/effect/styles/*.ts before the
//! rewrite). The numbers are the look, so change them together with `render.rs`.

use crate::render::{Params, Style};

/// One slider. `key` is a `Params` field name (see `Params::get`); `group` orders and titles the sections.
#[derive(Clone, Copy, Debug)]
pub struct Control {
    pub group: Group,
    pub key: &'static str,
    pub min: f64,
    pub max: f64,
    pub step: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Group {
    BlobShape,
    Trails,
    TrailMotion,
    Contrast,
    Colour,
    Duotone,
    Texture,
    Motion,
}

pub const STYLES: [Style; 2] = [Style::Blob, Style::Trails];

const fn c(group: Group, key: &'static str, min: f64, max: f64, step: f64) -> Control {
    Control { group, key, min, max, step }
}

/// Controls every style shares: they act on the final look, after the style's own pass.
const SHARED: [Control; 9] = [
    c(Group::Contrast, "contrast", 0.5, 8.0, 0.05),
    c(Group::Contrast, "midpoint", 0.0, 1.0, 0.01),
    c(Group::Contrast, "gamma", 0.3, 3.0, 0.01),
    c(Group::Colour, "saturation", 0.0, 3.0, 0.01),
    c(Group::Colour, "hue_shift", -180.0, 180.0, 1.0),
    c(Group::Colour, "color_keep", 0.0, 1.0, 0.01),
    c(Group::Duotone, "duotone", 0.0, 1.0, 0.01),
    c(Group::Texture, "grain", 0.0, 0.3, 0.005),
    c(Group::Texture, "grain_size", 1.0, 6.0, 0.1),
];

/// The panel's controls in display order.
pub fn controls(style: Style) -> Vec<Control> {
    match style {
        Style::Blob => [
            &[
                c(Group::BlobShape, "blur", 0.0, 6.0, 0.05),
                c(Group::BlobShape, "threshold", 0.0, 1.0, 0.01),
                c(Group::BlobShape, "softness", 0.002, 0.5, 0.002),
                c(Group::BlobShape, "hardness", 0.0, 1.0, 0.01),
                c(Group::BlobShape, "goo", 0.0, 1.0, 0.01),
            ][..],
            &SHARED[..],
            &[c(Group::Motion, "temporal", 0.0, 0.95, 0.01), c(Group::Motion, "wobble", 0.0, 1.0, 0.01)][..],
        ]
        .concat(),
        Style::Trails => [
            &[
                c(Group::Trails, "hold_fps", 1.0, 24.0, 1.0),
                c(Group::Trails, "trail_length", 0.0, 0.98, 0.01),
                c(Group::Trails, "trail_mode", -1.0, 1.0, 0.01),
                c(Group::Trails, "blur", 0.0, 6.0, 0.05),
                c(Group::TrailMotion, "trail_drift_x", -1.0, 1.0, 0.01),
                c(Group::TrailMotion, "trail_drift_y", -1.0, 1.0, 0.01),
                c(Group::TrailMotion, "trail_zoom", 0.95, 1.05, 0.001),
                c(Group::TrailMotion, "trail_smear", 0.0, 4.0, 0.05),
                c(Group::TrailMotion, "trail_hue", -45.0, 45.0, 1.0),
            ][..],
            &SHARED[..],
        ]
        .concat(),
    }
}

/// Prussian-blue shadows, saturated cyan-blue midtones, pale paper highlights.
fn cyanotype(p: Params) -> Params {
    Params { duotone: 1.0, duo_dark: "#06213f".into(), duo_mid: "#1f6a9e".into(), duo_light: "#e6f2f1".into(), ..p }
}

/// Complete settings for a style; also what "reset all" restores.
pub fn defaults(style: Style) -> Params {
    match style {
        Style::Blob => Params::default(),
        Style::Trails => Params {
            style: Style::Trails,
            blur: 0.9,
            contrast: 2.1,
            saturation: 1.0,
            grain: 0.055,
            grain_size: 2.0,
            trail_smear: 1.1,
            ..cyanotype(Params::default())
        },
    }
}

/// Built-in presets of a style, in display order. Names are the i18n keys' suffix (`preset.<name>`).
pub fn presets(style: Style) -> Vec<(&'static str, Params)> {
    let d = defaults(style);
    match style {
        Style::Blob => vec![
            ("Zyan", d.clone()),
            ("Soft goo", Params { blur: 2.6, hardness: 0.35, softness: 0.15, contrast: 2.2, goo: 0.8, ..d.clone() }),
            ("Hard ink", Params { blur: 1.1, hardness: 1.0, softness: 0.01, contrast: 5.0, goo: 0.2, grain: 0.0, ..d.clone() }),
            ("Barely there", Params { blur: 0.6, hardness: 0.2, contrast: 1.6, goo: 0.0, wobble: 0.0, ..d.clone() }),
            ("Zyan duotone", Params { duotone: 1.0, ..d }),
        ],
        Style::Trails => vec![
            ("Cyanotype", d.clone()),
            ("Trails (colour)", Params { duotone: 0.0, blur: 0.7, contrast: 2.4, saturation: 1.4, grain: 0.05, grain_size: 1.5, trail_smear: 0.8, ..d.clone() }),
            ("Rainbow smear", Params { duotone: 0.0, hold_fps: 10.0, trail_length: 0.92, trail_mode: 1.0, trail_hue: 12.0, trail_drift_y: -0.3, trail_zoom: 1.004, trail_smear: 1.4, ..d.clone() }),
            ("Ghost echo", Params { hold_fps: 5.0, trail_length: 0.7, trail_mode: 0.0, trail_smear: 0.0, contrast: 1.8, ..d.clone() }),
            ("Dark ink", Params { hold_fps: 8.0, trail_length: 0.88, trail_mode: -0.9, contrast: 3.0, trail_smear: 0.4, ..d.clone() }),
            ("Neon trails", Params { trail_length: 0.9, trail_hue: 0.0, duotone: 1.0, duo_dark: "#12002e".into(), duo_mid: String::new(), duo_light: "#ff5fd2".into(), ..d }),
        ],
    }
}
