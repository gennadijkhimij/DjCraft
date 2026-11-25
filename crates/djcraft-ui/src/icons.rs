//! Outline icons drawn with the painter (original drawings on a 24-unit grid, 1.6-unit strokes),
//! so the app needs no icon font or image files and every icon scales crisply with the UI.

use egui::epaint::{CubicBezierShape, PathShape, PathStroke};
use egui::{Color32, Painter, Pos2, Rect, Stroke, pos2, vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Home,
    Clock,
    Bookmark,
    Gear,
    Folder,
    ChevronLeft,
    ChevronRight,
    Minus,
    Plus,
    Fit,
    RotateRight,
    RotateLeft,
    Search,
    Print,
    Keyboard,
    Link,
    Info,
    File,
    Copy,
    External,
    Github,
    SinglePage,
    TwoPages,
    List,
    Close,
    NewDocument,
    Pdf,
}

struct Pen<'a> {
    painter: &'a Painter,
    rect: Rect,
    stroke: Stroke,
}

impl Pen<'_> {
    fn p(&self, x: f32, y: f32) -> Pos2 {
        self.rect.min + vec2(x / 24.0 * self.rect.width(), y / 24.0 * self.rect.height())
    }

    fn s(&self, v: f32) -> f32 {
        v / 24.0 * self.rect.width()
    }

    fn line(&self, pts: &[(f32, f32)]) {
        let pts: Vec<Pos2> = pts.iter().map(|&(x, y)| self.p(x, y)).collect();
        self.painter.add(PathShape::line(pts, PathStroke::new(self.stroke.width, self.stroke.color)));
    }

    fn closed(&self, pts: &[(f32, f32)]) {
        let pts: Vec<Pos2> = pts.iter().map(|&(x, y)| self.p(x, y)).collect();
        self.painter.add(PathShape::closed_line(pts, PathStroke::new(self.stroke.width, self.stroke.color)));
    }

    fn rect(&self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        let rect = Rect::from_min_max(self.p(x, y), self.p(x + w, y + h));
        self.painter.rect_stroke(rect, self.s(r), self.stroke, egui::StrokeKind::Middle);
    }

    fn circle(&self, x: f32, y: f32, r: f32) {
        self.painter.circle_stroke(self.p(x, y), self.s(r), self.stroke);
    }

    fn dot(&self, x: f32, y: f32) {
        self.painter.circle_filled(self.p(x, y), self.stroke.width * 0.7, self.stroke.color);
    }

    /// An arc around (cx, cy) from angle `a0` to `a1` (degrees, 0 = right, clockwise on screen).
    fn arc(&self, cx: f32, cy: f32, r: f32, a0: f32, a1: f32) {
        let n = 24;
        let pts: Vec<(f32, f32)> = (0..=n)
            .map(|i| {
                let a = (a0 + (a1 - a0) * i as f32 / n as f32).to_radians();
                (cx + r * a.cos(), cy + r * a.sin())
            })
            .collect();
        self.line(&pts);
    }

    fn curve(&self, a: (f32, f32), b: (f32, f32), c: (f32, f32), d: (f32, f32)) {
        self.painter.add(CubicBezierShape::from_points_stroke(
            [self.p(a.0, a.1), self.p(b.0, b.1), self.p(c.0, c.1), self.p(d.0, d.1)],
            false,
            Color32::TRANSPARENT,
            self.stroke,
        ));
    }
}

