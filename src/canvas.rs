use crate::config::AppConfig;
use crate::geometry::{
    Point, Rect, Size, StrokePoint, StrokeStyle, arrowhead_vertices, decimate_points,
    hit_test_ellipse, hit_test_polyline, hit_test_rect, point_to_segment_dist, snap_angle_15,
    snap_rect_aspect, snap_straight_line,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tool {
    Freehand,
    Highlighter,
    Arrow,
    Rectangle,
    Circle,
    Text,
    Eraser,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CanvasLayer {
    #[default]
    Desktop,
    Whiteboard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers {
    pub shift: bool,
    pub option: bool,
    pub control: bool,
    pub command: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ColorSlot {
    Favorite(usize),
    Gradient,
}

#[derive(Debug, Clone, PartialEq)]
pub enum AnnotationKind {
    Freehand {
        points: Vec<StrokePoint>,
    },
    Highlighter {
        points: Vec<Point>,
    },
    Arrow {
        start: Point,
        end: Point,
    },
    Rectangle {
        rect: Rect,
        filled: bool,
    },
    Circle {
        rect: Rect,
        filled: bool,
    },
    Text {
        origin: Point,
        text: String,
        font_family: String,
        font_size: f64,
        bounds: Size,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct AnnotationItem {
    pub id: u64,
    pub kind: AnnotationKind,
    pub style: StrokeStyle,
    pub line_width: f64,
    pub created_at: f64,
    pub auto_erase_at: Option<f64>,
    pub opacity: f64,
}

impl AnnotationItem {
    pub fn hit_test(&self, pt: Point, extra_tolerance: f64) -> bool {
        let half_w = self.line_width.max(1.0) * 0.5 + extra_tolerance.max(0.0);
        match &self.kind {
            AnnotationKind::Freehand { points } => {
                let pts: Vec<Point> = points.iter().map(|p| p.to_point()).collect();
                hit_test_polyline(pt, &pts, half_w)
            }
            AnnotationKind::Highlighter { points } => hit_test_polyline(pt, points, half_w),
            AnnotationKind::Arrow { start, end } => {
                if point_to_segment_dist(pt, *start, *end) <= half_w {
                    return true;
                }
                let (lw, rw) = arrowhead_vertices(*start, *end, self.line_width);
                point_to_segment_dist(pt, lw, *end) <= half_w
                    || point_to_segment_dist(pt, rw, *end) <= half_w
            }
            AnnotationKind::Rectangle { rect, filled } => hit_test_rect(pt, *rect, *filled, half_w),
            AnnotationKind::Circle { rect, filled } => hit_test_ellipse(pt, *rect, *filled, half_w),
            AnnotationKind::Text { origin, bounds, .. } => {
                let r = Rect::new(
                    origin.x,
                    origin.y,
                    bounds.width.max(24.0),
                    bounds.height.max(20.0),
                );
                r.inset(-extra_tolerance.max(0.0), -extra_tolerance.max(0.0))
                    .contains(pt)
            }
        }
    }

    pub fn translate(&mut self, dx: f64, dy: f64) {
        match &mut self.kind {
            AnnotationKind::Freehand { points } => {
                for p in points {
                    p.x += dx;
                    p.y += dy;
                }
            }
            AnnotationKind::Highlighter { points } => {
                for p in points {
                    p.x += dx;
                    p.y += dy;
                }
            }
            AnnotationKind::Arrow { start, end } => {
                *start = start.translate(dx, dy);
                *end = end.translate(dx, dy);
            }
            AnnotationKind::Rectangle { rect, .. } | AnnotationKind::Circle { rect, .. } => {
                *rect = rect.translate(dx, dy);
            }
            AnnotationKind::Text { origin, .. } => {
                *origin = origin.translate(dx, dy);
            }
        }
    }

    pub fn bounding_rect(&self) -> Rect {
        match &self.kind {
            AnnotationKind::Freehand { points } => {
                bounds_of_points(points.iter().map(|p| p.to_point()))
            }
            AnnotationKind::Highlighter { points } => bounds_of_points(points.iter().copied()),
            AnnotationKind::Arrow { start, end } => {
                let (lw, rw) = arrowhead_vertices(*start, *end, self.line_width);
                bounds_of_points([*start, *end, lw, rw].into_iter())
            }
            AnnotationKind::Rectangle { rect, .. } | AnnotationKind::Circle { rect, .. } => {
                rect.normalized()
            }
            AnnotationKind::Text { origin, bounds, .. } => {
                Rect::new(origin.x, origin.y, bounds.width, bounds.height)
            }
        }
    }
}

fn bounds_of_points(mut iter: impl Iterator<Item = Point>) -> Rect {
    let Some(first) = iter.next() else {
        return Rect::ZERO;
    };
    let mut min_x = first.x;
    let mut min_y = first.y;
    let mut max_x = first.x;
    let mut max_y = first.y;
    for p in iter {
        min_x = min_x.min(p.x);
        min_y = min_y.min(p.y);
        max_x = max_x.max(p.x);
        max_y = max_y.max(p.y);
    }
    Rect::new(min_x, min_y, max_x - min_x, max_y - min_y)
}

#[derive(Debug, Clone, PartialEq)]
pub enum CanvasCommand {
    Add {
        layer: CanvasLayer,
        index: usize,
        item: AnnotationItem,
    },
    Remove {
        layer: CanvasLayer,
        index: usize,
        item: AnnotationItem,
    },
    Move {
        layer: CanvasLayer,
        id: u64,
        dx: f64,
        dy: f64,
    },
    EditText {
        layer: CanvasLayer,
        id: u64,
        old_text: String,
        old_bounds: Size,
        new_text: String,
        new_bounds: Size,
    },
    Clear {
        layer: CanvasLayer,
        items: Vec<AnnotationItem>,
    },
}

#[derive(Debug, Clone)]
enum ActiveGesture {
    Drawing {
        anchor: Point,
        raw_points: Vec<StrokePoint>,
        preview: Box<AnnotationItem>,
        auto_erase: bool,
    },
    Moving {
        id: u64,
        last_pt: Point,
        total_dx: f64,
        total_dy: f64,
    },
    Erasing {
        last_pt: Point,
    },
}

pub const AUTO_ERASE_FADE_SECS: f64 = 0.4;

#[derive(Debug, Clone)]
pub struct CanvasEngine {
    desktop: Vec<AnnotationItem>,
    whiteboard: Vec<AnnotationItem>,
    active_layer: CanvasLayer,
    active_tool: Tool,
    color_slot: ColorSlot,
    gradient_index: usize,
    favorite_colors: [crate::geometry::Rgba; 5],
    gradient_palettes: Vec<(crate::geometry::Rgba, crate::geometry::Rgba)>,
    line_width: f64,
    highlighter_width: f64,
    highlighter_opacity: f64,
    font_family: String,
    font_size: f64,
    auto_erase: bool,
    auto_erase_delay_secs: f64,
    selected_id: Option<u64>,
    next_id: u64,
    undo_stack: Vec<CanvasCommand>,
    redo_stack: Vec<CanvasCommand>,
    gesture: Option<ActiveGesture>,
}

impl CanvasEngine {
    pub fn new(config: &AppConfig) -> Self {
        Self {
            desktop: Vec::new(),
            whiteboard: Vec::new(),
            active_layer: CanvasLayer::Desktop,
            active_tool: Tool::Freehand,
            color_slot: ColorSlot::Favorite(0),
            gradient_index: 0,
            favorite_colors: config.annotate.favorite_colors,
            gradient_palettes: config.annotate.gradient_palettes.clone(),
            line_width: config.annotate.line_width.clamp(1.0, 32.0),
            highlighter_width: config.annotate.highlighter_width.clamp(4.0, 96.0),
            highlighter_opacity: config.annotate.highlighter_opacity.clamp(0.05, 1.0),
            font_family: config.annotate.font_family.clone(),
            font_size: config.annotate.font_size.clamp(8.0, 144.0),
            auto_erase: config.annotate.auto_erase,
            auto_erase_delay_secs: config.annotate.auto_erase_delay_secs.clamp(0.2, 30.0),
            selected_id: None,
            next_id: 1,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            gesture: None,
        }
    }

    pub fn sync_config(&mut self, config: &AppConfig) {
        self.favorite_colors = config.annotate.favorite_colors;
        self.gradient_palettes = config.annotate.gradient_palettes.clone();
        if !self.gradient_palettes.is_empty() {
            self.gradient_index %= self.gradient_palettes.len();
        } else {
            self.gradient_index = 0;
        }
        self.line_width = config.annotate.line_width.clamp(1.0, 32.0);
        self.highlighter_width = config.annotate.highlighter_width.clamp(4.0, 96.0);
        self.highlighter_opacity = config.annotate.highlighter_opacity.clamp(0.05, 1.0);
        self.font_family = config.annotate.font_family.clone();
        self.font_size = config.annotate.font_size.clamp(8.0, 144.0);
        self.auto_erase = config.annotate.auto_erase;
        self.auto_erase_delay_secs = config.annotate.auto_erase_delay_secs.clamp(0.2, 30.0);
    }

    pub fn active_layer(&self) -> CanvasLayer {
        self.active_layer
    }

    pub fn set_active_layer(&mut self, layer: CanvasLayer) {
        if self.active_layer != layer {
            self.active_layer = layer;
            self.selected_id = None;
            self.gesture = None;
        }
    }

    pub fn toggle_whiteboard(&mut self) -> CanvasLayer {
        let next = match self.active_layer {
            CanvasLayer::Desktop => CanvasLayer::Whiteboard,
            CanvasLayer::Whiteboard => CanvasLayer::Desktop,
        };
        self.set_active_layer(next);
        next
    }

    pub fn items(&self, layer: CanvasLayer) -> &[AnnotationItem] {
        match layer {
            CanvasLayer::Desktop => &self.desktop,
            CanvasLayer::Whiteboard => &self.whiteboard,
        }
    }

    pub fn active_items(&self) -> &[AnnotationItem] {
        self.items(self.active_layer)
    }

    fn layer_vec_mut(&mut self, layer: CanvasLayer) -> &mut Vec<AnnotationItem> {
        match layer {
            CanvasLayer::Desktop => &mut self.desktop,
            CanvasLayer::Whiteboard => &mut self.whiteboard,
        }
    }

    pub fn active_tool(&self) -> Tool {
        self.active_tool
    }

    pub fn set_tool(&mut self, tool: Tool) {
        self.active_tool = tool;
    }

    pub fn active_color_slot(&self) -> ColorSlot {
        self.color_slot
    }

    pub fn select_favorite_color(&mut self, index: usize) {
        if index < self.favorite_colors.len() {
            self.color_slot = ColorSlot::Favorite(index);
        }
    }

    pub fn select_gradient_color(&mut self) {
        self.color_slot = ColorSlot::Gradient;
    }

    pub fn select_gradient_palette(&mut self, index: usize) {
        if !self.gradient_palettes.is_empty() {
            self.gradient_index = index % self.gradient_palettes.len();
        }
        self.color_slot = ColorSlot::Gradient;
    }

    pub fn cycle_gradient_palette(&mut self) -> usize {
        if !self.gradient_palettes.is_empty() {
            self.gradient_index = (self.gradient_index + 1) % self.gradient_palettes.len();
        }
        self.color_slot = ColorSlot::Gradient;
        self.gradient_index
    }

    pub fn gradient_index(&self) -> usize {
        self.gradient_index
    }

    pub fn active_style(&self) -> StrokeStyle {
        match self.color_slot {
            ColorSlot::Favorite(idx) => {
                let c = self
                    .favorite_colors
                    .get(idx)
                    .copied()
                    .unwrap_or(self.favorite_colors[0]);
                StrokeStyle::Solid(c)
            }
            ColorSlot::Gradient => {
                if let Some(&(a, b)) = self.gradient_palettes.get(self.gradient_index) {
                    StrokeStyle::Gradient(a, b)
                } else {
                    StrokeStyle::Solid(self.favorite_colors[0])
                }
            }
        }
    }

    pub fn line_width(&self) -> f64 {
        self.line_width
    }

    pub fn set_line_width(&mut self, width: f64) {
        self.line_width = width.clamp(1.0, 32.0);
    }

    pub fn step_line_width(&mut self, delta: f64) -> f64 {
        self.line_width = (self.line_width + delta).clamp(1.0, 32.0);
        self.line_width
    }

    pub fn font_family(&self) -> &str {
        &self.font_family
    }

    pub fn font_size(&self) -> f64 {
        self.font_size
    }

    pub fn set_font(&mut self, family: impl Into<String>, size: f64) {
        let fam = family.into();
        if !fam.trim().is_empty() {
            self.font_family = fam;
        }
        self.font_size = size.clamp(8.0, 144.0);
    }

    pub fn auto_erase(&self) -> bool {
        self.auto_erase
    }

    pub fn set_auto_erase(&mut self, enabled: bool) {
        self.auto_erase = enabled;
    }

    pub fn toggle_auto_erase(&mut self) -> bool {
        self.auto_erase = !self.auto_erase;
        self.auto_erase
    }

    #[inline]
    pub fn effective_auto_erase(&self, modifiers: Modifiers) -> bool {
        self.auto_erase ^ modifiers.control
    }

    pub fn selected_id(&self) -> Option<u64> {
        self.selected_id
    }

    pub fn clear_selection(&mut self) {
        self.selected_id = None;
    }

    pub fn preview_item(&self) -> Option<&AnnotationItem> {
        match &self.gesture {
            Some(ActiveGesture::Drawing { preview, .. }) => Some(preview),
            _ => None,
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn hit_test_top(&self, pt: Point, tolerance: f64) -> Option<u64> {
        self.active_items()
            .iter()
            .rev()
            .find(|item| item.hit_test(pt, tolerance))
            .map(|item| item.id)
    }

    pub fn hit_test_text(&self, pt: Point) -> Option<&AnnotationItem> {
        self.active_items().iter().rev().find(|item| {
            matches!(item.kind, AnnotationKind::Text { .. }) && item.hit_test(pt, 6.0)
        })
    }

    pub fn pointer_down(&mut self, pt: Point, pressure: f64, modifiers: Modifiers, now: f64) {
        self.gesture = None;

        if modifiers.command {
            if let Some(id) = self.hit_test_top(pt, 6.0) {
                self.selected_id = Some(id);
                self.gesture = Some(ActiveGesture::Moving {
                    id,
                    last_pt: pt,
                    total_dx: 0.0,
                    total_dy: 0.0,
                });
            } else {
                self.selected_id = None;
            }
            return;
        }

        self.selected_id = None;

        match self.active_tool {
            Tool::Eraser => {
                self.erase_at(pt);
                self.gesture = Some(ActiveGesture::Erasing { last_pt: pt });
            }
            Tool::Text => {
                // Text creation/editing is finalized via add_text / update_text.
            }
            Tool::Freehand => {
                let sp = StrokePoint::from_point(pt, pressure);
                let id = self.alloc_id();
                let preview = AnnotationItem {
                    id,
                    kind: AnnotationKind::Freehand { points: vec![sp] },
                    style: self.active_style(),
                    line_width: self.line_width,
                    created_at: now,
                    auto_erase_at: None,
                    opacity: 1.0,
                };
                self.gesture = Some(ActiveGesture::Drawing {
                    anchor: pt,
                    raw_points: vec![sp],
                    preview: Box::new(preview),
                    auto_erase: self.effective_auto_erase(modifiers),
                });
            }
            Tool::Highlighter => {
                let sp = StrokePoint::from_point(pt, 1.0);
                let id = self.alloc_id();
                let style = self.highlighter_style();
                let preview = AnnotationItem {
                    id,
                    kind: AnnotationKind::Highlighter { points: vec![pt] },
                    style,
                    line_width: self.highlighter_width,
                    created_at: now,
                    auto_erase_at: None,
                    opacity: 1.0,
                };
                self.gesture = Some(ActiveGesture::Drawing {
                    anchor: pt,
                    raw_points: vec![sp],
                    preview: Box::new(preview),
                    auto_erase: self.effective_auto_erase(modifiers),
                });
            }
            Tool::Arrow => {
                let id = self.alloc_id();
                let preview = AnnotationItem {
                    id,
                    kind: AnnotationKind::Arrow { start: pt, end: pt },
                    style: self.active_style(),
                    line_width: self.line_width,
                    created_at: now,
                    auto_erase_at: None,
                    opacity: 1.0,
                };
                self.gesture = Some(ActiveGesture::Drawing {
                    anchor: pt,
                    raw_points: Vec::new(),
                    preview: Box::new(preview),
                    auto_erase: self.effective_auto_erase(modifiers),
                });
            }
            Tool::Rectangle => {
                let id = self.alloc_id();
                let preview = AnnotationItem {
                    id,
                    kind: AnnotationKind::Rectangle {
                        rect: Rect::from_points(pt, pt),
                        filled: modifiers.option,
                    },
                    style: self.active_style(),
                    line_width: self.line_width,
                    created_at: now,
                    auto_erase_at: None,
                    opacity: 1.0,
                };
                self.gesture = Some(ActiveGesture::Drawing {
                    anchor: pt,
                    raw_points: Vec::new(),
                    preview: Box::new(preview),
                    auto_erase: self.effective_auto_erase(modifiers),
                });
            }
            Tool::Circle => {
                let id = self.alloc_id();
                let preview = AnnotationItem {
                    id,
                    kind: AnnotationKind::Circle {
                        rect: Rect::from_points(pt, pt),
                        filled: modifiers.option,
                    },
                    style: self.active_style(),
                    line_width: self.line_width,
                    created_at: now,
                    auto_erase_at: None,
                    opacity: 1.0,
                };
                self.gesture = Some(ActiveGesture::Drawing {
                    anchor: pt,
                    raw_points: Vec::new(),
                    preview: Box::new(preview),
                    auto_erase: self.effective_auto_erase(modifiers),
                });
            }
        }
    }

    pub fn pointer_drag(&mut self, pt: Point, pressure: f64, modifiers: Modifiers) {
        let Some(mut gesture) = self.gesture.take() else {
            return;
        };

        match &mut gesture {
            ActiveGesture::Moving {
                id,
                last_pt,
                total_dx,
                total_dy,
            } => {
                let dx = pt.x - last_pt.x;
                let dy = pt.y - last_pt.y;
                *last_pt = pt;
                if dx != 0.0 || dy != 0.0 {
                    *total_dx += dx;
                    *total_dy += dy;
                    let target_id = *id;
                    let layer = self.active_layer;
                    if let Some(item) = self
                        .layer_vec_mut(layer)
                        .iter_mut()
                        .find(|it| it.id == target_id)
                    {
                        item.translate(dx, dy);
                    }
                }
            }
            ActiveGesture::Erasing { last_pt } => {
                self.erase_segment(*last_pt, pt);
                *last_pt = pt;
            }
            ActiveGesture::Drawing {
                anchor,
                raw_points,
                preview,
                auto_erase,
            } => {
                *auto_erase = self.auto_erase ^ modifiers.control;
                match &mut preview.kind {
                    AnnotationKind::Freehand { points } => {
                        let sp = StrokePoint::from_point(pt, pressure);
                        if raw_points
                            .last()
                            .is_none_or(|last| (last.x - sp.x).hypot(last.y - sp.y) >= 0.5)
                        {
                            raw_points.push(sp);
                        }
                        if modifiers.shift {
                            let (s, e) = snap_straight_line(*anchor, pt);
                            let p0 = raw_points.first().map_or(pressure, |p| p.pressure);
                            *points = vec![
                                StrokePoint::from_point(s, p0),
                                StrokePoint::from_point(e, pressure),
                            ];
                        } else {
                            *points = raw_points.clone();
                        }
                    }
                    AnnotationKind::Highlighter { points } => {
                        let sp = StrokePoint::from_point(pt, 1.0);
                        if raw_points
                            .last()
                            .is_none_or(|last| (last.x - sp.x).hypot(last.y - sp.y) >= 0.5)
                        {
                            raw_points.push(sp);
                        }
                        if modifiers.shift {
                            let (s, e) = snap_straight_line(*anchor, pt);
                            *points = vec![s, e];
                        } else {
                            *points = raw_points.iter().map(|p| p.to_point()).collect();
                        }
                    }
                    AnnotationKind::Arrow { start, end } => {
                        *start = *anchor;
                        *end = if modifiers.shift {
                            snap_angle_15(*anchor, pt)
                        } else {
                            pt
                        };
                    }
                    AnnotationKind::Rectangle { rect, filled }
                    | AnnotationKind::Circle { rect, filled } => {
                        *rect = if modifiers.shift {
                            snap_rect_aspect(*anchor, pt)
                        } else {
                            Rect::from_points(*anchor, pt)
                        };
                        *filled = modifiers.option;
                    }
                    AnnotationKind::Text { .. } => {}
                }
            }
        }

        self.gesture = Some(gesture);
    }

    pub fn pointer_up(&mut self, pt: Point, pressure: f64, modifiers: Modifiers, now: f64) {
        if self.gesture.is_none() {
            return;
        }
        self.pointer_drag(pt, pressure, modifiers);

        let Some(gesture) = self.gesture.take() else {
            return;
        };

        match gesture {
            ActiveGesture::Moving {
                id,
                total_dx,
                total_dy,
                ..
            } => {
                if total_dx.abs() > 1e-6 || total_dy.abs() > 1e-6 {
                    self.push_command(CanvasCommand::Move {
                        layer: self.active_layer,
                        id,
                        dx: total_dx,
                        dy: total_dy,
                    });
                }
            }
            ActiveGesture::Erasing { .. } => {}
            ActiveGesture::Drawing {
                anchor,
                raw_points,
                mut preview,
                auto_erase,
            } => {
                let effective_erase = auto_erase;
                let keep = match &mut preview.kind {
                    AnnotationKind::Freehand { points } => {
                        if modifiers.shift {
                            let (s, e) = snap_straight_line(anchor, pt);
                            let p0 = raw_points.first().map_or(pressure, |p| p.pressure);
                            *points = vec![
                                StrokePoint::from_point(s, p0),
                                StrokePoint::from_point(e, pressure),
                            ];
                        } else {
                            *points = decimate_points(&raw_points, 2.5);
                        }
                        !points.is_empty()
                    }
                    AnnotationKind::Highlighter { points } => {
                        if modifiers.shift {
                            let (s, e) = snap_straight_line(anchor, pt);
                            *points = vec![s, e];
                        } else {
                            let dec = decimate_points(&raw_points, 2.5);
                            *points = dec.into_iter().map(|p| p.to_point()).collect();
                        }
                        !points.is_empty()
                    }
                    AnnotationKind::Arrow { start, end } => start.distance_to(*end) >= 2.0,
                    AnnotationKind::Rectangle { rect, .. }
                    | AnnotationKind::Circle { rect, .. } => rect.width >= 2.0 || rect.height >= 2.0,
                    AnnotationKind::Text { .. } => false,
                };

                if keep {
                    preview.created_at = now;
                    preview.auto_erase_at = if effective_erase {
                        Some(now + self.auto_erase_delay_secs)
                    } else {
                        None
                    };
                    self.commit_added_item(*preview);
                }
            }
        }
    }

    pub fn add_text(
        &mut self,
        origin: Point,
        text: String,
        bounds: Size,
        modifiers: Modifiers,
        now: f64,
    ) -> Option<u64> {
        if text.trim().is_empty() {
            return None;
        }
        let id = self.alloc_id();
        let auto_erase = self.effective_auto_erase(modifiers);
        let item = AnnotationItem {
            id,
            kind: AnnotationKind::Text {
                origin,
                text,
                font_family: self.font_family.clone(),
                font_size: self.font_size,
                bounds,
            },
            style: self.active_style(),
            line_width: self.line_width,
            created_at: now,
            auto_erase_at: if auto_erase {
                Some(now + self.auto_erase_delay_secs)
            } else {
                None
            },
            opacity: 1.0,
        };
        self.commit_added_item(item);
        Some(id)
    }

    pub fn update_text(&mut self, id: u64, new_text: String, new_bounds: Size) -> bool {
        let layer = self.active_layer;
        if new_text.trim().is_empty() {
            return self.remove_item_by_id(layer, id);
        }

        let items = self.layer_vec_mut(layer);
        let Some(item) = items.iter_mut().find(|it| it.id == id) else {
            return false;
        };

        let AnnotationKind::Text {
            text,
            bounds,
            ..
        } = &mut item.kind
        else {
            return false;
        };

        if *text == new_text && *bounds == new_bounds {
            return false;
        }

        let old_text = std::mem::replace(text, new_text.clone());
        let old_bounds = std::mem::replace(bounds, new_bounds);
        self.push_command(CanvasCommand::EditText {
            layer,
            id,
            old_text,
            old_bounds,
            new_text,
            new_bounds,
        });
        true
    }

    pub fn delete_selected(&mut self) -> bool {
        let Some(id) = self.selected_id.take() else {
            return false;
        };
        self.remove_item_by_id(self.active_layer, id)
    }

    pub fn clear(&mut self) -> bool {
        self.selected_id = None;
        self.gesture = None;
        let layer = self.active_layer;
        let items = std::mem::take(self.layer_vec_mut(layer));
        if items.is_empty() {
            return false;
        }
        self.push_command(CanvasCommand::Clear { layer, items });
        true
    }

    pub fn undo(&mut self) -> bool {
        self.gesture = None;
        let Some(cmd) = self.undo_stack.pop() else {
            return false;
        };
        match &cmd {
            CanvasCommand::Add { layer, item, .. } => {
                let vec = self.layer_vec_mut(*layer);
                if let Some(pos) = vec.iter().position(|it| it.id == item.id) {
                    vec.remove(pos);
                }
                if self.selected_id == Some(item.id) {
                    self.selected_id = None;
                }
            }
            CanvasCommand::Remove { layer, index, item } => {
                let vec = self.layer_vec_mut(*layer);
                let idx = (*index).min(vec.len());
                vec.insert(idx, item.clone());
            }
            CanvasCommand::Move { layer, id, dx, dy } => {
                if let Some(item) = self
                    .layer_vec_mut(*layer)
                    .iter_mut()
                    .find(|it| it.id == *id)
                {
                    item.translate(-*dx, -*dy);
                }
            }
            CanvasCommand::EditText {
                layer,
                id,
                old_text,
                old_bounds,
                ..
            } => {
                if let Some(item) = self
                    .layer_vec_mut(*layer)
                    .iter_mut()
                    .find(|it| it.id == *id)
                    && let AnnotationKind::Text { text, bounds, .. } = &mut item.kind
                {
                    *text = old_text.clone();
                    *bounds = *old_bounds;
                }
            }
            CanvasCommand::Clear { layer, items } => {
                *self.layer_vec_mut(*layer) = items.clone();
            }
        }
        self.redo_stack.push(cmd);
        true
    }

    pub fn redo(&mut self) -> bool {
        self.gesture = None;
        let Some(cmd) = self.redo_stack.pop() else {
            return false;
        };
        match &cmd {
            CanvasCommand::Add { layer, index, item } => {
                let vec = self.layer_vec_mut(*layer);
                let idx = (*index).min(vec.len());
                vec.insert(idx, item.clone());
            }
            CanvasCommand::Remove { layer, item, .. } => {
                let vec = self.layer_vec_mut(*layer);
                if let Some(pos) = vec.iter().position(|it| it.id == item.id) {
                    vec.remove(pos);
                }
                if self.selected_id == Some(item.id) {
                    self.selected_id = None;
                }
            }
            CanvasCommand::Move { layer, id, dx, dy } => {
                if let Some(item) = self
                    .layer_vec_mut(*layer)
                    .iter_mut()
                    .find(|it| it.id == *id)
                {
                    item.translate(*dx, *dy);
                }
            }
            CanvasCommand::EditText {
                layer,
                id,
                new_text,
                new_bounds,
                ..
            } => {
                if let Some(item) = self
                    .layer_vec_mut(*layer)
                    .iter_mut()
                    .find(|it| it.id == *id)
                    && let AnnotationKind::Text { text, bounds, .. } = &mut item.kind
                {
                    *text = new_text.clone();
                    *bounds = *new_bounds;
                }
            }
            CanvasCommand::Clear { layer, .. } => {
                self.layer_vec_mut(*layer).clear();
            }
        }
        self.undo_stack.push(cmd);
        true
    }

    /// Advances auto-erase fade animations over 0.4s ease-out and prunes faded items.
    /// Returns `true` if any item's opacity changed or any item was pruned.
    pub fn tick(&mut self, now: f64) -> bool {
        let mut changed = false;
        let selected = &mut self.selected_id;
        for vec in [&mut self.desktop, &mut self.whiteboard] {
            let mut i = 0;
            while i < vec.len() {
                let Some(erase_at) = vec[i].auto_erase_at else {
                    i += 1;
                    continue;
                };
                if now < erase_at {
                    if (vec[i].opacity - 1.0).abs() > 1e-6 {
                        vec[i].opacity = 1.0;
                        changed = true;
                    }
                    i += 1;
                    continue;
                }
                let progress = ((now - erase_at) / AUTO_ERASE_FADE_SECS).clamp(0.0, 1.0);
                if progress >= 1.0 {
                    let removed = vec.remove(i);
                    if *selected == Some(removed.id) {
                        *selected = None;
                    }
                    changed = true;
                } else {
                    // Ease-out opacity decay from 1.0 -> 0.0
                    let next_opacity = (1.0 - progress).powi(2);
                    if (vec[i].opacity - next_opacity).abs() > 1e-6 {
                        vec[i].opacity = next_opacity;
                        changed = true;
                    }
                    i += 1;
                }
            }
        }
        changed
    }

    pub fn has_active_fades(&self) -> bool {
        self.desktop
            .iter()
            .chain(self.whiteboard.iter())
            .any(|item| item.auto_erase_at.is_some())
    }

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn highlighter_style(&self) -> StrokeStyle {
        match self.active_style() {
            StrokeStyle::Solid(c) => StrokeStyle::Solid(c.with_alpha(c.a * self.highlighter_opacity)),
            StrokeStyle::Gradient(a, b) => StrokeStyle::Gradient(
                a.with_alpha(a.a * self.highlighter_opacity),
                b.with_alpha(b.a * self.highlighter_opacity),
            ),
        }
    }

    fn commit_added_item(&mut self, item: AnnotationItem) {
        let layer = self.active_layer;
        let vec = self.layer_vec_mut(layer);
        let index = vec.len();
        vec.push(item.clone());
        self.push_command(CanvasCommand::Add { layer, index, item });
    }

    fn remove_item_by_id(&mut self, layer: CanvasLayer, id: u64) -> bool {
        let vec = self.layer_vec_mut(layer);
        let Some(index) = vec.iter().position(|it| it.id == id) else {
            return false;
        };
        let item = vec.remove(index);
        if self.selected_id == Some(id) {
            self.selected_id = None;
        }
        self.push_command(CanvasCommand::Remove { layer, index, item });
        true
    }

    fn push_command(&mut self, cmd: CanvasCommand) {
        self.undo_stack.push(cmd);
        self.redo_stack.clear();
    }

    fn erase_radius(&self) -> f64 {
        (self.line_width * 2.0).max(12.0)
    }

    fn erase_at(&mut self, pt: Point) {
        let tol = self.erase_radius();
        let layer = self.active_layer;
        let mut removed = Vec::new();
        {
            let vec = self.layer_vec_mut(layer);
            let mut idx = vec.len();
            while idx > 0 {
                idx -= 1;
                if vec[idx].hit_test(pt, tol) {
                    let item = vec.remove(idx);
                    removed.push((idx, item));
                }
            }
        }
        for (index, item) in removed {
            if self.selected_id == Some(item.id) {
                self.selected_id = None;
            }
            self.push_command(CanvasCommand::Remove { layer, index, item });
        }
    }

    fn erase_segment(&mut self, a: Point, b: Point) {
        let dist = a.distance_to(b);
        let step = (self.erase_radius() * 0.5).max(4.0);
        if dist <= step {
            self.erase_at(b);
            return;
        }
        let steps = (dist / step).ceil() as usize;
        for i in 1..=steps {
            let t = i as f64 / steps as f64;
            let p = Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
            self.erase_at(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_engine() -> CanvasEngine {
        CanvasEngine::new(&AppConfig::default())
    }

    #[test]
    fn layer_isolation_and_undo_redo() {
        let mut engine = default_engine();
        let m = Modifiers::default();

        engine.pointer_down(Point::new(0.0, 0.0), 1.0, m, 1.0);
        engine.pointer_drag(Point::new(50.0, 20.0), 1.0, m);
        engine.pointer_up(Point::new(100.0, 40.0), 1.0, m, 1.1);
        assert_eq!(engine.items(CanvasLayer::Desktop).len(), 1);
        assert_eq!(engine.items(CanvasLayer::Whiteboard).len(), 0);

        engine.toggle_whiteboard();
        assert_eq!(engine.active_layer(), CanvasLayer::Whiteboard);
        engine.set_tool(Tool::Rectangle);
        engine.pointer_down(Point::new(10.0, 10.0), 1.0, m, 2.0);
        engine.pointer_up(Point::new(60.0, 60.0), 1.0, m, 2.1);
        assert_eq!(engine.items(CanvasLayer::Whiteboard).len(), 1);
        assert_eq!(engine.items(CanvasLayer::Desktop).len(), 1);

        assert!(engine.undo());
        assert_eq!(engine.items(CanvasLayer::Whiteboard).len(), 0);
        assert!(engine.redo());
        assert_eq!(engine.items(CanvasLayer::Whiteboard).len(), 1);

        assert!(engine.clear());
        assert_eq!(engine.items(CanvasLayer::Whiteboard).len(), 0);
        assert!(engine.undo());
        assert_eq!(engine.items(CanvasLayer::Whiteboard).len(), 1);
    }

    #[test]
    fn modifiers_shift_option_control_and_command() {
        let mut engine = default_engine();

        // Shift + Freehand -> exact straight 2-point line
        let shift = Modifiers {
            shift: true,
            ..Default::default()
        };
        engine.set_tool(Tool::Freehand);
        engine.pointer_down(Point::new(0.0, 0.0), 0.8, shift, 1.0);
        engine.pointer_drag(Point::new(30.0, 50.0), 0.8, shift);
        engine.pointer_up(Point::new(100.0, 25.0), 0.8, shift, 1.1);
        match &engine.active_items()[0].kind {
            AnnotationKind::Freehand { points } => {
                assert_eq!(points.len(), 2);
                assert_eq!(points[0].to_point(), Point::new(0.0, 0.0));
                assert_eq!(points[1].to_point(), Point::new(100.0, 25.0));
            }
            _ => panic!("expected freehand"),
        }

        // Shift + Option + Rectangle -> filled square
        let shift_opt = Modifiers {
            shift: true,
            option: true,
            ..Default::default()
        };
        engine.set_tool(Tool::Rectangle);
        engine.pointer_down(Point::new(10.0, 10.0), 1.0, shift_opt, 2.0);
        engine.pointer_up(Point::new(50.0, 30.0), 1.0, shift_opt, 2.1);
        match &engine.active_items()[1].kind {
            AnnotationKind::Rectangle { rect, filled } => {
                assert!(*filled);
                assert_eq!(*rect, Rect::new(10.0, 10.0, 40.0, 40.0));
            }
            _ => panic!("expected rectangle"),
        }

        // Control inverts auto_erase
        let ctrl = Modifiers {
            control: true,
            ..Default::default()
        };
        engine.set_tool(Tool::Arrow);
        engine.pointer_down(Point::new(200.0, 200.0), 1.0, ctrl, 3.0);
        engine.pointer_up(Point::new(300.0, 200.0), 1.0, ctrl, 3.1);
        assert!(engine.active_items()[2].auto_erase_at.is_some());

        // Command select, move, undo move, delete
        let cmd = Modifiers {
            command: true,
            ..Default::default()
        };
        engine.pointer_down(Point::new(25.0, 25.0), 1.0, cmd, 4.0);
        assert_eq!(engine.selected_id(), Some(engine.active_items()[1].id));
        engine.pointer_drag(Point::new(45.0, 55.0), 1.0, cmd);
        engine.pointer_up(Point::new(45.0, 55.0), 1.0, cmd, 4.1);
        match &engine.active_items()[1].kind {
            AnnotationKind::Rectangle { rect, .. } => {
                assert_eq!(*rect, Rect::new(30.0, 40.0, 40.0, 40.0));
            }
            _ => panic!("expected moved rectangle"),
        }
        assert!(engine.undo());
        match &engine.active_items()[1].kind {
            AnnotationKind::Rectangle { rect, .. } => {
                assert_eq!(*rect, Rect::new(10.0, 10.0, 40.0, 40.0));
            }
            _ => panic!("expected unmoved rectangle"),
        }
        assert!(engine.delete_selected());
        assert_eq!(engine.active_items().len(), 2);
    }

    #[test]
    fn eraser_scrub_text_editing_and_auto_erase_fade() {
        let mut engine = default_engine();
        let m = Modifiers::default();

        // Add text and edit it
        let tid = engine
            .add_text(
                Point::new(50.0, 50.0),
                "Hello".to_string(),
                Size::new(80.0, 28.0),
                m,
                1.0,
            )
            .unwrap();
        assert!(engine.update_text(tid, "CueMark".to_string(), Size::new(100.0, 28.0)));
        assert!(engine.undo());
        match &engine.active_items()[0].kind {
            AnnotationKind::Text { text, .. } => assert_eq!(text, "Hello"),
            _ => panic!("expected text"),
        }
        assert!(engine.redo());
        match &engine.active_items()[0].kind {
            AnnotationKind::Text { text, .. } => assert_eq!(text, "CueMark"),
            _ => panic!("expected edited text"),
        }

        // Eraser scrub deletes item along path
        engine.set_tool(Tool::Eraser);
        engine.pointer_down(Point::new(0.0, 60.0), 1.0, m, 2.0);
        engine.pointer_drag(Point::new(180.0, 60.0), 1.0, m);
        engine.pointer_up(Point::new(180.0, 60.0), 1.0, m, 2.1);
        assert!(engine.active_items().is_empty());

        // Auto-erase fades over 0.4s and prunes
        engine.set_auto_erase(true);
        engine.set_tool(Tool::Arrow);
        engine.pointer_down(Point::new(10.0, 10.0), 1.0, m, 10.0);
        engine.pointer_up(Point::new(100.0, 10.0), 1.0, m, 10.0);
        assert!(engine.has_active_fades());
        assert!(!engine.tick(12.0)); // delay is 2.5s -> erase_at = 12.5
        assert!(engine.tick(12.7)); // halfway through 0.4s fade
        let op = engine.active_items()[0].opacity;
        assert!(op > 0.0 && op < 1.0);
        assert!(engine.tick(12.95)); // past 12.5 + 0.4 = 12.9 -> pruned
        assert!(engine.active_items().is_empty());
        assert!(!engine.has_active_fades());
    }
}
