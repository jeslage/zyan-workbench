//! The app's own icons (Lucide, ISC licence). gpui-kit only embeds a small default set, so the ones it lacks are bundled here.

use std::borrow::Cow;

use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::*;

macro_rules! bundled {
    ($($name:literal),* $(,)?) => {
        &[$((concat!("icons/", $name, ".svg"), include_bytes!(concat!("../assets/icons/", $name, ".svg")) as &[u8])),*]
    };
}

const ICONS: &[(&str, &[u8])] = bundled![
    "arrow-down-to-line",
    "arrow-left-right",
    "arrow-left-to-line",
    "arrow-right-to-line",
    "chevron-down",
    "chevron-right",
    "circle",
    "circle-alert",
    "circle-check",
    "crop",
    "download",
    "film",
    "folder-open",
    "house",
    "info",
    "loader-circle",
    "maximize",
    "pause",
    "pencil",
    "play",
    "plus",
    "redo-2",
    "repeat",
    "rotate-ccw",
    "settings",
    "share",
    "trash",
    "undo-2",
    "upload",
    "volume-2",
    "volume-x",
    "x",
];

/// gpui-kit's assets plus ours.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match ICONS.iter().find(|(name, _)| *name == path) {
            Some((_, bytes)) => Ok(Some(Cow::Borrowed(*bytes))),
            None => assets::Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        assets::Assets.list(path)
    }
}

/// A 16 px icon in the surrounding text colour (the kit's `Icon` reads the colour at render time; a bare `svg()` would not).
pub fn icon(name: &'static str) -> Icon {
    Icon::empty().path(format!("icons/{name}.svg")).with_size(px(16.))
}

/// The same at 14 px, for inline use next to small text.
pub fn icon_sm(name: &'static str) -> Icon {
    Icon::empty().path(format!("icons/{name}.svg")).with_size(px(14.))
}
