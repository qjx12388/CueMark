#[cfg(target_os = "macos")]
use std::path::PathBuf;

use cuemark::canvas::{AnnotationKind, CanvasEngine, CanvasLayer, ColorSlot, Modifiers, Tool};
use cuemark::config::{
    AnnotateMode, AppConfig, HoldKey, OverlayShape, ShortcutSpec, ShortcutsConfig, SpotlightShape,
};
use cuemark::cursor_state::{CursorToolsState, MouseButton};
use cuemark::geometry::{
    Point, Rect, Size, StrokePoint, StrokeStyle, appkit_global_to_flipped_local,
    arrowhead_vertices, decimate_points, hit_test_ellipse, hit_test_polyline, hit_test_rect,
    normalized_fullscreen_zoom_rect, normalized_lens_contents_rect, pressure_width,
    quadratic_midpoints, snap_angle_15, snap_rect_aspect, snap_straight_line,
};
#[cfg(target_os = "macos")]
use cuemark::geometry::Rgba;
use cuemark::software_render::{export_canvas_png, render_canvas_to_buffer};
#[cfg(target_os = "macos")]
use cuemark::platform::annotate_view::draw_canvas_in_context;
#[cfg(target_os = "macos")]
use cuemark::platform::screen_capture::capture_annotated_screenshot;
#[cfg(target_os = "macos")]
use objc2_core_foundation::{CFString, CFURL};
#[cfg(target_os = "macos")]
use objc2_core_graphics::{
    CGBitmapContextCreate, CGBitmapContextCreateImage, CGBitmapContextGetBytesPerRow,
    CGBitmapContextGetData, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo,
    CGImageByteOrderInfo,
};
#[cfg(target_os = "macos")]
use objc2_image_io::CGImageDestination;

fn mods(shift: bool, option: bool, control: bool, command: bool) -> Modifiers {
    Modifiers {
        shift,
        option,
        control,
        command,
    }
}

#[test]
fn geometry_multimonitor_and_zoom_cursor_preservation_invariants() {
    // Primary 1920x1080 at (0, 0), secondary left monitor (-1440, 120, 1440x900),
    // stacked top monitor (0, 1080, 2560x1440).
    let left_disp = Rect::new(-1440.0, 120.0, 1440.0, 900.0);
    let top_disp = Rect::new(0.0, 1080.0, 2560.0, 1440.0);

    let local_left = appkit_global_to_flipped_local(Point::new(-1000.0, 1020.0), left_disp);
    assert!((local_left.x - 440.0).abs() < 1e-9);
    assert!((local_left.y - 0.0).abs() < 1e-9);

    let local_top = appkit_global_to_flipped_local(Point::new(1280.0, 1080.0), top_disp);
    assert!((local_top.x - 1280.0).abs() < 1e-9);
    assert!((local_top.y - 1440.0).abs() < 1e-9);

    // Zero-size display guard
    let zero_lens =
        normalized_lens_contents_rect(Point::new(10.0, 10.0), Size::ZERO, Size::new(280.0, 280.0), 2.5);
    assert_eq!(zero_lens, Rect::new(0.0, 0.0, 1.0, 1.0));
    let zero_fs = normalized_fullscreen_zoom_rect(Point::new(10.0, 10.0), Size::ZERO, 2.5);
    assert_eq!(zero_fs, Rect::new(0.0, 0.0, 1.0, 1.0));

    // Full-screen zoom mathematical invariant:
    // For every normalized cursor coordinate (u, v) in [0, 1] and zoom factor z in [1.5, 8.0],
    // crop stays strictly within [0, 1] AND the cursor maps identically onto itself:
    // ((u - crop.x) / crop.width) == u, ((v - crop.y) / crop.height) == v.
    let display = Size::new(1920.0, 1080.0);
    let coords = [0.0, 0.25, 0.5, 0.75, 1.0];
    let zooms = [1.5, 2.0, 2.5, 4.0, 6.0, 8.0];
    for &u in &coords {
        for &v in &coords {
            let cursor = Point::new(u * display.width, v * display.height);
            for &z in &zooms {
                let crop = normalized_fullscreen_zoom_rect(cursor, display, z);
                assert!(crop.x >= -1e-12 && crop.y >= -1e-12);
                assert!(crop.right() <= 1.0 + 1e-12);
                assert!(crop.bottom() <= 1.0 + 1e-12);
                assert!((crop.width - 1.0 / z).abs() < 1e-9);
                assert!((crop.height - 1.0 / z).abs() < 1e-9);
                let mapped_u = (u - crop.x) / crop.width;
                let mapped_v = (v - crop.y) / crop.height;
                assert!(
                    (mapped_u - u).abs() < 1e-9,
                    "u={u}, z={z}, crop={crop:?}, mapped_u={mapped_u}"
                );
                assert!(
                    (mapped_v - v).abs() < 1e-9,
                    "v={v}, z={z}, crop={crop:?}, mapped_v={mapped_v}"
                );
            }
        }
    }

    // Lens zoom center + edge clamping
    let lens_center = normalized_lens_contents_rect(
        Point::new(500.0, 500.0),
        Size::new(1000.0, 1000.0),
        Size::new(200.0, 200.0),
        2.0,
    );
    assert!((lens_center.width - 0.1).abs() < 1e-9);
    assert!((lens_center.height - 0.1).abs() < 1e-9);
    assert!((lens_center.x - 0.45).abs() < 1e-9);
    assert!((lens_center.y - 0.45).abs() < 1e-9);

    let lens_tl = normalized_lens_contents_rect(
        Point::new(2.0, 3.0),
        Size::new(1000.0, 1000.0),
        Size::new(200.0, 200.0),
        2.0,
    );
    assert_eq!(lens_tl.x, 0.0);
    assert_eq!(lens_tl.y, 0.0);

    let lens_br = normalized_lens_contents_rect(
        Point::new(998.0, 997.0),
        Size::new(1000.0, 1000.0),
        Size::new(200.0, 200.0),
        2.0,
    );
    assert!((lens_br.right() - 1.0).abs() < 1e-9);
    assert!((lens_br.bottom() - 1.0).abs() < 1e-9);
}

