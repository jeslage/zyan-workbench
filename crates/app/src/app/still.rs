//! Saving the frame under the playhead as an image, and the export quality choice.

use std::path::Path;

use zyan_engine::export::Quality;

use super::Zyan;
use crate::i18n::{self, Key};
use gpui_kit::*;

impl Zyan {
    /// The quality choices as the values `choice` works with.
    pub(super) fn quality_items(&self) -> [(u32, String); 3] {
        [(0, self.t(Key::QualityHigh).to_string()), (1, self.t(Key::QualityBalanced).to_string()), (2, self.t(Key::QualitySmall).to_string())]
    }

    pub(super) fn encoder_items(&self) -> [(u32, String); 2] {
        [(0, self.t(Key::EncoderSoftware).to_string()), (1, self.t(Key::EncoderHardware).to_string())]
    }

    pub(super) fn quality_index(&self) -> u32 {
        Quality::ALL.iter().position(|q| *q == self.export_quality).unwrap_or(0) as u32
    }

    /// Saves the frame under the playhead, with the look, crop and the export's size, as a PNG or JPEG.
    pub(super) fn save_still(&mut self, cx: &mut Context<Self>) {
        let Some(source) = &self.source else { return };
        let stem = source.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let dir = source.path.parent().map(Path::to_path_buf).unwrap_or_default();
        let (minutes, seconds) = ((self.time / 60.0) as u32, self.time as u32 % 60);
        let picked = cx.prompt_for_new_path(&dir, Some(&format!("{stem}-zyan-{minutes}m{seconds:02}s.png")));
        let (input, params, edit, short_side, time) = (source.path.to_string_lossy().into_owned(), self.params.clone(), self.edit, self.export_height, self.time);
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(mut out))) = picked.await else { return };
            if !out.extension().and_then(|e| e.to_str()).is_some_and(|e| ["png", "jpg", "jpeg"].contains(&e.to_lowercase().as_str())) {
                out.set_extension("png");
            }
            let target = out.to_string_lossy().into_owned();
            let result = cx.background_spawn(async move { zyan_engine::still::export(&input, &target, time, &params, &edit, short_side) }).await;
            this.update(cx, |this, cx| {
                let message = match result {
                    Ok(()) => i18n::fill(this.t(Key::ExportSaved), &[("file", out.file_name().and_then(|n| n.to_str()).unwrap_or(""))]),
                    Err(e) => i18n::fill(this.t(Key::ExportToast), &[("error", e.lines().next().unwrap_or(""))]),
                };
                this.flash(&message, cx);
            })
            .ok();
        })
        .detach();
    }
}
