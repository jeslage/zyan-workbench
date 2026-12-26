//! What the user changed about the video before the look is applied: a trim range and a crop to a social format.
//! Both preview and export read this, so what is shown is what is written.

use serde::{Deserialize, Serialize};

/// The shortest range a trim may leave, in seconds.
pub const MIN_TRIM: f64 = 0.1;
pub const MAX_ZOOM: f64 = 6.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Format {
    /// The video's own shape.
    #[default]
    Original,
    /// 9:16, for reels, stories and shorts.
    Reel,
    /// 4:5, for feed posts.
    Portrait,
    Square,
    /// 16:9.
    Wide,
}

impl Format {
    pub const ALL: [Format; 5] = [Format::Original, Format::Reel, Format::Portrait, Format::Square, Format::Wide];

    /// Width over height, or `None` for the video's own.
    pub fn ratio(self) -> Option<f64> {
        match self {
            Format::Original => None,
            Format::Reel => Some(9.0 / 16.0),
            Format::Portrait => Some(4.0 / 5.0),
            Format::Square => Some(1.0),
            Format::Wide => Some(16.0 / 9.0),
        }
    }
}

/// A window of the (upright) frame: its format, where its centre sits as fractions of the frame, and how far it is zoomed in.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Crop {
    pub format: Format,
    pub cx: f64,
    pub cy: f64,
    pub zoom: f64,
}

impl Default for Crop {
    fn default() -> Crop {
        Crop { format: Format::Original, cx: 0.5, cy: 0.5, zoom: 1.0 }
    }
}

/// A pixel rectangle inside a frame. All values are even, which the encoder's 4:2:0 output needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// Rounds down to an even number, at least 2.
fn even(v: f64) -> u32 {
    ((v / 2.0).floor() as u32 * 2).max(2)
}

/// Rounds down to an even number, 0 allowed (for positions).
fn even_pos(v: f64) -> u32 {
    (v / 2.0).floor() as u32 * 2
}

/// Rounds to the nearest even number, at least 2.
fn round_even(v: f64) -> u32 {
    ((v / 2.0).round() as u32 * 2).max(2)
}

impl Crop {
    /// Nothing is cut away.
    pub fn is_identity(&self) -> bool {
        self.format == Format::Original && self.zoom <= 1.0 + 1e-9
    }

    /// The window on a `width` x `height` frame: the largest one of the format that fits, shrunk by the zoom, moved to the centre
    /// and kept inside the frame.
    pub fn rect(&self, width: u32, height: u32) -> Rect {
        let (fw, fh) = (width as f64, height as f64);
        let ratio = self.format.ratio().unwrap_or(fw / fh);
        let (mut w, mut h) = if fw / fh > ratio { (fh * ratio, fh) } else { (fw, fw / ratio) };
        let zoom = self.zoom.clamp(1.0, MAX_ZOOM);
        w /= zoom;
        h /= zoom;
        let (w, h) = (even(w).min(even(fw)), even(h).min(even(fh)));
        let x = (self.cx.clamp(0.0, 1.0) * fw - w as f64 / 2.0).clamp(0.0, (width - w) as f64);
        let y = (self.cy.clamp(0.0, 1.0) * fh - h as f64 / 2.0).clamp(0.0, (height - h) as f64);
        Rect { x: even_pos(x), y: even_pos(y), w, h }
    }