#[test]
fn geometry_strokes_snaps_arrowheads_and_hit_testing() {
    let raw = vec![
        StrokePoint::new(0.0, 0.0, 0.5),
        StrokePoint::new(0.4, 0.3, 0.6),
        StrokePoint::new(5.0, 0.0, 0.8),
        StrokePoint::new(5.2, 0.1, 0.9),
        StrokePoint::new(12.0, 0.0, 1.0),
    ];
    let dec = decimate_points(&raw, 2.0);
    assert_eq!(dec.len(), 3);
    assert_eq!(dec[0], raw[0]);
    assert_eq!(dec[2], raw[4]);

    let mid = quadratic_midpoints(&[
        Point::new(0.0, 0.0),
        Point::new(10.0, 0.0),
        Point::new(20.0, 10.0),
    ]);
    assert_eq!(mid.len(), 2);
    assert_eq!(mid[0].0, Point::new(10.0, 0.0));
    assert_eq!(mid[1].1, Point::new(20.0, 10.0));

    assert!(pressure_width(10.0, 0.0) < pressure_width(10.0, 1.0));
    assert_eq!(pressure_width(0.1, 0.0), 0.2);

    let (ls, le) = snap_straight_line(Point::new(1.0, 2.0), Point::new(9.0, 7.0));
    assert_eq!(ls, Point::new(1.0, 2.0));
    assert_eq!(le, Point::new(9.0, 7.0));

    let snapped_15 = snap_angle_15(Point::ZERO, Point::new(100.0, 26.0));
    let angle_deg = snapped_15.y.atan2(snapped_15.x).to_degrees();
    assert!((angle_deg - 15.0).abs() < 1e-6);

    let sq = snap_rect_aspect(Point::new(100.0, 100.0), Point::new(60.0, 20.0));
    assert_eq!(sq, Rect::new(20.0, 20.0, 80.0, 80.0));

    let (lw, rw) = arrowhead_vertices(Point::new(0.0, 0.0), Point::new(100.0, 0.0), 4.0);
    assert!((lw.x - rw.x).abs() < 1e-9);
    assert!((lw.y + rw.y).abs() < 1e-9);
    assert!(lw.x < 100.0 && lw.y > 0.0);

    assert!(hit_test_polyline(
        Point::new(50.0, 3.0),
        &[Point::new(0.0, 0.0), Point::new(100.0, 0.0)],
        4.0
    ));
    assert!(!hit_test_polyline(
        Point::new(50.0, 10.0),
        &[Point::new(0.0, 0.0), Point::new(100.0, 0.0)],
        4.0
    ));

    let box_rect = Rect::new(100.0, 100.0, 120.0, 80.0);
    assert!(!hit_test_rect(Point::new(160.0, 140.0), box_rect, false, 4.0));
    assert!(hit_test_rect(Point::new(160.0, 140.0), box_rect, true, 4.0));
    assert!(hit_test_rect(Point::new(100.0, 140.0), box_rect, false, 4.0));

    assert!(!hit_test_ellipse(Point::new(160.0, 140.0), box_rect, false, 4.0));
    assert!(hit_test_ellipse(Point::new(160.0, 140.0), box_rect, true, 4.0));
    assert!(hit_test_ellipse(Point::new(220.0, 140.0), box_rect, false, 4.0));
}