/// Draw `icon` filling `rect` (square) in `color`.
pub fn paint(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let side = rect.width().min(rect.height());
    let rect = Rect::from_center_size(rect.center(), vec2(side, side));
    let pen = Pen { painter, rect, stroke: Stroke::new((side / 24.0 * 1.7).max(1.1), color) };
    match icon {
        Icon::Home => {
            pen.line(&[(3.5, 11.0), (12.0, 3.5), (20.5, 11.0)]);
            pen.line(&[(5.5, 9.5), (5.5, 20.0), (18.5, 20.0), (18.5, 9.5)]);
            pen.line(&[(10.0, 20.0), (10.0, 14.0), (14.0, 14.0), (14.0, 20.0)]);
        }
        Icon::Clock => {
            pen.circle(12.0, 12.0, 8.5);
            pen.line(&[(12.0, 7.0), (12.0, 12.0), (15.5, 14.0)]);
        }
        Icon::Bookmark => pen.closed(&[(6.5, 3.5), (17.5, 3.5), (17.5, 20.5), (12.0, 16.5), (6.5, 20.5)]),
        Icon::Gear => {
            pen.circle(12.0, 12.0, 3.0);
            for k in 0..8 {
                let a = (k as f32 * 45.0).to_radians();
                let (c, s) = (a.cos(), a.sin());
                pen.line(&[(12.0 + 6.0 * c, 12.0 + 6.0 * s), (12.0 + 8.8 * c, 12.0 + 8.8 * s)]);
            }
            pen.circle(12.0, 12.0, 6.2);
        }
        Icon::Folder => {
            pen.closed(&[(3.0, 6.0), (9.0, 6.0), (11.0, 8.0), (21.0, 8.0), (21.0, 19.0), (3.0, 19.0)]);
            pen.line(&[(3.0, 10.5), (21.0, 10.5)]);
        }
        Icon::ChevronLeft => pen.line(&[(15.0, 5.0), (8.0, 12.0), (15.0, 19.0)]),
        Icon::ChevronRight => pen.line(&[(9.0, 5.0), (16.0, 12.0), (9.0, 19.0)]),
        Icon::Minus => pen.line(&[(5.0, 12.0), (19.0, 12.0)]),
        Icon::Plus => {
            pen.line(&[(5.0, 12.0), (19.0, 12.0)]);
            pen.line(&[(12.0, 5.0), (12.0, 19.0)]);
        }
        Icon::Fit => {
            pen.line(&[(4.0, 9.0), (4.0, 4.0), (9.0, 4.0)]);
            pen.line(&[(15.0, 4.0), (20.0, 4.0), (20.0, 9.0)]);
            pen.line(&[(20.0, 15.0), (20.0, 20.0), (15.0, 20.0)]);
            pen.line(&[(9.0, 20.0), (4.0, 20.0), (4.0, 15.0)]);
        }
        Icon::RotateRight => {
            pen.arc(12.0, 12.5, 7.5, -60.0, 230.0);
            pen.line(&[(13.5, 2.5), (16.0, 6.0), (12.0, 7.5)]);
        }
        Icon::RotateLeft => {
            pen.arc(12.0, 12.5, 7.5, -50.0, 240.0);
            pen.line(&[(10.5, 2.5), (8.0, 6.0), (12.0, 7.5)]);
        }
        Icon::Search => {
            pen.circle(10.5, 10.5, 6.5);
            pen.line(&[(15.5, 15.5), (20.5, 20.5)]);
        }
        Icon::Print => {
            pen.line(&[(7.0, 8.0), (7.0, 3.5), (17.0, 3.5), (17.0, 8.0)]);
            pen.line(&[(7.0, 17.0), (4.0, 17.0), (4.0, 8.0), (20.0, 8.0), (20.0, 17.0), (17.0, 17.0)]);
            pen.closed(&[(7.0, 13.5), (17.0, 13.5), (17.0, 20.5), (7.0, 20.5)]);
            pen.dot(17.0, 11.0);
        }
        Icon::Keyboard => {
            pen.rect(2.5, 6.0, 19.0, 12.5, 2.0);
            for x in [6.0, 9.5, 13.0, 16.5] {
                pen.dot(x, 9.8);
            }
            for x in [6.0, 18.0] {
                pen.dot(x, 12.6);
            }
            pen.line(&[(8.0, 15.2), (16.0, 15.2)]);
        }
        Icon::Link => {
            pen.curve((10.0, 13.5), (11.5, 15.5), (14.0, 15.5), (15.5, 14.0));
            pen.line(&[(15.5, 14.0), (19.0, 10.5)]);
            pen.curve((19.0, 10.5), (21.0, 8.5), (18.0, 4.0), (15.5, 6.0));
            pen.line(&[(15.5, 6.0), (13.5, 8.0)]);
            pen.curve((14.0, 10.5), (12.5, 8.5), (10.0, 8.5), (8.5, 10.0));
            pen.line(&[(8.5, 10.0), (5.0, 13.5)]);
            pen.curve((5.0, 13.5), (3.0, 15.5), (6.0, 20.0), (8.5, 18.0));
            pen.line(&[(8.5, 18.0), (10.5, 16.0)]);
        }
        Icon::Info => {
            pen.circle(12.0, 12.0, 8.5);
            pen.line(&[(12.0, 11.0), (12.0, 16.5)]);
            pen.dot(12.0, 8.0);
        }
        Icon::File => {
            pen.closed(&[(6.0, 3.0), (14.0, 3.0), (19.0, 8.0), (19.0, 21.0), (6.0, 21.0)]);
            pen.line(&[(14.0, 3.0), (14.0, 8.0), (19.0, 8.0)]);
            pen.line(&[(9.0, 13.0), (16.0, 13.0)]);
            pen.line(&[(9.0, 16.5), (16.0, 16.5)]);
        }
        Icon::NewDocument => {
            pen.closed(&[(6.0, 3.0), (14.0, 3.0), (19.0, 8.0), (19.0, 21.0), (6.0, 21.0)]);
            pen.line(&[(14.0, 3.0), (14.0, 8.0), (19.0, 8.0)]);
            pen.line(&[(9.0, 14.5), (16.0, 14.5)]);
            pen.line(&[(12.5, 11.0), (12.5, 18.0)]);
        }
        Icon::Pdf => {
            pen.closed(&[(6.0, 3.0), (14.0, 3.0), (19.0, 8.0), (19.0, 21.0), (6.0, 21.0)]);
            pen.line(&[(14.0, 3.0), (14.0, 8.0), (19.0, 8.0)]);
            pen.line(&[(12.5, 10.5), (12.5, 18.0)]);
            pen.line(&[(9.5, 15.0), (12.5, 18.0), (15.5, 15.0)]);
        }
        Icon::Copy => {
            pen.rect(8.5, 8.5, 12.0, 12.0, 2.0);
            pen.line(&[(5.5, 15.5), (3.5, 15.5), (3.5, 3.5), (15.5, 3.5), (15.5, 5.5)]);
        }
        Icon::External => {
            pen.line(&[(7.0, 17.0), (17.0, 7.0)]);
            pen.line(&[(9.0, 7.0), (17.0, 7.0), (17.0, 15.0)]);
        }
        Icon::Github => {
            // A cat-face silhouette in a circle, drawn as an outline.
            pen.circle(12.0, 12.0, 9.0);
            pen.closed(&[
                (8.0, 15.0),
                (7.5, 10.5),
                (7.0, 7.0),
                (9.5, 8.5),
                (14.5, 8.5),
                (17.0, 7.0),
                (16.5, 10.5),
                (16.0, 15.0),
            ]);
            pen.line(&[(10.0, 15.0), (10.0, 20.5)]);
            pen.line(&[(14.0, 15.0), (14.0, 20.5)]);
        }
        Icon::SinglePage => {
            pen.rect(3.0, 5.0, 18.0, 14.0, 2.0);
            pen.rect(9.0, 8.0, 6.0, 8.0, 0.5);
        }
        Icon::TwoPages => {
            pen.rect(3.0, 5.0, 18.0, 14.0, 2.0);
            pen.line(&[(12.0, 5.0), (12.0, 19.0)]);
        }
        Icon::List => {
            for y in [6.0, 12.0, 18.0] {
                pen.dot(4.5, y);
                pen.line(&[(8.0, y), (20.0, y)]);
            }
        }
        Icon::Close => {
            pen.line(&[(6.0, 6.0), (18.0, 18.0)]);
            pen.line(&[(18.0, 6.0), (6.0, 18.0)]);
        }
    }
    let _ = pos2;
}
