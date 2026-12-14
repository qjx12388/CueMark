use crate::canvas::{AnnotationItem, AnnotationKind, CanvasEngine, CanvasLayer};
use crate::config::AppConfig;
use crate::geometry::{
    Point, Rect, Rgba, Size, StrokePoint, StrokeStyle, arrowhead_vertices, pressure_width,
    quadratic_midpoints,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgbaBuffer {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl RgbaBuffer {
    pub fn new_transparent(width: u32, height: u32) -> Self {
        let len = (width as usize) * (height as usize) * 4;
        Self {
            width,
            height,
            pixels: vec![0; len],
        }
    }

    pub fn from_rgba(width: u32, height: u32, pixels: Vec<u8>) -> Option<Self> {
        let expected = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
        if pixels.len() != expected {
            return None;
        }
        Some(Self {
            width,
            height,
            pixels,
        })
    }

    pub fn fill(&mut self, color: Rgba) {
        let c = color.clamped();
        let px = [
            (c.r * 255.0).round() as u8,
            (c.g * 255.0).round() as u8,
            (c.b * 255.0).round() as u8,
            (c.a * 255.0).round() as u8,
        ];
        for chunk in self.pixels.as_chunks_mut::<4>().0 {
            *chunk = px;
        }
    }

    pub fn blend_full_rect(&mut self, color: Rgba) {
        let c = color.clamped();
        if c.a <= 0.0 {
            return;
        }
        if c.a >= 0.9999 {
            self.fill(c);
            return;
        }
        for y in 0..self.height as i32 {
            for x in 0..self.width as i32 {
                self.blend_pixel(x, y, c, 1.0);
            }
        }
    }

    #[inline]
    pub fn blend_pixel(&mut self, x: i32, y: i32, color: Rgba, coverage: f64) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        let src_a = (color.a * coverage).clamp(0.0, 1.0);
        if src_a <= 0.0 {
            return;
        }
        let idx = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        let dst_r = self.pixels[idx] as f64 / 255.0;
        let dst_g = self.pixels[idx + 1] as f64 / 255.0;
        let dst_b = self.pixels[idx + 2] as f64 / 255.0;
        let dst_a = self.pixels[idx + 3] as f64 / 255.0;

        let out_a = src_a + dst_a * (1.0 - src_a);
        if out_a <= 1e-6 {
            self.pixels[idx..idx + 4].fill(0);
            return;
        }
        let out_r = (color.r * src_a + dst_r * dst_a * (1.0 - src_a)) / out_a;
        let out_g = (color.g * src_a + dst_g * dst_a * (1.0 - src_a)) / out_a;
        let out_b = (color.b * src_a + dst_b * dst_a * (1.0 - src_a)) / out_a;

        self.pixels[idx] = (out_r.clamp(0.0, 1.0) * 255.0).round() as u8;
        self.pixels[idx + 1] = (out_g.clamp(0.0, 1.0) * 255.0).round() as u8;
        self.pixels[idx + 2] = (out_b.clamp(0.0, 1.0) * 255.0).round() as u8;
        self.pixels[idx + 3] = (out_a.clamp(0.0, 1.0) * 255.0).round() as u8;
    }

    pub fn draw_disc(&mut self, center: Point, radius: f64, color: Rgba) {
        let r = radius.max(0.5);
        let min_x = ((center.x - r - 1.0).floor() as i32).max(0);
        let max_x = ((center.x + r + 1.0).ceil() as i32).min(self.width as i32 - 1);
        let min_y = ((center.y - r - 1.0).floor() as i32).max(0);
        let max_y = ((center.y + r + 1.0).ceil() as i32).min(self.height as i32 - 1);
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let d = ((x as f64 + 0.5 - center.x).hypot(y as f64 + 0.5 - center.y)) - r;
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend_pixel(x, y, color, cov);
                }
            }
        }
    }

    pub fn draw_segment(
        &mut self,
        a: Point,
        b: Point,
        radius_a: f64,
        radius_b: f64,
        color_a: Rgba,
        color_b: Rgba,
    ) {
        let ra = radius_a.max(0.5);
        let rb = radius_b.max(0.5);
        let pad = ra.max(rb) + 1.5;
        let min_x = ((a.x.min(b.x) - pad).floor() as i32).max(0);
        let max_x = ((a.x.max(b.x) + pad).ceil() as i32).min(self.width as i32 - 1);
        let min_y = ((a.y.min(b.y) - pad).floor() as i32).max(0);
        let max_y = ((a.y.max(b.y) + pad).ceil() as i32).min(self.height as i32 - 1);

        let dx = b.x - a.x;
        let dy = b.y - a.y;
        let len_sq = dx * dx + dy * dy;

        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let px = x as f64 + 0.5;
                let py = y as f64 + 0.5;
                let t = if len_sq <= 1e-9 {
                    0.0
                } else {
                    (((px - a.x) * dx + (py - a.y) * dy) / len_sq).clamp(0.0, 1.0)
                };
                let cx = a.x + dx * t;
                let cy = a.y + dy * t;
                let rad = ra + (rb - ra) * t;
                let dist = (px - cx).hypot(py - cy) - rad;
                let cov = (0.5 - dist).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend_pixel(x, y, color_a.lerp(color_b, t), cov);
                }
            }
        }
    }

    pub fn draw_rect(
        &mut self,
        rect: Rect,
        line_width: f64,
        filled: bool,
        style: StrokeStyle,
        opacity: f64,
    ) {
        let r = rect.normalized();
        if filled {
            let min_x = (r.x.floor() as i32).max(0);
            let max_x = (r.right().ceil() as i32).min(self.width as i32 - 1);
            let min_y = (r.y.floor() as i32).max(0);
            let max_y = (r.bottom().ceil() as i32).min(self.height as i32 - 1);
            let span = (r.width + r.height).max(1.0);
            for y in min_y..=max_y {
                for x in min_x..=max_x {
                    let px = x as f64 + 0.5;
                    let py = y as f64 + 0.5;
                    let dx = (r.x - px).max(px - r.right()).max(0.0);
                    let dy = (r.y - py).max(py - r.bottom()).max(0.0);
                    let cov = (0.5 - dx.hypot(dy)).clamp(0.0, 1.0);
                    if cov > 0.0 {
                        let t = ((px - r.x) + (py - r.y)) / span;
                        let col = sample_style(style, t, opacity);
                        self.blend_pixel(x, y, col, cov);
                    }
                }
            }
            return;
        }

        let rad = (line_width * 0.5).max(0.5);
        let tl = Point::new(r.x, r.y);
        let tr = Point::new(r.right(), r.y);
        let br = Point::new(r.right(), r.bottom());
        let bl = Point::new(r.x, r.bottom());
        let c0 = sample_style(style, 0.0, opacity);
        let cm = sample_style(style, 0.5, opacity);
        let c1 = sample_style(style, 1.0, opacity);
        self.draw_segment(tl, tr, rad, rad, c0, cm);
        self.draw_segment(tr, br, rad, rad, cm, c1);
        self.draw_segment(br, bl, rad, rad, c1, cm);
        self.draw_segment(bl, tl, rad, rad, cm, c0);
    }

    pub fn draw_ellipse(
        &mut self,
        rect: Rect,
        line_width: f64,
        filled: bool,
        style: StrokeStyle,
        opacity: f64,
    ) {
        let r = rect.normalized();
        let rx = (r.width * 0.5).max(0.5);
        let ry = (r.height * 0.5).max(0.5);
        let center = r.center();

        if filled {
            let min_x = ((r.x - 1.0).floor() as i32).max(0);
            let max_x = ((r.right() + 1.0).ceil() as i32).min(self.width as i32 - 1);
            let min_y = ((r.y - 1.0).floor() as i32).max(0);
            let max_y = ((r.bottom() + 1.0).ceil() as i32).min(self.height as i32 - 1);
            let span = (r.width + r.height).max(1.0);
            for y in min_y..=max_y {
                for x in min_x..=max_x {
                    let px = x as f64 + 0.5;
                    let py = y as f64 + 0.5;
                    let nx = (px - center.x) / rx;
                    let ny = (py - center.y) / ry;
                    let norm = (nx * nx + ny * ny).sqrt();
                    let dist_approx = (norm - 1.0) * rx.min(ry);
                    let cov = (0.5 - dist_approx).clamp(0.0, 1.0);
                    if cov > 0.0 {
                        let t = ((px - r.x) + (py - r.y)) / span;
                        self.blend_pixel(x, y, sample_style(style, t, opacity), cov);
                    }
                }
            }
            return;
        }

        const STEPS: usize = 72;
        let rad = (line_width * 0.5).max(0.5);
        let mut pts = Vec::with_capacity(STEPS + 1);
        for i in 0..=STEPS {
            let theta = (i as f64 / STEPS as f64) * std::f64::consts::TAU;
            pts.push(Point::new(
                center.x + rx * theta.cos(),
                center.y + ry * theta.sin(),
            ));
        }
        for i in 0..STEPS {
            let t0 = i as f64 / STEPS as f64;
            let t1 = (i + 1) as f64 / STEPS as f64;
            self.draw_segment(
                pts[i],
                pts[i + 1],
                rad,
                rad,
                sample_style(style, t0, opacity),
                sample_style(style, t1, opacity),
            );
        }
    }

    pub fn draw_bitmap_text(&mut self, origin: Point, text: &str, font_size: f64, color: Rgba) {
        let px_scale = (font_size / 7.0).max(1.0);
        let line_h = font_size * 1.25;
        let advance_x = 6.0 * px_scale;
        let mut pen_y = origin.y;

        for line in text.split('\n') {
            let mut pen_x = origin.x;
            for ch in line.chars() {
                if ch == ' ' {
                    pen_x += advance_x;
                    continue;
                }
                let glyph = glyph_5x7(ch);
                for (row_idx, &bits) in glyph.iter().enumerate() {
                    for col_idx in 0..5 {
                        if (bits >> (4 - col_idx)) & 1 != 0 {
                            let rx = pen_x + (col_idx as f64) * px_scale;
                            let ry = pen_y + (row_idx as f64) * px_scale;
                            self.fill_solid_rect(
                                Rect::new(rx, ry, px_scale, px_scale),
                                color,
                            );
                        }
                    }
                }
                pen_x += advance_x;
            }
            pen_y += line_h;
        }
    }

    fn fill_solid_rect(&mut self, rect: Rect, color: Rgba) {
        let min_x = (rect.x.floor() as i32).max(0);
        let max_x = ((rect.right()).ceil() as i32).min(self.width as i32 - 1);
        let min_y = (rect.y.floor() as i32).max(0);
        let max_y = ((rect.bottom()).ceil() as i32).min(self.height as i32 - 1);
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                self.blend_pixel(x, y, color, 1.0);
            }
        }
    }
}