#[test]
fn canvas_all_tools_modifiers_undo_redo_layers_and_auto_erase() {
    let mut cfg = AppConfig::default();
    cfg.annotate.auto_erase = false;
    cfg.annotate.auto_erase_delay_secs = 2.0;

    let mut engine = CanvasEngine::new(&cfg);
    assert_eq!(engine.active_layer(), CanvasLayer::Desktop);

    // 1. Favorite colors & gradient cycling
    engine.select_favorite_color(2);
    assert_eq!(engine.active_color_slot(), ColorSlot::Favorite(2));
    assert_eq!(
        engine.active_style(),
        StrokeStyle::Solid(cfg.annotate.favorite_colors[2])
    );
    engine.select_gradient_color();
    let g0 = engine.active_style();
    assert!(matches!(g0, StrokeStyle::Gradient(_, _)));
    engine.cycle_gradient_palette();
    let g1 = engine.active_style();
    assert_ne!(g0, g1);

    // Line width stepping & clamping
    assert_eq!(engine.step_line_width(100.0), 32.0);
    assert_eq!(engine.step_line_width(-100.0), 1.0);
    engine.set_line_width(6.0);

    // 2. Freehand with Shift straight line + Control auto-erase inversion (false -> true)
    engine.set_tool(Tool::Freehand);
    engine.pointer_down(
        Point::new(20.0, 20.0),
        0.5,
        mods(true, false, true, false),
        0.0,
    );
    engine.pointer_drag(Point::new(120.0, 80.0), 0.9, mods(true, false, true, false));
    assert!(engine.preview_item().is_some());
    engine.pointer_up(Point::new(200.0, 20.0), 0.8, mods(true, false, true, false), 0.0);
    assert_eq!(engine.active_items().len(), 1);
    assert_eq!(engine.active_items()[0].auto_erase_at, Some(2.0));
    if let AnnotationKind::Freehand { points } = &engine.active_items()[0].kind {
        assert_eq!(points.len(), 2);
        assert_eq!(points[0].to_point(), Point::new(20.0, 20.0));
        assert_eq!(points[1].to_point(), Point::new(200.0, 20.0));
    } else {
        panic!("expected freehand stroke");
    }

    // 3. Control inversion when auto_erase == true (true -> false)
    engine.set_auto_erase(true);
    engine.select_favorite_color(0);
    engine.set_tool(Tool::Highlighter);
    engine.pointer_down(
        Point::new(50.0, 100.0),
        1.0,
        mods(false, false, true, false),
        0.0,
    );
    engine.pointer_drag(
        Point::new(250.0, 100.0),
        1.0,
        mods(false, false, true, false),
    );
    engine.pointer_up(
        Point::new(250.0, 100.0),
        1.0,
        mods(false, false, true, false),
        0.0,
    );
    assert_eq!(engine.active_items().len(), 2);
    assert_eq!(engine.active_items()[1].auto_erase_at, None);
    engine.set_auto_erase(false);

    // 4. Arrow (with Shift 15-degree snap), Option-filled Rectangle & Circle, and Text
    engine.set_tool(Tool::Arrow);
    engine.pointer_down(Point::new(40.0, 200.0), 1.0, mods(true, false, false, false), 0.0);
    engine.pointer_up(Point::new(240.0, 205.0), 1.0, mods(true, false, false, false), 0.0);
    assert!(matches!(engine.active_items()[2].kind, AnnotationKind::Arrow { .. }));

    engine.set_tool(Tool::Rectangle);
    engine.pointer_down(
        Point::new(300.0, 100.0),
        1.0,
        mods(true, true, false, false),
        0.0,
    );
    engine.pointer_up(
        Point::new(420.0, 180.0),
        1.0,
        mods(true, true, false, false),
        0.0,
    );
    match engine.active_items()[3].kind {
        AnnotationKind::Rectangle { rect, filled } => {
            assert!(filled);
            assert_eq!(rect.width, rect.height);
            assert_eq!(rect.width, 120.0);
        }
        _ => panic!("expected filled square"),
    }

    engine.set_tool(Tool::Circle);
    engine.pointer_down(
        Point::new(500.0, 100.0),
        1.0,
        mods(false, true, false, false),
        0.0,
    );
    engine.pointer_up(
        Point::new(620.0, 200.0),
        1.0,
        mods(false, true, false, false),
        0.0,
    );
    assert!(matches!(
        engine.active_items()[4].kind,
        AnnotationKind::Circle { filled: true, .. }
    ));

    let text_id = engine
        .add_text(
            Point::new(100.0, 320.0),
            "Hello".to_string(),
            Size::new(90.0, 30.0),
            Modifiers::default(),
            0.0,
        )
        .unwrap();
    assert!(engine.update_text(text_id, "Hello CueMark".to_string(), Size::new(160.0, 30.0)));
    assert_eq!(engine.active_items().len(), 6);

    // 5. Command select + move + delete + undo/redo
    engine.pointer_down(
        Point::new(360.0, 150.0),
        1.0,
        mods(false, false, false, true),
        0.0,
    );
    let moved_id = engine.selected_id().expect("filled square should select");
    engine.pointer_drag(
        Point::new(390.0, 190.0),
        1.0,
        mods(false, false, false, true),
    );
    engine.pointer_up(
        Point::new(390.0, 190.0),
        1.0,
        mods(false, false, false, true),
        0.0,
    );
    let moved_rect = engine
        .active_items()
        .iter()
        .find(|i| i.id == moved_id)
        .unwrap()
        .bounding_rect();
    assert_eq!(moved_rect, Rect::new(330.0, 140.0, 120.0, 120.0));

    assert!(engine.undo());
    let restored_rect = engine
        .active_items()
        .iter()
        .find(|i| i.id == moved_id)
        .unwrap()
        .bounding_rect();
    assert_eq!(restored_rect, Rect::new(300.0, 100.0, 120.0, 120.0));
    assert!(engine.redo());

    assert!(engine.delete_selected());
    assert_eq!(engine.active_items().len(), 5);
    assert!(engine.undo());
    assert_eq!(engine.active_items().len(), 6);

    // 6. Eraser scrub removes touched items without removing untouched items
    engine.set_tool(Tool::Eraser);
    engine.pointer_down(Point::new(560.0, 150.0), 1.0, Modifiers::default(), 0.0);
    engine.pointer_up(Point::new(560.0, 150.0), 1.0, Modifiers::default(), 0.0);
    assert_eq!(engine.active_items().len(), 5);

    // 7. Clear All -> Undo restores -> Redo clears
    let count_before_clear = engine.active_items().len();
    assert!(engine.clear());
    assert!(engine.active_items().is_empty());
    assert!(engine.undo());
    assert_eq!(engine.active_items().len(), count_before_clear);
    assert!(engine.redo());
    assert!(engine.active_items().is_empty());
    assert!(engine.undo());

    // 8. Whiteboard layer isolation
    assert_eq!(engine.toggle_whiteboard(), CanvasLayer::Whiteboard);
    assert!(engine.active_items().is_empty());
    engine.set_tool(Tool::Rectangle);
    engine.pointer_down(Point::new(10.0, 10.0), 1.0, Modifiers::default(), 0.0);
    engine.pointer_up(Point::new(80.0, 80.0), 1.0, Modifiers::default(), 0.0);
    assert_eq!(engine.items(CanvasLayer::Whiteboard).len(), 1);
    assert_eq!(engine.items(CanvasLayer::Desktop).len(), count_before_clear);
    engine.clear();
    assert_eq!(engine.toggle_whiteboard(), CanvasLayer::Desktop);
    assert_eq!(engine.active_items().len(), count_before_clear);

    // 9. Auto-erase fade timeline on the first item (auto_erase_at = 2.0)
    assert!(engine.has_active_fades());
    assert!(!engine.tick(1.5));
    assert!((engine.active_items()[0].opacity - 1.0).abs() < 1e-9);
    assert!(engine.tick(2.2));
    let mid_opacity = engine.active_items()[0].opacity;
    assert!(mid_opacity > 0.0 && mid_opacity < 1.0);
    assert!(engine.tick(2.41));
    assert!(!engine.has_active_fades());
    assert_eq!(engine.active_items().len(), count_before_clear - 1);
}

