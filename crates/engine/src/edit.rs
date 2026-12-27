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

    /// The largest window of the format that fits a `width` x `height` frame, before the zoom.
    fn base(&self, width: u32, height: u32) -> (f64, f64) {
        let (fw, fh) = (width as f64, height as f64);
        let ratio = self.format.ratio().unwrap_or(fw / fh);
        if fw / fh > ratio { (fh * ratio, fh) } else { (fw, fw / ratio) }
    }

    /// The crop after dragging a handle of its window by (`dx`, `dy`) frame pixels, starting from `self`. `handle` is the edge or corner:
    /// each of x and y is -1 (left/top), 1 (right/bottom) or 0 (not involved), so (0, 0) moves the window. The shape stays that of the
    /// format, so resizing changes the zoom; the side opposite the handle stays where it is, and an edge handle keeps the other axis centred.
    pub fn dragged(&self, width: u32, height: u32, handle: (i8, i8), dx: f64, dy: f64) -> Crop {
        let (fw, fh) = (width as f64, height as f64);
        let r = self.rect(width, height);
        let (x0, y0, w0, h0) = (r.x as f64, r.y as f64, r.w as f64, r.h as f64);
        let (hx, hy) = (handle.0.signum() as f64, handle.1.signum() as f64);
        if hx == 0.0 && hy == 0.0 {
            return Crop { cx: (self.cx + dx / fw).clamp(0.0, 1.0), cy: (self.cy + dy / fh).clamp(0.0, 1.0), ..*self };
        }
        let (bw, bh) = self.base(width, height);
        let aspect = bw / bh;
        // the new width; with both axes involved, the one that moved further wins
        let from_x = w0 + hx * dx;
        let from_y = (h0 + hy * dy) * aspect;
        let w = if hy == 0.0 {
            from_x
        } else if hx == 0.0 || (from_y - w0).abs() > (from_x - w0).abs() {
            from_y
        } else {
            from_x
        };
        let zoom = (bw / w.max(1.0)).clamp(1.0, MAX_ZOOM);
        let (w, h) = (bw / zoom, bh / zoom);
        let centre = |start: f64, len0: f64, len: f64, side: f64| match side {
            s if s > 0.0 => start + len / 2.0,
            s if s < 0.0 => start + len0 - len / 2.0,
            _ => start + len0 / 2.0,
        };
        Crop { cx: (centre(x0, w0, w, hx) / fw).clamp(0.0, 1.0), cy: (centre(y0, h0, h, hy) / fh).clamp(0.0, 1.0), zoom, ..*self }
    }

    /// The window on a `width` x `height` frame: the largest one of the format that fits, shrunk by the zoom, moved to the centre
    /// and kept inside the frame.
    pub fn rect(&self, width: u32, height: u32) -> Rect {
        let (fw, fh) = (width as f64, height as f64);
        let (mut w, mut h) = self.base(width, height);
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
    fn dragging_the_body_moves_the_centre() {
        let c = Crop { format: Format::Reel, ..Crop::default() }.dragged(1920, 1080, (0, 0), 192.0, -108.0);
        assert!((c.cx - 0.6).abs() < 1e-9 && (c.cy - 0.4).abs() < 1e-9 && c.zoom == 1.0);
    }

    #[test]
    fn dragging_an_edge_in_zooms_and_keeps_the_opposite_edge() {
        let start = Crop { format: Format::Square, ..Crop::default() };
        let r0 = start.rect(1920, 1080);
        // the right edge moves left by a quarter of the width
        let c = start.dragged(1920, 1080, (1, 0), -(r0.w as f64) / 4.0, 0.0);
        assert!((c.zoom - 4.0 / 3.0).abs() < 1e-6);
        let r = c.rect(1920, 1080);
        assert!(r.x.abs_diff(r0.x) <= 2 && r.w < r0.w && r.h < r0.h);
    }

    #[test]
    fn dragging_out_stops_at_the_whole_window() {
        let c = Crop { format: Format::Reel, zoom: 2.0, ..Crop::default() }.dragged(1920, 1080, (1, 1), 5000.0, 5000.0);
        assert_eq!(c.zoom, 1.0);
    }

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