#[inline]
fn sample_style(style: StrokeStyle, t: f64, opacity: f64) -> Rgba {
    let base = match style {
        StrokeStyle::Solid(c) => c,
        StrokeStyle::Gradient(a, b) => a.lerp(b, t),
    };
    base.with_alpha(base.a * opacity.clamp(0.0, 1.0))
}

#[inline]
fn scale_pt(p: Point, scale: f64) -> Point {
    Point::new(p.x * scale, p.y * scale)
}

#[inline]
fn scale_rect(r: Rect, scale: f64) -> Rect {
    Rect::new(r.x * scale, r.y * scale, r.width * scale, r.height * scale)
}

pub fn render_canvas_to_buffer(
    canvas: &CanvasEngine,
    cfg: &AppConfig,
    width: u32,
    height: u32,
    scale: f64,
    backdrop: Option<RgbaBuffer>,
) -> RgbaBuffer {
    let mut buf = match backdrop {
        Some(bg) if bg.width == width && bg.height == height => bg,
        _ => RgbaBuffer::new_transparent(width, height),
    };

    if canvas.active_layer() == CanvasLayer::Whiteboard {
        let wb = cfg
            .whiteboard
            .background_color
            .with_alpha(cfg.whiteboard.background_color.a * cfg.whiteboard.opacity);
        buf.blend_full_rect(wb);
    }

    for item in canvas.active_items().iter().chain(canvas.preview_item()) {
        draw_item(&mut buf, item, scale);
    }

    buf
}

