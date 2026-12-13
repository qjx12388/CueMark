use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

#[inline]
fn clamp01(v: f64) -> f64 {
    if v.is_nan() {
        0.0
    } else {
        v.clamp(0.0, 1.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    #[inline]
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    #[inline]
    pub fn distance_to(self, other: Self) -> f64 {
        (self.x - other.x).hypot(self.y - other.y)
    }

    #[inline]
    pub fn midpoint(self, other: Self) -> Self {
        Self {
            x: (self.x + other.x) * 0.5,
            y: (self.y + other.y) * 0.5,
        }
    }

    #[inline]
    pub fn translate(self, dx: f64, dy: f64) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

impl Size {
    pub const ZERO: Self = Self {
        width: 0.0,
        height: 0.0,
    };

    #[inline]
    pub const fn new(width: f64, height: f64) -> Self {
        Self { width, height }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        width: 0.0,
        height: 0.0,
    };

    #[inline]
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    #[inline]
    pub fn from_points(a: Point, b: Point) -> Self {
        let min_x = a.x.min(b.x);
        let min_y = a.y.min(b.y);
        let max_x = a.x.max(b.x);
        let max_y = a.y.max(b.y);
        Self {
            x: min_x,
            y: min_y,
            width: max_x - min_x,
            height: max_y - min_y,
        }
    }

    #[inline]
    pub fn normalized(&self) -> Self {
        let (x, width) = if self.width < 0.0 {
            (self.x + self.width, -self.width)
        } else {
            (self.x, self.width)
        };
        let (y, height) = if self.height < 0.0 {
            (self.y + self.height, -self.height)
        } else {
            (self.y, self.height)
        };
        Self {
            x,
            y,
            width,
            height,
        }
    }

    #[inline]
    pub fn contains(&self, pt: Point) -> bool {
        let r = self.normalized();
        pt.x >= r.x && pt.x <= r.x + r.width && pt.y >= r.y && pt.y <= r.y + r.height
    }

    #[inline]
    pub fn inset(&self, dx: f64, dy: f64) -> Self {
        let r = self.normalized();
        let new_w = (r.width - 2.0 * dx).max(0.0);
        let new_h = (r.height - 2.0 * dy).max(0.0);
        let actual_dx = (r.width - new_w) * 0.5;
        let actual_dy = (r.height - new_h) * 0.5;
        Self {
            x: r.x + actual_dx,
            y: r.y + actual_dy,
            width: new_w,
            height: new_h,
        }
    }

    #[inline]
    pub fn translate(&self, dx: f64, dy: f64) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            width: self.width,
            height: self.height,
        }
    }

    #[inline]
    pub fn center(&self) -> Point {
        Point {
            x: self.x + self.width * 0.5,
            y: self.y + self.height * 0.5,
        }
    }

    #[inline]
    pub fn right(&self) -> f64 {
        self.x + self.width
    }

    #[inline]
    pub fn bottom(&self) -> f64 {
        self.y + self.height
    }

    #[inline]
    pub fn size(&self) -> Size {
        Size {
            width: self.width,
            height: self.height,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rgba {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

impl Default for Rgba {
    fn default() -> Self {
        Self::BLACK
    }
}

impl Rgba {
    pub const BLACK: Self = Self {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    };
    pub const WHITE: Self = Self {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    };
    pub const TRANSPARENT: Self = Self {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    };

    #[inline]
    pub fn new(r: f64, g: f64, b: f64, a: f64) -> Self {
        Self {
            r: clamp01(r),
            g: clamp01(g),
            b: clamp01(b),
            a: clamp01(a),
        }
    }

    #[inline]
    pub fn rgb(r: f64, g: f64, b: f64) -> Self {
        Self::new(r, g, b, 1.0)
    }

    #[inline]
    pub fn clamped(self) -> Self {
        Self::new(self.r, self.g, self.b, self.a)
    }

    pub fn from_hex(hex: &str) -> Option<Self> {
        let s = hex.trim().strip_prefix('#').unwrap_or_else(|| hex.trim());
        match s.len() {
            3 => {
                let r = u8::from_str_radix(&s[0..1], 16).ok()? * 17;
                let g = u8::from_str_radix(&s[1..2], 16).ok()? * 17;
                let b = u8::from_str_radix(&s[2..3], 16).ok()? * 17;
                Some(Self::rgb(r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0))
            }
            4 => {
                let r = u8::from_str_radix(&s[0..1], 16).ok()? * 17;
                let g = u8::from_str_radix(&s[1..2], 16).ok()? * 17;
                let b = u8::from_str_radix(&s[2..3], 16).ok()? * 17;
                let a = u8::from_str_radix(&s[3..4], 16).ok()? * 17;
                Some(Self::new(
                    r as f64 / 255.0,
                    g as f64 / 255.0,
                    b as f64 / 255.0,
                    a as f64 / 255.0,
                ))
            }
            6 => {
                let r = u8::from_str_radix(&s[0..2], 16).ok()?;
                let g = u8::from_str_radix(&s[2..4], 16).ok()?;
                let b = u8::from_str_radix(&s[4..6], 16).ok()?;
                Some(Self::rgb(r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0))
            }
            8 => {
                let r = u8::from_str_radix(&s[0..2], 16).ok()?;
                let g = u8::from_str_radix(&s[2..4], 16).ok()?;
                let b = u8::from_str_radix(&s[4..6], 16).ok()?;
                let a = u8::from_str_radix(&s[6..8], 16).ok()?;
                Some(Self::new(
                    r as f64 / 255.0,
                    g as f64 / 255.0,
                    b as f64 / 255.0,
                    a as f64 / 255.0,
                ))
            }
            _ => None,
        }
    }

    pub fn to_hex(&self) -> String {
        let r = (clamp01(self.r) * 255.0).round() as u8;
        let g = (clamp01(self.g) * 255.0).round() as u8;
        let b = (clamp01(self.b) * 255.0).round() as u8;
        let a = (clamp01(self.a) * 255.0).round() as u8;
        if a == 255 {
            format!("#{r:02X}{g:02X}{b:02X}")
        } else {
            format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
        }
    }

    #[inline]
    pub fn with_alpha(self, alpha: f64) -> Self {
        Self {
            r: clamp01(self.r),
            g: clamp01(self.g),
            b: clamp01(self.b),
            a: clamp01(alpha),
        }
    }

    #[inline]
    pub fn lerp(self, other: Self, t: f64) -> Self {
        let t = clamp01(t);
        Self::new(
            self.r + (other.r - self.r) * t,
            self.g + (other.g - self.g) * t,
            self.b + (other.b - self.b) * t,
            self.a + (other.a - self.a) * t,
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum StrokeStyle {
    Solid(Rgba),
    Gradient(Rgba, Rgba),
}

impl StrokeStyle {
    pub fn primary_color(&self) -> Rgba {
        match *self {
            Self::Solid(c) => c,
            Self::Gradient(a, _) => a,
        }
    }

    pub fn with_alpha(self, alpha: f64) -> Self {
        match self {
            Self::Solid(c) => Self::Solid(c.with_alpha(alpha)),
            Self::Gradient(a, b) => Self::Gradient(a.with_alpha(alpha), b.with_alpha(alpha)),
        }
    }
}

/// Converts an AppKit bottom-left global coordinate to top-left display-local coordinates.
#[inline]
pub fn appkit_global_to_flipped_local(global_pt: Point, display_frame: Rect) -> Point {
    Point {
        x: global_pt.x - display_frame.x,
        y: (display_frame.y + display_frame.height) - global_pt.y,
    }
}

/// Computes normalized `[0, 1]` crop rectangle for a zoomed lens layer centered on `cursor_local`,
/// clamped cleanly inside `[0, 1]`.
pub fn normalized_lens_contents_rect(
    cursor_local: Point,
    display_size: Size,
    lens_size: Size,
    zoom_level: f64,
) -> Rect {
    if !display_size.width.is_finite()
        || !display_size.height.is_finite()
        || display_size.width <= 0.0
        || display_size.height <= 0.0
    {
        return Rect::new(0.0, 0.0, 1.0, 1.0);
    }

    let zoom = if zoom_level.is_finite() && zoom_level > 0.0 {
        zoom_level
    } else {
        1.0
    };
    let lens_w = if lens_size.width.is_finite() && lens_size.width >= 0.0 {
        lens_size.width
    } else {
        0.0
    };
    let lens_h = if lens_size.height.is_finite() && lens_size.height >= 0.0 {
        lens_size.height
    } else {
        0.0
    };

    let w = (lens_w / (zoom * display_size.width)).clamp(0.0, 1.0);
    let h = (lens_h / (zoom * display_size.height)).clamp(0.0, 1.0);

    let u = (cursor_local.x / display_size.width).clamp(0.0, 1.0);
    let v = (cursor_local.y / display_size.height).clamp(0.0, 1.0);

    let x = (u - w * 0.5).clamp(0.0, (1.0 - w).max(0.0));
    let y = (v - h * 0.5).clamp(0.0, (1.0 - h).max(0.0));

    Rect::new(x, y, w, h)
}

/// Computes normalized `[0, 1]` crop rectangle for full-screen pan zoom.
pub fn normalized_fullscreen_zoom_rect(
    cursor_local: Point,
    display_size: Size,
    zoom_level: f64,
) -> Rect {
    if !display_size.width.is_finite()
        || !display_size.height.is_finite()
        || display_size.width <= 0.0
        || display_size.height <= 0.0
    {
        return Rect::new(0.0, 0.0, 1.0, 1.0);
    }

    let zoom = if zoom_level.is_finite() && zoom_level >= 1.0 {
        zoom_level
    } else {
        1.0
    };

    let u = (cursor_local.x / display_size.width).clamp(0.0, 1.0);
    let v = (cursor_local.y / display_size.height).clamp(0.0, 1.0);
    let w = (1.0 / zoom).clamp(0.0, 1.0);
    let h = (1.0 / zoom).clamp(0.0, 1.0);
    let x = u * (1.0 - w);
    let y = v * (1.0 - h);

    Rect::new(x, y, w, h)
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct StrokePoint {
    pub x: f64,
    pub y: f64,
    pub pressure: f64,
}

impl StrokePoint {
    #[inline]
    pub fn new(x: f64, y: f64, pressure: f64) -> Self {
        Self {
            x,
            y,
            pressure: clamp01(pressure),
        }
    }

    #[inline]
    pub fn from_point(pt: Point, pressure: f64) -> Self {
        Self::new(pt.x, pt.y, pressure)
    }

    #[inline]
    pub fn to_point(self) -> Point {
        Point::new(self.x, self.y)
    }
}

/// Decimates raw input points by minimum distance while preserving endpoints.
pub fn decimate_points(pts: &[StrokePoint], min_dist: f64) -> Vec<StrokePoint> {
    if pts.len() <= 1 || min_dist <= 0.0 {
        return pts.to_vec();
    }

    let mut out = Vec::with_capacity(pts.len());
    out.push(pts[0]);
    let mut last = pts[0];

    for &pt in &pts[1..pts.len() - 1] {
        if (pt.x - last.x).hypot(pt.y - last.y) >= min_dist {
            out.push(pt);
            last = pt;
        }
    }

    let tail = pts[pts.len() - 1];
    if (tail.x - last.x).hypot(tail.y - last.y) > 1e-6 || out.len() == 1 {
        out.push(tail);
    }
    out
}

/// Converts a polyline into quadratic Bezier `(control, end)` segments after `move_to(pts[0])`.
pub fn quadratic_midpoints(pts: &[Point]) -> Vec<(Point, Point)> {
    if pts.len() < 2 {
        return Vec::new();
    }
    if pts.len() == 2 {
        return vec![(pts[0].midpoint(pts[1]), pts[1])];
    }

    let mut segments = Vec::with_capacity(pts.len() - 1);
    for i in 1..(pts.len() - 1) {
        let mid = pts[i].midpoint(pts[i + 1]);
        segments.push((pts[i], mid));
    }
    let last_mid = pts[pts.len() - 2].midpoint(pts[pts.len() - 1]);
    let end = pts[pts.len() - 1];
    segments.push((last_mid.midpoint(end), end));
    segments
}

/// Maps base stroke width and normalized pen/trackpad pressure `[0, 1]` to actual stroke width.
#[inline]
pub fn pressure_width(base: f64, pressure: f64) -> f64 {
    let b = base.max(0.5);
    let p = clamp01(pressure);
    b * (0.4 + 0.6 * p)
}

/// Returns an exact straight line between `start` and `end`.
#[inline]
pub fn snap_straight_line(start: Point, end: Point) -> (Point, Point) {
    (start, end)
}

/// Snaps `end` to the nearest 15-degree angle around `start`, preserving segment length.
pub fn snap_angle_15(start: Point, end: Point) -> Point {
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let len = dx.hypot(dy);
    if len < 1e-9 {
        return end;
    }
    let step = PI / 12.0; // 15 degrees
    let angle = dy.atan2(dx);
    let snapped = (angle / step).round() * step;
    Point {
        x: start.x + len * snapped.cos(),
        y: start.y + len * snapped.sin(),
    }
}

/// Locks drag rectangle to equal width and height (square/circle) while preserving drag quadrant.
pub fn snap_rect_aspect(start: Point, end: Point) -> Rect {
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let side = dx.abs().max(dy.abs());
    let sx = if dx >= 0.0 { 1.0 } else { -1.0 };
    let sy = if dy >= 0.0 { 1.0 } else { -1.0 };
    let constrained = Point::new(start.x + sx * side, start.y + sy * side);
    Rect::from_points(start, constrained)
}

/// Computes the `(left_wing, right_wing)` vertices for an arrow ending at tip `end`.
pub fn arrowhead_vertices(start: Point, end: Point, stroke_width: f64) -> (Point, Point) {
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let len = dx.hypot(dy);
    if len < 1e-6 {
        return (end, end);
    }

    let ux = dx / len;
    let uy = dy / len;
    let px = -uy;
    let py = ux;

    let head_len = (stroke_width.max(1.0) * 3.5).clamp(12.0, 48.0).min(len * 0.65);
    let wing_half_w = head_len * 0.55;

    let bx = end.x - ux * head_len;
    let by = end.y - uy * head_len;

    let left = Point::new(bx + px * wing_half_w, by + py * wing_half_w);
    let right = Point::new(bx - px * wing_half_w, by - py * wing_half_w);
    (left, right)
}

pub fn point_to_segment_dist(p: Point, a: Point, b: Point) -> f64 {
    let abx = b.x - a.x;
    let aby = b.y - a.y;
    let len_sq = abx * abx + aby * aby;
    if len_sq < 1e-12 {
        return p.distance_to(a);
    }
    let t = (((p.x - a.x) * abx + (p.y - a.y) * aby) / len_sq).clamp(0.0, 1.0);
    let proj = Point::new(a.x + t * abx, a.y + t * aby);
    p.distance_to(proj)
}

pub fn hit_test_polyline(pt: Point, points: &[Point], tolerance: f64) -> bool {
    let tol = tolerance.max(0.0);
    if points.is_empty() {
        return false;
    }
    if points.len() == 1 {
        return pt.distance_to(points[0]) <= tol;
    }
    points
        .windows(2)
        .any(|w| point_to_segment_dist(pt, w[0], w[1]) <= tol)
}

pub fn hit_test_rect(pt: Point, rect: Rect, filled: bool, tolerance: f64) -> bool {
    let tol = tolerance.max(0.0);
    let r = rect.normalized();
    if filled {
        return r.inset(-tol, -tol).contains(pt);
    }

    let tl = Point::new(r.x, r.y);
    let tr = Point::new(r.x + r.width, r.y);
    let br = Point::new(r.x + r.width, r.y + r.height);
    let bl = Point::new(r.x, r.y + r.height);

    point_to_segment_dist(pt, tl, tr) <= tol
        || point_to_segment_dist(pt, tr, br) <= tol
        || point_to_segment_dist(pt, br, bl) <= tol
        || point_to_segment_dist(pt, bl, tl) <= tol
}

pub fn hit_test_ellipse(pt: Point, rect: Rect, filled: bool, tolerance: f64) -> bool {
    let tol = tolerance.max(0.0);
    let r = rect.normalized();
    let cx = r.x + r.width * 0.5;
    let cy = r.y + r.height * 0.5;
    let rx = r.width * 0.5;
    let ry = r.height * 0.5;

    if rx < 1e-6 && ry < 1e-6 {
        return pt.distance_to(Point::new(cx, cy)) <= tol;
    }
    if rx < 1e-6 {
        return point_to_segment_dist(pt, Point::new(cx, r.y), Point::new(cx, r.y + r.height))
            <= tol;
    }
    if ry < 1e-6 {
        return point_to_segment_dist(pt, Point::new(r.x, cy), Point::new(r.x + r.width, cy))
            <= tol;
    }

    let dx = pt.x - cx;
    let dy = pt.y - cy;
    let outer = (dx / (rx + tol)).powi(2) + (dy / (ry + tol)).powi(2);
    if outer > 1.0 {
        return false;
    }
    if filled {
        return true;
    }

    if rx <= tol || ry <= tol {
        return true;
    }
    let inner = (dx / (rx - tol)).powi(2) + (dy / (ry - tol)).powi(2);
    inner >= 1.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_helpers_and_normalization() {
        let r = Rect::from_points(Point::new(100.0, 200.0), Point::new(40.0, 50.0));
        assert_eq!(r, Rect::new(40.0, 50.0, 60.0, 150.0));
        assert!(r.contains(Point::new(40.0, 50.0)));
        assert!(r.contains(Point::new(100.0, 200.0)));
        assert!(!r.contains(Point::new(39.9, 50.0)));
        assert_eq!(r.center(), Point::new(70.0, 125.0));

        let neg = Rect::new(100.0, 100.0, -20.0, -30.0).normalized();
        assert_eq!(neg, Rect::new(80.0, 70.0, 20.0, 30.0));

        let ins = r.inset(10.0, 25.0);
        assert_eq!(ins, Rect::new(50.0, 75.0, 40.0, 100.0));
        let over_inset = r.inset(100.0, 200.0);
        assert_eq!(over_inset.width, 0.0);
        assert_eq!(over_inset.height, 0.0);
        assert_eq!(over_inset.center(), r.center());

        assert_eq!(r.translate(-10.0, 5.0), Rect::new(30.0, 55.0, 60.0, 150.0));
    }

    #[test]
    fn rgba_hex_clamp_and_lerp() {
        let c = Rgba::from_hex("#FF8000").unwrap();
        assert!((c.r - 1.0).abs() < 1e-6);
        assert!((c.g - 128.0 / 255.0).abs() < 1e-6);
        assert!((c.b - 0.0).abs() < 1e-6);
        assert!((c.a - 1.0).abs() < 1e-6);
        assert_eq!(c.to_hex(), "#FF8000");

        let short = Rgba::from_hex("f0a").unwrap();
        assert_eq!(short.to_hex(), "#FF00AA");

        let with_a = Rgba::from_hex("#11223380").unwrap();
        assert_eq!(with_a.to_hex(), "#11223380");
        assert!(Rgba::from_hex("not-hex").is_none());

        let clamped = Rgba::new(1.5, -0.2, f64::NAN, 2.0);
        assert_eq!(clamped, Rgba::new(1.0, 0.0, 0.0, 1.0));

        let lerped = Rgba::BLACK.lerp(Rgba::WHITE, 0.5).with_alpha(0.25);
        assert_eq!(lerped, Rgba::new(0.5, 0.5, 0.5, 0.25));
    }

    #[test]
    fn appkit_and_zoom_coordinate_conversions() {
        let display = Rect::new(1920.0, 0.0, 1440.0, 900.0);
        // Top-left of display in AppKit coords is (1920, 900)
        let tl = appkit_global_to_flipped_local(Point::new(1920.0, 900.0), display);
        assert_eq!(tl, Point::new(0.0, 0.0));
        // Bottom-right of display in AppKit coords is (3360, 0)
        let br = appkit_global_to_flipped_local(Point::new(3360.0, 0.0), display);
        assert_eq!(br, Point::new(1440.0, 900.0));

        // Lens zoom centered on middle of 1000x1000 display, lens 200x200 at 2x -> 100x100 sample = 0.1x0.1
        let lens = normalized_lens_contents_rect(
            Point::new(500.0, 500.0),
            Size::new(1000.0, 1000.0),
            Size::new(200.0, 200.0),
            2.0,
        );
        assert!((lens.x - 0.45).abs() < 1e-9);
        assert!((lens.y - 0.45).abs() < 1e-9);
        assert!((lens.width - 0.1).abs() < 1e-9);
        assert!((lens.height - 0.1).abs() < 1e-9);

        // Lens near top-left edge clamps cleanly inside [0, 1]
        let edge = normalized_lens_contents_rect(
            Point::new(5.0, 5.0),
            Size::new(1000.0, 1000.0),
            Size::new(200.0, 200.0),
            2.0,
        );
        assert_eq!(edge.x, 0.0);
        assert_eq!(edge.y, 0.0);
        assert!((edge.width - 0.1).abs() < 1e-9);

        // Zero display guard
        let zero = normalized_lens_contents_rect(
            Point::new(10.0, 10.0),
            Size::ZERO,
            Size::new(200.0, 200.0),
            2.0,
        );
        assert_eq!(zero, Rect::new(0.0, 0.0, 1.0, 1.0));

        // Fullscreen zoom pan
        let fs = normalized_fullscreen_zoom_rect(
            Point::new(1000.0, 500.0),
            Size::new(1000.0, 1000.0),
            4.0,
        );
        assert!((fs.width - 0.25).abs() < 1e-9);
        assert!((fs.height - 0.25).abs() < 1e-9);
        assert!((fs.x - 0.75).abs() < 1e-9);
        assert!((fs.y - 0.375).abs() < 1e-9);
    }

    #[test]
    fn stroke_decimation_smoothing_and_snapping() {
        let raw = vec![
            StrokePoint::new(0.0, 0.0, 0.5),
            StrokePoint::new(0.5, 0.5, 0.5),
            StrokePoint::new(1.0, 0.5, 0.5),
            StrokePoint::new(10.0, 0.0, 0.8),
            StrokePoint::new(10.5, 0.2, 0.8),
            StrokePoint::new(20.0, 0.0, 1.0),
        ];
        let dec = decimate_points(&raw, 4.0);
        assert_eq!(dec.len(), 3);
        assert_eq!(dec[0], raw[0]);
        assert_eq!(dec[1], raw[3]);
        assert_eq!(dec[2], raw[5]);

        let segs = quadratic_midpoints(&[
            Point::new(0.0, 0.0),
            Point::new(10.0, 0.0),
            Point::new(20.0, 10.0),
        ]);
        assert_eq!(segs.len(), 2);
        assert_eq!(segs[0].0, Point::new(10.0, 0.0));
        assert_eq!(segs[0].1, Point::new(15.0, 5.0));
        assert_eq!(segs[1].1, Point::new(20.0, 10.0));

        assert!(pressure_width(10.0, 0.0) < pressure_width(10.0, 0.5));
        assert!((pressure_width(10.0, 1.0) - 10.0).abs() < 1e-9);

        let (s, e) = snap_straight_line(Point::new(1.0, 2.0), Point::new(9.0, 4.0));
        assert_eq!((s, e), (Point::new(1.0, 2.0), Point::new(9.0, 4.0)));

        let snapped = snap_angle_15(Point::new(0.0, 0.0), Point::new(100.0, 5.0));
        assert!((snapped.y).abs() < 1e-9);
        assert!((snapped.x - 100.0_f64.hypot(5.0)).abs() < 1e-9);

        let sq = snap_rect_aspect(Point::new(100.0, 100.0), Point::new(60.0, 80.0));
        assert_eq!(sq, Rect::new(60.0, 60.0, 40.0, 40.0));

        let (lw, rw) = arrowhead_vertices(Point::new(0.0, 0.0), Point::new(100.0, 0.0), 4.0);
        assert!(lw.x < 100.0 && rw.x < 100.0);
        assert!((lw.x - rw.x).abs() < 1e-9);
        assert!((lw.y + rw.y).abs() < 1e-9);
        assert!(lw.y > 0.0 && rw.y < 0.0);
    }

    #[test]
    fn hit_testing_polyline_rect_and_ellipse() {
        let poly = [
            Point::new(0.0, 0.0),
            Point::new(100.0, 0.0),
            Point::new(100.0, 100.0),
        ];
        assert!(hit_test_polyline(Point::new(50.0, 3.0), &poly, 4.0));
        assert!(!hit_test_polyline(Point::new(50.0, 10.0), &poly, 4.0));

        let rect = Rect::new(10.0, 10.0, 100.0, 80.0);
        assert!(hit_test_rect(Point::new(60.0, 50.0), rect, true, 2.0));
        assert!(!hit_test_rect(Point::new(60.0, 50.0), rect, false, 4.0));
        assert!(hit_test_rect(Point::new(60.0, 12.0), rect, false, 4.0));

        let ell = Rect::new(0.0, 0.0, 100.0, 60.0);
        assert!(hit_test_ellipse(Point::new(50.0, 30.0), ell, true, 2.0));
        assert!(!hit_test_ellipse(Point::new(50.0, 30.0), ell, false, 4.0));
        assert!(hit_test_ellipse(Point::new(100.0, 30.0), ell, false, 4.0));
        assert!(hit_test_ellipse(Point::new(50.0, 1.0), ell, false, 4.0));
    }
}