#[test]
fn cursor_state_full_lifecycle_and_clamping() {
    let mut cfg = AppConfig::default();
    cfg.cursor_highlight.hide_when_inactive = true;
    cfg.cursor_highlight.inactive_timeout_secs = 2.0;
    cfg.spotlight.hide_when_inactive = true;
    cfg.spotlight.inactive_timeout_secs = 3.0;
    cfg.zoom.default_full_screen = false;
    cfg.zoom.zoom_level = 2.5;

    let mut st = CursorToolsState::new(&cfg);
    assert!(!st.any_session_active());
    assert!(!st.needs_timer());

    // Highlight toggle, click ripples, idle fade, wake-on-move, show_only_on_clicks
    assert!(st.toggle_highlight(0.0, &cfg));
    assert!(st.any_session_active());
    assert!(st.needs_timer());

    st.on_mouse_click(Point::new(100.0, 200.0), MouseButton::Left, 0.1, &cfg);
    st.on_mouse_click(Point::new(110.0, 210.0), MouseButton::Right, 0.15, &cfg);
    assert_eq!(st.ripples.len(), 2);

    st.tick(0.3, &cfg);
    assert!(!st.ripples.is_empty());
    st.tick(0.61, &cfg);
    assert!(st.ripples.is_empty());

    st.tick(2.5, &cfg);
    assert_eq!(st.highlight_opacity, 0.0);

    st.on_mouse_move(Point::new(300.0, 300.0), 2.6);
    st.tick(2.9, &cfg);
    assert_eq!(st.highlight_opacity, 1.0);

    cfg.cursor_highlight.show_only_on_clicks = true;
    st.tick(3.3, &cfg);
    assert_eq!(st.highlight_opacity, 0.0);
    st.toggle_highlight(3.4, &cfg);

    // Spotlight toggle, idle fade, and size bounds
    assert!(st.toggle_spotlight(4.0, &cfg));
    st.step_active_size(10_000.0);
    assert_eq!(st.spotlight_size, 900.0);
    st.step_active_size(-10_000.0);
    assert_eq!(st.spotlight_size, 60.0);
    st.tick(7.5, &cfg);
    assert_eq!(st.spotlight_opacity, 0.0);
    st.toggle_spotlight(7.6, &cfg);

    // Zoom toggle, full-screen toggle, zoom level bounds, HUD visibility expiry
    assert!(st.toggle_zoom(8.0, &cfg));
    assert!(!st.zoom_full_screen);
    assert!(st.toggle_full_screen_zoom());
    assert!(st.is_zoom_hud_visible(8.1));
    assert_eq!(st.step_zoom_level_at(100.0, 8.2), 8.0);
    assert_eq!(st.step_zoom_level_at(-100.0, 8.3), 1.5);
    assert!(st.is_zoom_hud_visible(8.8));
    assert!(st.is_zoom_hud_visible(9.5));
    assert!(!st.is_zoom_hud_visible(9.75));

    st.toggle_zoom(9.8, &cfg);
    assert!(!st.any_session_active());
}