fn draw_item(buf: &mut RgbaBuffer, item: &AnnotationItem, scale: f64) {
    let opacity = item.opacity.clamp(0.0, 1.0);
    if opacity <= 0.0 {
        return;
    }
    let width = item.line_width * scale;
    match &item.kind {
        AnnotationKind::Freehand { points } => {
            draw_freehand_points(buf, points, width, item.style, opacity, scale);
        }
        AnnotationKind::Highlighter { points } => {
            draw_polyline_smooth(buf, points, width, item.style, opacity, scale);
        }
        AnnotationKind::Arrow { start, end } => {
            let s = scale_pt(*start, scale);
            let e = scale_pt(*end, scale);
            let rad = (width * 0.5).max(0.5);
            let c0 = sample_style(item.style, 0.0, opacity);
            let c1 = sample_style(item.style, 1.0, opacity);
            buf.draw_segment(s, e, rad, rad, c0, c1);
            let (lw, rw) = arrowhead_vertices(*start, *end, item.line_width);
            let slw = scale_pt(lw, scale);
            let srw = scale_pt(rw, scale);
            buf.draw_segment(slw, e, rad, rad, c1, c1);
            buf.draw_segment(srw, e, rad, rad, c1, c1);
        }
        AnnotationKind::Rectangle { rect, filled } => {
            buf.draw_rect(scale_rect(*rect, scale), width, *filled, item.style, opacity);
        }
        AnnotationKind::Circle { rect, filled } => {
            buf.draw_ellipse(scale_rect(*rect, scale), width, *filled, item.style, opacity);
        }
        AnnotationKind::Text {
            origin,
            text,
            font_size,
            ..
        } => {
            let col = sample_style(item.style, 0.0, opacity);
            buf.draw_bitmap_text(scale_pt(*origin, scale), text, *font_size * scale, col);
        }
    }
}

