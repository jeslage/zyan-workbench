//! The app's own icons (Lucide, ISC licence). gpui-kit only embeds a small default set, so the ones it lacks are bundled here.

use std::borrow::Cow;

use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::*;

const ICONS: [(&str, &[u8]); 7] = [
    ("icons/play.svg", include_bytes!("../assets/icons/play.svg")),
    ("icons/pause.svg", include_bytes!("../assets/icons/pause.svg")),
    ("icons/repeat.svg", include_bytes!("../assets/icons/repeat.svg")),
    ("icons/upload.svg", include_bytes!("../assets/icons/upload.svg")),
    ("icons/wand-sparkles.svg", include_bytes!("../assets/icons/wand-sparkles.svg")),
    ("icons/volume-2.svg", include_bytes!("../assets/icons/volume-2.svg")),
    ("icons/volume-x.svg", include_bytes!("../assets/icons/volume-x.svg")),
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
