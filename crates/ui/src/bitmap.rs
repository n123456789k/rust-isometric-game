use crate::layout::Node;
use crate::param::{ALIGN_BOTTOM, ALIGN_CENTER, ALIGN_MIDDLE, ALIGN_RIGHT};
use crate::skin::Rect;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pivot {
    TopLeft,
    TopCenter,
    TopRight,
    CenterLeft,
    Center,
    CenterRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Anchor {
    Start,
    Middle,
    End,
}

impl Pivot {
    const NAMES: [(&'static str, Pivot); 9] = [
        ("top left", Pivot::TopLeft),
        ("top center", Pivot::TopCenter),
        ("top right", Pivot::TopRight),
        ("center left", Pivot::CenterLeft),
        ("center", Pivot::Center),
        ("center right", Pivot::CenterRight),
        ("bottom left", Pivot::BottomLeft),
        ("bottom center", Pivot::BottomCenter),
        ("bottom right", Pivot::BottomRight),
    ];

    pub fn from_name(name: &str) -> Option<Self> {
        Self::NAMES.iter().find(|(n, _)| *n == name).map(|&(_, p)| p)
    }

    fn anchors(self) -> (Anchor, Anchor) {
        use Anchor::*;
        match self {
            Pivot::TopLeft => (Start, Start),
            Pivot::TopCenter => (Middle, Start),
            Pivot::TopRight => (End, Start),
            Pivot::CenterLeft => (Start, Middle),
            Pivot::Center => (Middle, Middle),
            Pivot::CenterRight => (End, Middle),
            Pivot::BottomLeft => (Start, End),
            Pivot::BottomCenter => (Middle, End),
            Pivot::BottomRight => (End, End),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BitmapFit {
    pub pivot: Pivot,
    pub stretch: [bool; 2],
    pub zoom: [f32; 2],
    pub flip: [bool; 2],
    pub wrap: [bool; 2],
    pub fit_to_contents: bool,
    pub align: u32,
    pub square: bool,
}

impl Default for BitmapFit {
    fn default() -> Self {
        Self {
            pivot: Pivot::TopLeft,
            stretch: [true; 2],
            zoom: [1.0; 2],
            flip: [false; 2],
            wrap: [false; 2],
            fit_to_contents: false,
            align: 0,
            square: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub mirror: [bool; 2],
    pub columns: u32,
    pub rows: u32,
    pub clip: Rect,
}

impl Placement {
    pub fn tiles(&self) -> impl Iterator<Item = (f32, f32)> + '_ {
        (0..self.rows).flat_map(move |r| (0..self.columns).map(move |c| (self.x + c as f32 * self.w, self.y + r as f32 * self.h)))
    }
}

impl BitmapFit {
    pub fn from_node(node: &Node) -> Self {
        let defaults = Self::default();
        let flag = |key: &str, default: bool| node.var(key).map_or(default, |v| v == "true");
        let number = |key: &str, default: f32| node.var(key).and_then(|v| v.parse().ok()).unwrap_or(default);
        Self {
            pivot: node.var("pivot_point").and_then(Pivot::from_name).unwrap_or(defaults.pivot),
            stretch: [flag("stretched_x", defaults.stretch[0]), flag("stretched_y", defaults.stretch[1])],
            zoom: [number("zoom_x", defaults.zoom[0]), number("zoom_y", defaults.zoom[1])],
            flip: [flag("flip_x", false), flag("flip_y", false)],
            wrap: [flag("wrap_x", false), flag("wrap_y", false)],
            fit_to_contents: flag("fit_size_to_contents", false),
            align: node.params & (ALIGN_CENTER | ALIGN_MIDDLE),
            square: flag("square_icon", false),
        }
    }

    fn squared(image: (f32, f32), area: Rect) -> Placement {
        let ((iw, ih), (aw, ah)) = (image, (area.w as f32, area.h as f32));
        let (x, y, w, h) = if iw < aw && ih < ah {
            (((aw - iw) / 2.0).trunc(), ((ah - ih) / 2.0).trunc(), iw, ih)
        } else {
            let side = iw.max(ih);
            let (sx, sy) = (aw / side, ah / side);
            (((side - iw) / 2.0 * sx).trunc(), ((side - ih) / 2.0 * sy).trunc(), (iw * sx).round(), (ih * sy).round())
        };
        Placement { x: area.x as f32 + x, y: area.y as f32 + y, w, h, mirror: [false; 2], columns: 1, rows: 1, clip: area }
    }

    pub fn place(&self, image: (u32, u32), area: Rect) -> Option<Placement> {
        let (iw, ih) = (image.0 as f32, image.1 as f32);
        if self.square {
            return (iw > 0.0 && ih > 0.0).then(|| Self::squared((iw, ih), area));
        }
        let area = if self.fit_to_contents { self.fitted(image, area) } else { area };
        let (aw, ah) = (area.w as f32, area.h as f32);
        let w = ((if self.stretch[0] { aw } else { iw }) * self.zoom[0]).abs();
        let h = ((if self.stretch[1] { ah } else { ih }) * self.zoom[1]).abs();
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        let (ax, ay) = self.pivot.anchors();
        let offset = |anchor: Anchor, outer: f32, inner: f32, wrap: bool| {
            let mut o = match anchor {
                Anchor::Start => 0.0,
                Anchor::Middle => ((outer - inner) / 2.0).trunc(),
                Anchor::End => outer - inner,
            };
            while wrap && o > 0.0 {
                o -= inner;
            }
            o
        };
        let count = |wrap: bool, outer: f32, inner: f32| if wrap { (outer / inner).floor() as u32 + 2 } else { 1 };
        Some(Placement {
            x: area.x as f32 + offset(ax, aw, w, self.wrap[0]),
            y: area.y as f32 + offset(ay, ah, h, self.wrap[1]),
            w,
            h,
            mirror: [(self.zoom[0] < 0.0) != self.flip[0], (self.zoom[1] < 0.0) != self.flip[1]],
            columns: count(self.wrap[0], aw, w),
            rows: count(self.wrap[1], ah, h),
            clip: area,
        })
    }

    fn fitted(&self, image: (u32, u32), area: Rect) -> Rect {
        let w = (image.0 as f32 * self.zoom[0]).abs() as i32;
        let h = (image.1 as f32 * self.zoom[1]).abs() as i32;
        let (dw, dh) = (w - area.w, h - area.h);
        let x = match self.align & ALIGN_CENTER {
            ALIGN_CENTER => area.x - dw / 2,
            ALIGN_RIGHT => area.x - dw,
            _ => area.x,
        };
        let y = match self.align & ALIGN_MIDDLE {
            ALIGN_MIDDLE => area.y - dh / 2,
            ALIGN_BOTTOM => area.y - dh,
            _ => area.y,
        };
        Rect::new(x, y, w, h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn square_icons_keep_their_aspect_like_notification_icons() {
        let fit = BitmapFit { square: true, ..BitmapFit::default() };
        let area = Rect::new(8, 8, 50, 50);
        let small = fit.place((30, 20), area).unwrap();
        assert_eq!((small.x, small.y, small.w, small.h), (18.0, 23.0, 30.0, 20.0));
        let wide = fit.place((100, 50), area).unwrap();
        assert_eq!((wide.x, wide.y, wide.w, wide.h), (8.0, 20.0, 50.0, 25.0));
    }

    fn fit(pivot: Pivot, stretch: bool) -> BitmapFit {
        BitmapFit { pivot, stretch: [stretch; 2], ..BitmapFit::default() }
    }

    #[test]
    fn stretched_bitmaps_fill_their_window() {
        let p = BitmapFit::default().place((10, 10), Rect::new(5, 6, 40, 30)).unwrap();
        assert_eq!((p.x, p.y, p.w, p.h), (5.0, 6.0, 40.0, 30.0));
    }

    #[test]
    fn pivots_place_unstretched_bitmaps_like_the_reference() {
        let area = Rect::new(0, 0, 41, 31);
        let at = |pivot| {
            let p = fit(pivot, false).place((10, 10), area).unwrap();
            (p.x, p.y)
        };
        assert_eq!(at(Pivot::TopLeft), (0.0, 0.0));
        assert_eq!(at(Pivot::Center), (15.0, 10.0));
        assert_eq!(at(Pivot::BottomRight), (31.0, 21.0));
        assert_eq!(at(Pivot::BottomCenter), (15.0, 21.0));
        assert_eq!(at(Pivot::CenterLeft), (0.0, 10.0));
    }

    #[test]
    fn negative_zoom_mirrors_in_place_and_flip_cancels_it() {
        let mirrored = BitmapFit { zoom: [-1.0, 1.0], ..fit(Pivot::Center, false) };
        let p = mirrored.place((10, 10), Rect::new(0, 0, 20, 20)).unwrap();
        assert_eq!((p.x, p.w, p.mirror), (5.0, 10.0, [true, false]));
        let both = BitmapFit { flip: [true, false], ..mirrored };
        assert_eq!(both.place((10, 10), Rect::new(0, 0, 20, 20)).unwrap().mirror, [false, false]);
    }

    #[test]
    fn integer_zoom_scales_the_bitmap() {
        let zoomed = BitmapFit { zoom: [2.0, 2.0], ..fit(Pivot::Center, false) };
        let p = zoomed.place((10, 8), Rect::new(0, 0, 40, 40)).unwrap();
        assert_eq!((p.x, p.y, p.w, p.h), (10.0, 12.0, 20.0, 16.0));
    }

    #[test]
    fn wrapping_tiles_cover_the_window_from_before_its_origin() {
        let wrapped = BitmapFit { wrap: [true, false], ..fit(Pivot::Center, false) };
        let p = wrapped.place((10, 10), Rect::new(0, 0, 35, 10)).unwrap();
        assert_eq!((p.x, p.columns, p.rows), (-8.0, 5, 1));
    }

    #[test]
    fn fit_to_contents_draws_at_natural_size() {
        let fitted = BitmapFit { fit_to_contents: true, ..fit(Pivot::Center, true) };
        let p = fitted.place((12, 9), Rect::new(3, 4, 50, 50)).unwrap();
        assert_eq!((p.x, p.y, p.w, p.h), (3.0, 4.0, 12.0, 9.0));
    }

    #[test]
    fn fit_to_contents_keeps_the_aligned_edges() {
        let fitted = BitmapFit { fit_to_contents: true, align: ALIGN_RIGHT | ALIGN_BOTTOM, ..fit(Pivot::BottomRight, false) };
        let p = fitted.place((12, 9), Rect::new(0, 0, 50, 40)).unwrap();
        assert_eq!((p.x, p.y, p.w, p.h), (38.0, 31.0, 12.0, 9.0));
    }

    #[test]
    fn pivot_names_match_the_reference_list() {
        assert_eq!(Pivot::from_name("bottom center"), Some(Pivot::BottomCenter));
        assert_eq!(Pivot::from_name("center_left"), None);
    }
}