#[test]
fn config_toml_resilience_lens_shape_and_shortcuts() {
    let dir = std::env::temp_dir().join(format!("cuemark-integ-cfg-{}", std::process::id()));
    let path = dir.join("config.toml");

    let mut cfg = AppConfig::default();
    cfg.general.launch_at_login = true;
    cfg.general.show_in_dock = true;
    cfg.annotate.mode = AnnotateMode::Interactive;
    cfg.annotate.hold_key = HoldKey::CapsLock;
    cfg.cursor_highlight.shape = OverlayShape::Rhombus;
    cfg.spotlight.shape = SpotlightShape::Squircle;
    cfg.zoom.lens_shape = SpotlightShape::Rectangle;
    cfg.zoom.default_full_screen = true;
    cfg.zoom.zoom_level = 4.25;
    cfg.shortcuts.tool_arrow = ShortcutSpec::new("F5", false, false, true, false);

    cfg.save_to(&path).unwrap();
    let loaded = AppConfig::load_from(&path).unwrap();
    assert_eq!(loaded, cfg);
    assert_eq!(loaded.zoom.lens_shape, SpotlightShape::Rectangle);
    assert!(loaded.shortcuts.tool_arrow.matches_key("f5", false, false, true, false));
    assert_eq!(loaded.shortcuts.tool_arrow.display_label(), "⇧F5");

    // Empty presets & out-of-range fields sanitize cleanly
    let raw = r#"
[annotate]
line_width = -5.0
highlighter_opacity = 5.0

[whiteboard]
opacity = -2.0
presets = []

[zoom]
zoom_level = 99.0
"#;
    let parsed: AppConfig = toml::from_str(raw).unwrap();
    let clean = parsed.sanitized();
    assert_eq!(clean.annotate.line_width, 1.0);
    assert_eq!(clean.annotate.highlighter_opacity, 1.0);
    assert_eq!(clean.whiteboard.opacity, 0.0);
    assert_eq!(clean.whiteboard.presets.len(), 3);
    assert_eq!(clean.zoom.zoom_level, 8.0);

    // Intra-scope conflict detection in Global, Session, and Annotate scopes
    let mut sc = ShortcutsConfig::default();
    assert!(sc.conflicts().is_empty());
    sc.zoom_out = sc.zoom_in.clone();
    sc.tool_circle = sc.tool_rectangle.clone();
    let conflicts = sc.conflicts();
    assert_eq!(conflicts.len(), 2);

    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(target_os = "macos")]