fn draw_freehand_points(
    buf: &mut RgbaBuffer,
    points: &[StrokePoint],
    base_width: f64,
    style: StrokeStyle,
    opacity: f64,
    scale: f64,
) {
    if points.is_empty() {
        return;
    }
    if points.len() == 1 {
        let p = points[0];
        let r = pressure_width(base_width, p.pressure) * 0.5;
        buf.draw_disc(scale_pt(p.to_point(), scale), r, sample_style(style, 0.0, opacity));
        return;
    }
    let total = (points.len() - 1) as f64;
    for i in 0..points.len() - 1 {
        let a = points[i];
        let b = points[i + 1];
        let ra = pressure_width(base_width, a.pressure) * 0.5;
        let rb = pressure_width(base_width, b.pressure) * 0.5;
        let ca = sample_style(style, i as f64 / total, opacity);
        let cb = sample_style(style, (i + 1) as f64 / total, opacity);
        buf.draw_segment(
            scale_pt(a.to_point(), scale),
            scale_pt(b.to_point(), scale),
            ra,
            rb,
            ca,
            cb,
        );
    }
}

fn draw_polyline_smooth(
    buf: &mut RgbaBuffer,
    points: &[Point],
    width: f64,
    style: StrokeStyle,
    opacity: f64,
    scale: f64,
) {
    if points.is_empty() {
        return;
    }
    let rad = (width * 0.5).max(0.5);
    if points.len() == 1 {
        buf.draw_disc(scale_pt(points[0], scale), rad, sample_style(style, 0.0, opacity));
        return;
    }
    if points.len() == 2 {
        buf.draw_segment(
            scale_pt(points[0], scale),
            scale_pt(points[1], scale),
            rad,
            rad,
            sample_style(style, 0.0, opacity),
            sample_style(style, 1.0, opacity),
        );
        return;
    }
    let mids = quadratic_midpoints(points);
    let mut poly = Vec::with_capacity(mids.len() * 4 + 2);
    poly.push(points[0]);
    let mut cur = points[0];
    for (ctrl, end) in mids {
        for s in 1..=4 {
            let t = s as f64 / 4.0;
            let u = 1.0 - t;
            let x = u * u * cur.x + 2.0 * u * t * ctrl.x + t * t * end.x;
            let y = u * u * cur.y + 2.0 * u * t * ctrl.y + t * t * end.y;
            poly.push(Point::new(x, y));
        }
        cur = end;
    }
    let total = (poly.len().saturating_sub(1)).max(1) as f64;
    for i in 0..poly.len().saturating_sub(1) {
        buf.draw_segment(
            scale_pt(poly[i], scale),
            scale_pt(poly[i + 1], scale),
            rad,
            rad,
            sample_style(style, i as f64 / total, opacity),
            sample_style(style, (i + 1) as f64 / total, opacity),
        );
    }
}

pub fn encode_png(buf: &RgbaBuffer) -> Result<Vec<u8>, String> {
    let expected = (buf.width as usize)
        .checked_mul(buf.height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| "PNG buffer dimensions overflow".to_string())?;
    if buf.pixels.len() != expected {
        return Err(format!(
            "PNG buffer length {} does not match {}x{}x4",
            buf.pixels.len(),
            buf.width,
            buf.height
        ));
    }

    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, buf.width, buf.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| format!("failed to write PNG header: {e}"))?;
        writer
            .write_image_data(&buf.pixels)
            .map_err(|e| format!("failed to encode PNG pixels: {e}"))?;
    }
    Ok(out)
}

