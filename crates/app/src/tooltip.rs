//! Tooltips, kept narrow so the longer explanations wrap instead of stretching across the window.

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::*;

const MAX_WIDTH: f32 = 260.0;

pub fn text_tip(text: &'static str) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |window, cx| Tooltip::new(text).max_w(px(MAX_WIDTH)).build(window, cx)
}