    /// The exported size: `short_side` pixels on the shorter edge, the other following the window's shape.
    pub fn output_size(&self, width: u32, height: u32, short_side: u32) -> (u32, u32) {
        // the format's own ratio, so 9:16 gives exactly 1080x1920 even though the window is a pixel or two off
        let ratio = self.format.ratio().unwrap_or_else(|| {
            let r = self.rect(width, height);
            r.w as f64 / r.h as f64
        });
        if ratio >= 1.0 {
            (round_even(short_side as f64 * ratio), round_even(short_side as f64))
        } else {
            (round_even(short_side as f64), round_even(short_side as f64 / ratio))
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Edit {
    pub crop: Crop,
    /// Start and end in seconds; `None` keeps the whole video.
    pub trim: Option<(f64, f64)>,
}

impl Edit {
    /// The range to play or export for a video of `duration` seconds: the trim, made valid, else everything.
    pub fn range(&self, duration: f64) -> (f64, f64) {
        match self.trim {
            Some((a, b)) => {
                let start = a.clamp(0.0, (duration - MIN_TRIM).max(0.0));
                (start, b.clamp(start + MIN_TRIM, duration.max(start + MIN_TRIM)))
            }
            None => (0.0, duration),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn original_keeps_the_whole_frame() {
        assert_eq!(Crop::default().rect(1920, 1080), Rect { x: 0, y: 0, w: 1920, h: 1080 });
        assert!(Crop::default().is_identity());
    }

    #[test]
    fn reel_from_landscape_is_a_centred_column() {
        let r = Crop { format: Format::Reel, ..Crop::default() }.rect(1920, 1080);
        assert_eq!((r.w, r.h), (607 / 2 * 2, 1080));
        assert!(r.x.abs_diff((1920 - r.w) / 2) <= 1, "{r:?}");
    }

    #[test]
    fn window_stays_inside_the_frame() {
        for (cx, cy) in [(0.0, 0.0), (1.0, 1.0), (0.5, 2.0), (-1.0, 0.3)] {
            let r = Crop { format: Format::Square, cx, cy, zoom: 2.5 }.rect(1920, 1080);
            assert!(r.x + r.w <= 1920 && r.y + r.h <= 1080, "{r:?}");
            assert!([r.x, r.y, r.w, r.h].iter().all(|v| v.is_multiple_of(2)), "{r:?}");
        }
    }

    #[test]
    fn zoom_shrinks_the_window_and_is_capped() {
        let wide = Crop { zoom: 1.0, ..Crop::default() }.rect(1920, 1080);
        let tight = Crop { zoom: 2.0, ..Crop::default() }.rect(1920, 1080);
        assert_eq!((tight.w, tight.h), (wide.w / 2, wide.h / 2));
        let capped = Crop { zoom: 100.0, ..Crop::default() }.rect(1920, 1080);
        assert_eq!(capped.w, even(1920.0 / MAX_ZOOM));
    }

    #[test]
    fn a_source_already_in_the_format_is_untouched() {
        let r = Crop { format: Format::Reel, ..Crop::default() }.rect(1080, 1920);
        assert_eq!((r.x, r.y, r.w, r.h), (0, 0, 1080, 1920));
    }

    #[test]
    fn output_size_follows_the_short_side() {
        let reel = Crop { format: Format::Reel, ..Crop::default() };
        assert_eq!(reel.output_size(1920, 1080, 1080), (1080, 1920));
        assert_eq!(Crop::default().output_size(1920, 1080, 1080), (1920, 1080));
        assert_eq!(Crop { format: Format::Square, ..Crop::default() }.output_size(1920, 1080, 720), (720, 720));
        assert_eq!(Crop::default().output_size(1080, 1920, 1080), (1080, 1920));
    }

    #[test]
    fn trim_range_is_always_valid() {
        let e = |trim| Edit { trim, ..Edit::default() };
        assert_eq!(e(None).range(20.0), (0.0, 20.0));
        assert_eq!(e(Some((2.0, 5.0))).range(20.0), (2.0, 5.0));
        let (a, b) = e(Some((5.0, 2.0))).range(20.0);
        assert!(b - a >= MIN_TRIM - 1e-9);
        let (a, b) = e(Some((-3.0, 99.0))).range(20.0);
        assert_eq!((a, b), (0.0, 20.0));
        let (a, b) = e(Some((19.99, 20.0))).range(20.0);
        assert!(a >= 0.0 && b <= 20.0 && b - a >= MIN_TRIM - 1e-9);
    }

    #[test]
    fn json_round_trip_and_defaults() {
        let e: Edit = serde_json::from_str(r#"{"crop":{"format":"reel","zoom":2}}"#).unwrap();
        assert_eq!(e.crop.format, Format::Reel);
        assert_eq!((e.crop.cx, e.crop.cy, e.crop.zoom), (0.5, 0.5, 2.0));
        assert_eq!(e.trim, None);
        let back: Edit = serde_json::from_str(&serde_json::to_string(&e).unwrap()).unwrap();
        assert_eq!(back, e);
    }
}