pub fn current_timestamp_string() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}_{hour:02}-{minute:02}-{second:02}")
}

fn civil_from_days(days_since_unix_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_unix_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    (year, m as u32, d as u32)
}

pub fn unique_screenshot_path(dir: &Path, timestamp: &str) -> PathBuf {
    let first = dir.join(format!("CueMark_{timestamp}.png"));
    if !first.exists() {
        return first;
    }
    for idx in 1..10_000 {
        let candidate = dir.join(format!("CueMark_{timestamp}_{idx}.png"));
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(format!("CueMark_{timestamp}_{}.png", std::process::id()))
}

pub fn export_canvas_png(
    canvas: &CanvasEngine,
    cfg: &AppConfig,
    logical_size: Size,
    scale: f64,
    backdrop: Option<RgbaBuffer>,
) -> Result<(PathBuf, RgbaBuffer), String> {
    let s = scale.clamp(1.0, 4.0);
    let w = ((logical_size.width * s).round() as u32).max(1);
    let h = ((logical_size.height * s).round() as u32).max(1);
    let rendered = render_canvas_to_buffer(canvas, cfg, w, h, s, backdrop);
    let bytes = encode_png(&rendered)?;

    let save_dir = cfg.annotate.resolved_save_folder();
    fs::create_dir_all(&save_dir)
        .map_err(|e| format!("failed to create screenshot folder {}: {e}", save_dir.display()))?;
    let out_path = unique_screenshot_path(&save_dir, &current_timestamp_string());
    fs::write(&out_path, &bytes)
        .map_err(|e| format!("failed to write screenshot {}: {e}", out_path.display()))?;
    Ok((out_path, rendered))
}

pub fn generate_app_icon_rgba(size: u32) -> Vec<u8> {
    let mut pixels = Vec::with_capacity((size as usize) * (size as usize) * 4);
    let cx = (size.saturating_sub(1)) as f64 * 0.5;
    let cy = (size.saturating_sub(1)) as f64 * 0.5;
    let r_outer = size as f64 * 0.44;
    let r_ring_in = size as f64 * 0.30;
    let r_dot = size as f64 * 0.14;

    for y in 0..size {
        for x in 0..size {
            let dist = ((x as f64 - cx).powi(2) + (y as f64 - cy).powi(2)).sqrt();
            if dist <= r_dot {
                pixels.extend_from_slice(&[46, 134, 255, 255]);
            } else if (r_ring_in..=r_outer).contains(&dist) {
                pixels.extend_from_slice(&[255, 179, 0, 255]);
            } else if dist < r_ring_in {
                pixels.extend_from_slice(&[24, 26, 32, 235]);
            } else {
                pixels.extend_from_slice(&[0, 0, 0, 0]);
            }
        }
    }
    pixels
}

const fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'D' => [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110],
        'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
        'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100],
        'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b10000, 0b11110, 0b00001, 0b00001, 0b11110],
        '6' => [0b01110, 0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110],
        '.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100],
        ',' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00110, 0b00100, 0b01000],
        ':' => [0b00000, 0b01100, 0b01100, 0b00000, 0b01100, 0b01100, 0b00000],
        '-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        '+' => [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000],
        '/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
        '(' => [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010],
        ')' => [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000],
        '!' => [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00000, 0b00100],
        _ => [0b11111, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11111],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{Modifiers, Tool};

    fn has_ink(buf: &RgbaBuffer, x0: u32, y0: u32, x1: u32, y1: u32) -> bool {
        for y in y0.min(buf.height)..y1.min(buf.height) {
            for x in x0.min(buf.width)..x1.min(buf.width) {
                let idx = ((y as usize) * (buf.width as usize) + (x as usize)) * 4;
                if buf.pixels[idx + 3] > 10 {
                    return true;
                }
            }
        }
        false
    }

    #[test]
    fn icon_rgba_generation_has_expected_size_and_colors() {
        let icon = generate_app_icon_rgba(32);
        assert_eq!(icon.len(), 32 * 32 * 4);
        // Center pixel should be vivid blue (46, 134, 255, 255)
        let center_idx = (16 * 32 + 16) * 4;
        assert_eq!(&icon[center_idx..center_idx + 4], &[46, 134, 255, 255]);
        // Corner pixel should be transparent
        assert_eq!(&icon[0..4], &[0, 0, 0, 0]);
    }

    #[test]
    fn renders_all_primitives_and_roundtrips_png() {
        let mut cfg = AppConfig::default();
        cfg.whiteboard.background_color = Rgba::rgb(0.95, 0.96, 0.98);
        cfg.whiteboard.opacity = 1.0;

        let mut engine = CanvasEngine::new(&cfg);
        let m = Modifiers::default();

        engine.set_tool(Tool::Freehand);
        engine.pointer_down(Point::new(20.0, 20.0), 0.3, m, 0.0);
        engine.pointer_drag(Point::new(90.0, 45.0), 0.8, m);
        engine.pointer_up(Point::new(140.0, 30.0), 0.5, m, 0.0);

        engine.select_gradient_color();
        engine.set_tool(Tool::Highlighter);
        engine.pointer_down(Point::new(20.0, 90.0), 1.0, m, 0.0);
        engine.pointer_drag(Point::new(120.0, 95.0), 1.0, m);
        engine.pointer_up(Point::new(180.0, 90.0), 1.0, m, 0.0);

        engine.select_favorite_color(1);
        engine.set_tool(Tool::Arrow);
        engine.pointer_down(Point::new(20.0, 140.0), 1.0, m, 0.0);
        engine.pointer_up(Point::new(180.0, 160.0), 1.0, m, 0.0);

        engine.set_tool(Tool::Rectangle);
        engine.pointer_down(Point::new(210.0, 20.0), 1.0, m, 0.0);
        engine.pointer_up(Point::new(310.0, 80.0), 1.0, m, 0.0);

        engine.set_tool(Tool::Circle);
        let opt = Modifiers {
            option: true,
            ..m
        };
        engine.pointer_down(Point::new(210.0, 100.0), 1.0, opt, 0.0);
        engine.pointer_up(Point::new(310.0, 180.0), 1.0, opt, 0.0);

        engine.add_text(
            Point::new(20.0, 200.0),
            "CueMark".to_string(),
            Size::new(160.0, 32.0),
            m,
            0.0,
        );

        let buf = render_canvas_to_buffer(&engine, &cfg, 400, 260, 1.0, None);
        assert!(has_ink(&buf, 15, 15, 145, 55));
        assert!(has_ink(&buf, 15, 75, 185, 110));
        assert!(has_ink(&buf, 15, 130, 185, 175));
        assert!(has_ink(&buf, 205, 15, 315, 85));
        assert!(has_ink(&buf, 205, 95, 315, 185));
        assert!(has_ink(&buf, 15, 195, 160, 235));

        let png_bytes = encode_png(&buf).expect("PNG encode");
        assert!(png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));

        let decoder = png::Decoder::new(std::io::Cursor::new(&png_bytes));
        let mut reader = decoder.read_info().expect("PNG decode header");
        let mut decoded = vec![0u8; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut decoded).expect("PNG decode pixels");
        assert_eq!((info.width, info.height), (400, 260));
        assert_eq!(&decoded[..buf.pixels.len()], buf.pixels.as_slice());

        // Whiteboard tint check
        engine.set_active_layer(CanvasLayer::Whiteboard);
        let wb_buf = render_canvas_to_buffer(&engine, &cfg, 64, 64, 1.0, None);
        assert_eq!(wb_buf.pixels[3], 255);
        assert!(wb_buf.pixels[0] >= 240);
    }

    #[test]
    fn screenshot_timestamp_and_unique_path_avoid_collisions() {
        let ts = current_timestamp_string();
        assert_eq!(ts.len(), 19);
        let dir = std::env::temp_dir().join(format!("cuemark-sw-png-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let p1 = unique_screenshot_path(&dir, "2026-12-14_09-00-00");
        assert_eq!(p1.file_name().unwrap(), "CueMark_2026-12-14_09-00-00.png");
        fs::write(&p1, b"x").unwrap();

        let p2 = unique_screenshot_path(&dir, "2026-12-14_09-00-00");
        assert_eq!(p2.file_name().unwrap(), "CueMark_2026-12-14_09-00-00_1.png");

        let _ = fs::remove_dir_all(&dir);
    }
}
