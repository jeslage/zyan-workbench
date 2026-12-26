//! Tooltips, kept narrow so the longer explanations wrap instead of stretching across the window.

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::*;

use crate::app::Zyan;

const MAX_WIDTH: f32 = 260.0;

pub type TipBuilder = Box<dyn Fn(&mut Window, &mut App) -> AnyView + 'static>;

pub fn text_tip(text: &'static str) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |window, cx| Tooltip::new(text).max_w(px(MAX_WIDTH)).build(window, cx)
}

/// A tooltip whose text is looked up each time it is drawn, so it follows a button that changes meaning (play/pause) while the pointer is still on it.
#[derive(Clone)]
pub struct LiveTip {
    pub view: Entity<Zyan>,
    pub text: fn(&Zyan) -> &'static str,
}

/// What a button accepts as its tooltip: a fixed text or a live one.
pub trait Tip {
    fn builder(self) -> TipBuilder;
}

impl Tip for &'static str {
    fn builder(self) -> TipBuilder {
        Box::new(text_tip(self))
    }
}

impl Tip for LiveTip {
    fn builder(self) -> TipBuilder {
        Box::new(move |window, cx| {
            let this = self.clone();
            Tooltip::element(move |_, cx| (this.text)(this.view.read(cx))).max_w(px(MAX_WIDTH)).build(window, cx)
        })
    }
}
