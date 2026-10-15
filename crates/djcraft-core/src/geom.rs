//! Page geometry. Everything the engine hands out (text words, search hits, links) is a
//! [`NRect`]: a rectangle in *native* page space (before any rotation), top-left origin,
//! normalised to 0..=1 of the page width and height. The UI maps it to the screen with
//! [`NRect::rotated`] and the page's on-screen rectangle, so geometry never depends on zoom.

/// A quarter-turn clockwise rotation (0 = upright, 1 = 90°, 2 = 180°, 3 = 270°).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Quarter(u8);

impl Quarter {
    pub const NONE: Quarter = Quarter(0);
    pub const CW90: Quarter = Quarter(1);
    pub const R180: Quarter = Quarter(2);
    pub const CCW90: Quarter = Quarter(3);

    /// From a count of clockwise quarter turns (any integer, wrapped).
    pub fn from_turns(turns: i32) -> Quarter {
        Quarter(turns.rem_euclid(4) as u8)
    }

    pub fn turns(self) -> u8 {
        self.0
    }

    /// Rotation by `self` then by `other`.
    pub fn then(self, other: Quarter) -> Quarter {
        Quarter((self.0 + other.0) % 4)
    }

    pub fn cw(self) -> Quarter {
        self.then(Quarter::CW90)
    }

    pub fn ccw(self) -> Quarter {
        self.then(Quarter::CCW90)
    }

    /// Whether width and height swap.
    pub fn is_sideways(self) -> bool {
        self.0 % 2 == 1
    }

    /// `(w, h)` after this rotation.
    pub fn apply_size<T>(self, (w, h): (T, T)) -> (T, T) {
        if self.is_sideways() { (h, w) } else { (w, h) }
    }
}

/// A rectangle in normalised native page coordinates (see the module docs).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl NRect {
    /// From pixel coordinates on a `page_w`×`page_h` page (top-left origin).
    pub fn from_px(x: u32, y: u32, w: u32, h: u32, page_w: u32, page_h: u32) -> NRect {
        let pw = page_w.max(1) as f32;
        let ph = page_h.max(1) as f32;
        NRect { x: x as f32 / pw, y: y as f32 / ph, w: w as f32 / pw, h: h as f32 / ph }.clamped()
    }

    /// Clip to the page (hostile files can put zones anywhere).
    pub fn clamped(self) -> NRect {
        let fix = |v: f32| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
        let x0 = fix(self.x);
        let y0 = fix(self.y);
        let x1 = fix(self.x + self.w);
        let y1 = fix(self.y + self.h);
        NRect { x: x0, y: y0, w: (x1 - x0).max(0.0), h: (y1 - y0).max(0.0) }
    }

    /// The same rectangle on the page turned clockwise by `q` (still normalised 0..=1).
    pub fn rotated(self, q: Quarter) -> NRect {
        let NRect { x, y, w, h } = self;
        match q.turns() {
            1 => NRect { x: 1.0 - y - h, y: x, w: h, h: w },
            2 => NRect { x: 1.0 - x - w, y: 1.0 - y - h, w, h },
            3 => NRect { x: y, y: 1.0 - x - w, w: h, h: w },
            _ => self,
        }
    }

    pub fn intersects(&self, other: &NRect) -> bool {
        self.x < other.x + other.w
            && other.x < self.x + self.w
            && self.y < other.y + other.h
            && other.y < self.y + self.h
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }

    pub fn union(&self, other: &NRect) -> NRect {
        let x0 = self.x.min(other.x);
        let y0 = self.y.min(other.y);
        let x1 = (self.x + self.w).max(other.x + other.w);
        let y1 = (self.y + self.h).max(other.y + other.h);
        NRect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: NRect, b: NRect) -> bool {
        (a.x - b.x).abs() < 1e-6 && (a.y - b.y).abs() < 1e-6 && (a.w - b.w).abs() < 1e-6 && (a.h - b.h).abs() < 1e-6
    }

    #[test]
    fn four_quarter_turns_are_identity() {
        let r = NRect { x: 0.1, y: 0.2, w: 0.3, h: 0.1 };
        let mut t = r;
        for _ in 0..4 {
            t = t.rotated(Quarter::CW90);
        }
        assert!(close(r, t));
    }

    #[test]
    fn cw90_moves_top_left_to_top_right() {
        let r = NRect { x: 0.0, y: 0.0, w: 0.2, h: 0.1 };
        assert!(close(r.rotated(Quarter::CW90), NRect { x: 0.9, y: 0.0, w: 0.1, h: 0.2 }));
    }

    #[test]
    fn cw_then_ccw_cancel() {
        let r = NRect { x: 0.3, y: 0.4, w: 0.2, h: 0.05 };
        assert!(close(r.rotated(Quarter::CW90).rotated(Quarter::CCW90), r));
        assert_eq!(Quarter::NONE.cw().ccw(), Quarter::NONE);
        assert_eq!(Quarter::from_turns(-1), Quarter::CCW90);
    }

    #[test]
    fn from_px_clamps_hostile_zones() {
        let r = NRect::from_px(90, 90, 1000, 1000, 100, 100);
        assert!(r.x + r.w <= 1.0 && r.y + r.h <= 1.0);
        let z = NRect::from_px(5, 5, 5, 5, 0, 0);
        assert!(z.w.is_finite());
    }
}