#[test]
fn coregraphics_renders_all_primitives_and_exports_valid_png() {
    let mut cfg = AppConfig::default();
    cfg.annotate.copy_screenshot_to_clipboard = false;
    cfg.annotate.font_family = "SF Pro".to_string();
    cfg.annotate.font_size = 24.0;

    let preview_dir = std::env::var("CUEMARK_PREVIEW_DIR")
        .ok()
        .map(PathBuf::from);
    let temp_dir = std::env::temp_dir().join(format!("cuemark-render-test-{}", std::process::id()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    cfg.annotate.save_folder = temp_dir.clone();

    let mut engine = CanvasEngine::new(&cfg);

    // 1. Pressure-varied Freehand (favorite color 0: red)
    engine.set_tool(Tool::Freehand);
    engine.select_favorite_color(0);
    engine.set_line_width(6.0);
    engine.pointer_down(Point::new(40.0, 50.0), 0.3, Modifiers::default(), 0.0);
    engine.pointer_drag(Point::new(110.0, 90.0), 0.8, Modifiers::default());
    engine.pointer_drag(Point::new(190.0, 55.0), 1.0, Modifiers::default());
    engine.pointer_up(Point::new(250.0, 95.0), 0.6, Modifiers::default(), 0.0);

    // 2. Gradient Freehand
    engine.select_gradient_color();
    engine.pointer_down(Point::new(40.0, 140.0), 1.0, Modifiers::default(), 0.0);
    engine.pointer_drag(Point::new(140.0, 120.0), 1.0, Modifiers::default());
    engine.pointer_up(Point::new(250.0, 160.0), 1.0, Modifiers::default(), 0.0);

    // 3. Highlighter (favorite color 3: yellow/amber)
    engine.set_tool(Tool::Highlighter);
    engine.select_favorite_color(3);
    engine.pointer_down(Point::new(40.0, 220.0), 1.0, Modifiers::default(), 0.0);
    engine.pointer_up(Point::new(260.0, 220.0), 1.0, Modifiers::default(), 0.0);

    // 4. Solid Arrow & Gradient Arrow
    engine.set_tool(Tool::Arrow);
    engine.select_favorite_color(1);
    engine.pointer_down(Point::new(320.0, 60.0), 1.0, Modifiers::default(), 0.0);
    engine.pointer_up(Point::new(500.0, 120.0), 1.0, Modifiers::default(), 0.0);
    engine.select_gradient_color();
    engine.pointer_down(Point::new(320.0, 150.0), 1.0, Modifiers::default(), 0.0);
    engine.pointer_up(Point::new(500.0, 190.0), 1.0, Modifiers::default(), 0.0);

    // 5. Unfilled Rectangle & Option-filled Rectangle
    engine.set_tool(Tool::Rectangle);
    engine.select_favorite_color(2);
    engine.pointer_down(Point::new(540.0, 40.0), 1.0, Modifiers::default(), 0.0);
    engine.pointer_up(Point::new(660.0, 130.0), 1.0, Modifiers::default(), 0.0);
    engine.pointer_down(
        Point::new(540.0, 160.0),
        1.0,
        mods(false, true, false, false),
        0.0,
    );
    engine.pointer_up(
        Point::new(660.0, 250.0),
        1.0,
        mods(false, true, false, false),
        0.0,
    );

    // 6. Unfilled Circle & Option-filled Circle
    engine.set_tool(Tool::Circle);
    engine.select_favorite_color(4);
    engine.pointer_down(Point::new(40.0, 280.0), 1.0, Modifiers::default(), 0.0);
    engine.pointer_up(Point::new(160.0, 390.0), 1.0, Modifiers::default(), 0.0);
    engine.select_gradient_color();
    engine.pointer_down(
        Point::new(190.0, 280.0),
        1.0,
        mods(false, true, false, false),
        0.0,
    );
    engine.pointer_up(
        Point::new(310.0, 390.0),
        1.0,
        mods(false, true, false, false),
        0.0,
    );

    // 7. Multi-line SF Pro + SF Mono Text with CJK & emoji + active Selection Box
    engine.select_favorite_color(0);
    engine.add_text(
        Point::new(350.0, 280.0),
        "CueMark 演示 🎯\nLine 2 SF Pro".to_string(),
        Size::new(260.0, 64.0),
        Modifiers::default(),
        0.0,
    );
    engine.set_font("SF Mono", 18.0);
    engine.select_favorite_color(1);
    engine.add_text(
        Point::new(350.0, 365.0),
        "fn main() -> CueMark".to_string(),
        Size::new(250.0, 28.0),
        Modifiers::default(),
        0.0,
    );
    // Select the unfilled rectangle so draw_selection_box renders too
    engine.pointer_down(Point::new(540.0, 80.0), 1.0, mods(false, false, false, true), 0.0);
    engine.pointer_up(Point::new(540.0, 80.0), 1.0, mods(false, false, false, true), 0.0);
    assert!(engine.selected_id().is_some());

    // Render Desktop annotations into Retina 1600x1000 bitmap (800x500 logical @ 2x)
    let logical = Size::new(800.0, 500.0);
    let scale = 2.0;
    let (pixels, bpr, desktop_img) = render_offscreen(logical, scale, None, |ctx| {
        draw_canvas_in_context(ctx, logical, &engine, &cfg);
    });

    // Every primitive region must contain painted non-transparent pixels
    let regions = [
        ("freehand_solid", 30, 35, 265, 110),
        ("freehand_gradient", 30, 110, 265, 175),
        ("highlighter", 30, 200, 270, 240),
        ("arrows", 310, 45, 515, 205),
        ("rectangles_and_sel", 525, 30, 675, 265),
        ("circles", 30, 270, 320, 400),
        ("text_sf_pro_cjk", 345, 275, 620, 355),
        ("text_sf_mono", 345, 360, 610, 405),
    ];
    for (name, x0, y0, x1, y1) in regions {
        assert!(
            region_has_ink(&pixels, bpr, x0 * 2, y0 * 2, x1 * 2, y1 * 2),
            "expected rendered ink in region {name}"
        );
    }

    if let Some(ref dir) = preview_dir {
        std::fs::create_dir_all(dir).unwrap();
        let (_p, _b, dark_preview_img) =
            render_offscreen(logical, scale, Some(Rgba::rgb(0.11, 0.12, 0.15)), |ctx| {
                draw_canvas_in_context(ctx, logical, &engine, &cfg);
            });
        write_png(&dark_preview_img, &dir.join("render_desktop_preview.png"));
        let _ = desktop_img;
    }

    // Whiteboard preset background accuracy checks (Whiteboard layer, empty items)
    for (preset_idx, expected_rgba) in [(0, (255u8, 255u8, 255u8, 255u8)), (1, (20, 20, 22, 255))] {
        cfg.whiteboard.background_color = cfg.whiteboard.presets[preset_idx].color;
        cfg.whiteboard.opacity = 1.0;
        engine.set_active_layer(CanvasLayer::Whiteboard);
        let (wb_px, wb_bpr, _) = render_offscreen(Size::new(200.0, 200.0), 1.0, None, |ctx| {
            draw_canvas_in_context(ctx, Size::new(200.0, 200.0), &engine, &cfg);
        });
        let bgra = read_pixel_bgra(&wb_px, wb_bpr, 100, 100);
        assert!(
            (bgra[2] as i16 - expected_rgba.0 as i16).abs() <= 2
                && (bgra[1] as i16 - expected_rgba.1 as i16).abs() <= 2
                && (bgra[0] as i16 - expected_rgba.2 as i16).abs() <= 2
                && (bgra[3] as i16 - expected_rgba.3 as i16).abs() <= 2,
            "preset {preset_idx} bgra={bgra:?}, expected rgba={expected_rgba:?}"
        );
    }

    // Chalk Green #1E3A2F at 80% opacity -> premultiplied BGRA check + export via capture_annotated_screenshot
    cfg.whiteboard.background_color = cfg.whiteboard.presets[2].color;
    cfg.whiteboard.opacity = 0.8;
    engine.select_favorite_color(3);
    engine.set_tool(Tool::Rectangle);
    engine.pointer_down(
        Point::new(80.0, 80.0),
        1.0,
        mods(false, true, false, false),
        0.0,
    );
    engine.pointer_up(
        Point::new(320.0, 220.0),
        1.0,
        mods(false, true, false, false),
        0.0,
    );
    engine.add_text(
        Point::new(100.0, 280.0),
        "Chalkboard Diagram".to_string(),
        Size::new(240.0, 32.0),
        Modifiers::default(),
        0.0,
    );

    let exported_path = capture_annotated_screenshot(0, logical, scale, &cfg, true, |ctx| {
        draw_canvas_in_context(ctx, logical, &engine, &cfg);
    })
    .unwrap();
    let png_bytes = std::fs::read(&exported_path).unwrap();
    assert!(png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    let (w, h) = parse_png_ihdr_dimensions(&png_bytes).expect("valid PNG IHDR");
    assert_eq!((w, h), (1600, 1000));

    let (cg_px, cg_bpr, cg_img) = render_offscreen(logical, scale, None, |ctx| {
        draw_canvas_in_context(ctx, logical, &engine, &cfg);
    });
    let sample_bgra = read_pixel_bgra(&cg_px, cg_bpr, 1500, 900);
    // 0x1E * 0.8 = 24, 0x3A * 0.8 = 46.4, 0x2F * 0.8 = 37.6, alpha = 204
    assert!((sample_bgra[2] as i16 - 24).abs() <= 3);
    assert!((sample_bgra[1] as i16 - 46).abs() <= 3);
    assert!((sample_bgra[0] as i16 - 38).abs() <= 3);
    assert!((sample_bgra[3] as i16 - 204).abs() <= 2);

    if let Some(ref dir) = preview_dir {
        write_png(&cg_img, &dir.join("render_whiteboard_preview.png"));
    }

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[cfg(target_os = "macos")]
fn render_offscreen<F>(
    logical_size: Size,
    scale: f64,
    backdrop: Option<Rgba>,
    draw_fn: F,
) -> (Vec<u8>, usize, objc2_core_foundation::CFRetained<CGImage>)
where
    F: FnOnce(&CGContext),
{
    let w_px = (logical_size.width * scale).round() as usize;
    let h_px = (logical_size.height * scale).round() as usize;
    let cs = CGColorSpace::new_device_rgb().unwrap();
    let bitmap_info =
        CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0;

    let ctx = unsafe {
        CGBitmapContextCreate(
            std::ptr::null_mut(),
            w_px,
            h_px,
            8,
            w_px * 4,
            Some(&cs),
            bitmap_info,
        )
    }
    .unwrap();

    if let Some(bg) = backdrop {
        CGContext::set_rgb_fill_color(Some(&ctx), bg.r, bg.g, bg.b, bg.a);
        CGContext::fill_rect(
            Some(&ctx),
            objc2_core_foundation::CGRect::new(
                objc2_core_foundation::CGPoint::ZERO,
                objc2_core_foundation::CGSize::new(w_px as f64, h_px as f64),
            ),
        );
    }

    CGContext::save_g_state(Some(&ctx));
    CGContext::translate_ctm(Some(&ctx), 0.0, h_px as f64);
    CGContext::scale_ctm(Some(&ctx), scale, -scale);
    draw_fn(&ctx);
    CGContext::restore_g_state(Some(&ctx));

    let img = CGBitmapContextCreateImage(Some(&ctx)).unwrap();
    let bpr = CGBitmapContextGetBytesPerRow(Some(&ctx));
    let data_ptr = CGBitmapContextGetData(Some(&ctx)) as *const u8;
    assert!(!data_ptr.is_null());
    let pixels = unsafe { std::slice::from_raw_parts(data_ptr, bpr * h_px) }.to_vec();
    (pixels, bpr, img)
}

#[cfg(target_os = "macos")]
fn read_pixel_bgra(pixels: &[u8], bpr: usize, x: usize, y: usize) -> [u8; 4] {
    let off = y * bpr + x * 4;
    [pixels[off], pixels[off + 1], pixels[off + 2], pixels[off + 3]]
}

#[cfg(target_os = "macos")]
fn region_has_ink(pixels: &[u8], bpr: usize, x0: usize, y0: usize, x1: usize, y1: usize) -> bool {
    for y in y0..y1 {
        for x in x0..x1 {
            let px = read_pixel_bgra(pixels, bpr, x, y);
            if px[3] > 10 {
                return true;
            }
        }
    }
    false
}

#[cfg(target_os = "macos")]
fn parse_png_ihdr_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let w = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
    let h = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
    Some((w, h))
}

#[cfg(target_os = "macos")]
fn write_png(image: &CGImage, path: &std::path::Path) {
    let url = CFURL::from_file_path(path).unwrap();
    let png_type = CFString::from_str("public.png");
    let dest = unsafe { CGImageDestination::with_url(&url, &png_type, 1, None) }.unwrap();
    unsafe {
        dest.add_image(image, None);
        assert!(dest.finalize());
    }
}

#[test]
fn software_renderer_draws_all_primitives_and_exports_valid_png() {
    let temp_dir = std::env::temp_dir().join(format!(
        "cuemark-sw-integration-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);

    let mut cfg = AppConfig::default();
    cfg.annotate.save_folder = temp_dir.clone();
    cfg.annotate.copy_screenshot_to_clipboard = false;

    let mut engine = CanvasEngine::new(&cfg);
    engine.set_tool(Tool::Freehand);
    engine.select_favorite_color(0);
    engine.pointer_down(Point::new(40.0, 40.0), 0.3, Modifiers::default(), 0.0);
    engine.pointer_drag(Point::new(150.0, 75.0), 0.9, Modifiers::default());
    engine.pointer_up(Point::new(240.0, 50.0), 0.5, Modifiers::default(), 0.0);

    engine.set_tool(Tool::Highlighter);
    engine.select_gradient_color();
    engine.pointer_down(Point::new(40.0, 130.0), 1.0, Modifiers::default(), 0.0);
    engine.pointer_drag(Point::new(180.0, 135.0), 1.0, Modifiers::default());
    engine.pointer_up(Point::new(260.0, 130.0), 1.0, Modifiers::default(), 0.0);

    engine.set_tool(Tool::Arrow);
    engine.select_favorite_color(1);
    engine.pointer_down(Point::new(300.0, 60.0), 1.0, Modifiers::default(), 0.0);
    engine.pointer_up(Point::new(480.0, 120.0), 1.0, Modifiers::default(), 0.0);

    engine.set_tool(Tool::Rectangle);
    engine.select_favorite_color(2);
    engine.pointer_down(Point::new(500.0, 40.0), 1.0, Modifiers::default(), 0.0);
    engine.pointer_up(Point::new(620.0, 130.0), 1.0, Modifiers::default(), 0.0);

    engine.set_tool(Tool::Circle);
    engine.select_favorite_color(4);
    engine.pointer_down(Point::new(50.0, 210.0), 1.0, mods(false, true, false, false), 0.0);
    engine.pointer_up(Point::new(170.0, 320.0), 1.0, mods(false, true, false, false), 0.0);

    engine.add_text(
        Point::new(260.0, 230.0),
        "CueMark Cross-Platform".to_string(),
        Size::new(260.0, 40.0),
        Modifiers::default(),
        0.0,
    );

    let logical = Size::new(720.0, 400.0);
    let buf = render_canvas_to_buffer(&engine, &cfg, 720, 400, 1.0, None);
    assert_eq!(buf.pixels.len(), 720 * 400 * 4);

    engine.set_active_layer(CanvasLayer::Whiteboard);
    cfg.whiteboard.background_color = cfg.whiteboard.presets[2].color;
    cfg.whiteboard.opacity = 0.8;
    let (path, exported_buf) = export_canvas_png(&engine, &cfg, logical, 2.0, None).unwrap();
    assert_eq!((exported_buf.width, exported_buf.height), (1440, 800));
    let raw = std::fs::read(&path).unwrap();
    assert!(raw.starts_with(b"\x89PNG\r\n\x1a\n"));

    let decoder = png::Decoder::new(std::io::Cursor::new(&raw));
    let reader = decoder.read_info().unwrap();
    assert_eq!((reader.info().width, reader.info().height), (1440, 800));

    let _ = std::fs::remove_dir_all(&temp_dir);
}
