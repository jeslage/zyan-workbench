//! The brand colours of the app UI: dark gray stage, darker panels, periwinkle accent.

pub const BG: u32 = 0x1c1c1f;
pub const PANEL: u32 = 0x0d0d0f;
pub const LINE: u32 = 0x2a2a2a;
pub const ACCENT: u32 = 0x7b8cff;
pub const TEXT: u32 = 0xeeeeee;
pub const TEXT_SOFT: u32 = 0xc4c4cc;
pub const MUTED: u32 = 0x9a9aa3;
/// The weakest text on the panel; still above a 4.5 contrast ratio (the old values were 3.8 and 2.9).
pub const FAINT: u32 = 0x82828c;
pub const FIELD: u32 = 0x16161a;
pub const TAB_ON: u32 = 0x1f1f25;
/// Labels in the panels, a step brighter than `TEXT_SOFT`.
pub const LABEL: u32 = 0xe0e0e6;
/// Background of a button or row under the pointer.
pub const HOVER: u32 = 0x26262c;
/// Background of a button while pressed.
pub const PRESSED: u32 = 0x31313a;
pub const DANGER: u32 = 0xff8a8a;
pub const DANGER_FILL: u32 = 0xe5484d;

/// Corner radii: small controls, buttons and rows, cards and panels.
pub const R_SM: f32 = 6.0;
pub const R_MD: f32 = 8.0;
pub const R_LG: f32 = 14.0;
