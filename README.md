# CueMark

**English** | [简体中文](README.zh-CN.md) | [日本語](README.ja.md) | [Español](README.es.md) | [العربية](README.ar.md)

**CueMark** (`dev.cuemark.app`) is a native macOS presentation and screen-annotation utility written in Rust (`objc2`, AppKit, CoreGraphics, QuartzCore, and ScreenCaptureKit), modeled after [Presentify](https://presentify.compzets.com/). It lets you draw anywhere on screen, switch to a clean whiteboard, highlight cursor clicks, focus viewers with a spotlight, and magnify live screen content.

| ![Screen Annotation & Floating Control Bar](docs/screenshots/annotate-canvas.png)<br/>**Screen Annotation & Floating Control Bar** | ![Live Screen Zoom, Spotlight & Cursor Highlight](docs/screenshots/zoom-spotlight.png)<br/>**Live Screen Zoom, Spotlight & Cursor Highlight** |
| :---: | :---: |
| ![Whiteboard Mode & Shortcuts HUD](docs/screenshots/whiteboard-hud.png)<br/>**Whiteboard Mode & Shortcuts HUD** | ![Native 7-Tab macOS Preferences](docs/screenshots/preferences-general.png)<br/>**Native 7-Tab macOS Preferences** |

## Features

- **Screen Annotation (`⌃A` / `⌃⌥A` without controls)**:
  - **7 Tools**: Freehand (`F`), Highlighter (`H`), Arrow (`A`), Rectangle (`R`), Circle (`C`), Text (`T`), and stroke-aware Eraser (`E`).
  - **Color & Stroke Styling**: 5 customizable favorite colors (`1`–`5`), 6 multi-stop gradient palettes (`6`, press again to cycle), adjustable stroke width (`[` / `]`, `1`–`32 pt`), stylus pressure sensitivity, and configurable highlighter width/opacity.
  - **Inline Multi-Line Text (`T`)**: Click anywhere to type with native IME/CJK support (`↩` commits, `⇧↩` inserts a newline, `⎋` cancels).
  - **Modifiers & Hold-Key Pass-Through**:
    - `⇧` — Snap lines to straight lines, arrows to 15° increments, and rectangles/circles to 1:1 squares/circles.
    - `⌥` — Draw filled rectangles or circles.
    - `⌘` + drag — Move existing annotations on the active layer.
    - `⌃` — Temporarily invert Auto-Erase for the current stroke.
    - **Hold-Key Pass-Through** (`Fn`, `Caps Lock`, or `Right Option`) — Supports both **Default** (hold to interact with underlying apps) and **Interactive** (hold to draw) modes.
  - **Auto-Erase, History & Export**: Configurable Auto-Erase fade-out, per-layer Undo/Redo (`⌘Z` / `⇧⌘Z`), draggable floating Control Bar, Shortcuts HUD (`/`), and Retina desktop + vector composite PNG export (`S`) via `SCScreenshotManager` (saved to `~/Pictures/CueMark` by default and optionally copied to clipboard, with annotation-only fallback).
- **Whiteboard Mode (`W`)**: Dedicated whiteboard canvas layer isolated from desktop annotations, with customizable background color, opacity, and built-in presets (*White*, *Blackboard*, *Chalk Green*).
- **Cursor Highlight (`⌃S`)**: Configurable *Circle*, *Squircle*, or *Rhombus* halo, live resize (`⌃=` / `⌃-`), customizable fill/border, independent left-click (`#007AFF`) and right-click (`#FF3B30`) expanding ripple effects, *Show Only on Clicks* mode, and inactivity auto-hide.
- **Spotlight (`⌃L`)**: Full-screen dimming overlay with *Circle*, *Squircle*, or *Rectangle* cutout, configurable aspect ratio, dim color/opacity, optional border, live resize (`⌃=` / `⌃-`), and optional inactivity auto-hide.
- **Live Screen Zoom (`⌃Z`)**: Hardware-accelerated `ScreenCaptureKit` (`SCStream` / `IOSurface`) live magnification with zero self-capture recursion. Supports both Magnifying Lens (*Circle*, *Squircle*, *Rectangle*, resizable via `⌃=` / `⌃-`) and Full-Screen Zoom (`⌃/`), `1.5×`–`8.0×` magnification stepping (`⌃.` / `⌃,`) with HUD indicator, and simultaneous Zoom + Annotation Z-ordering.
- **Native macOS Integration**: Menu bar accessory (`LSUIElement`), optional Dock icon, Launch at Login (`SMAppService`), active-display or all-display annotation, and a 7-tab Preferences window (*General*, *Annotate*, *Whiteboard*, *Cursor*, *Spotlight*, *Zoom*, *Shortcuts*) persisted atomically to TOML with intra-scope shortcut conflict detection.

## Requirements & Quick Start

- **Requirements**: macOS 13.0+ (Ventura or later) and the Rust toolchain (`cargo`, Rust 2024 edition).

```bash
# Build release binary, bundle dist/CueMark.app, lint Info.plist, and ad-hoc sign
./scripts/bundle.sh
open dist/CueMark.app

# Debug bundle or run directly without bundling
./scripts/bundle.sh --debug
cargo run --release
```

### Tests & Static Checks

```bash
cargo test
cargo clippy --all-targets -- -D warnings
```

## macOS Permissions

Manage permissions from **Preferences → General**:

| Permission | What It Enables |
|------------|-----------------|
| **Screen Recording** | Hardware-accelerated Live Zoom (`SCStream`) and desktop-composite PNG export (`SCScreenshotManager`). |
| **Input Monitoring** & **Accessibility** | Global background click ripples over other apps, global hold-key (`Fn` / `Caps Lock` / `Right Option`) pass-through, and system-wide hotkeys/pointer tracking. |

> **Note on Rebuilding:** `./scripts/bundle.sh` applies an ad-hoc code signature (`codesign --sign -`). Rebuilding `dist/CueMark.app` changes the binary CDHash, so macOS Privacy permissions may need to be toggled off and back on after a rebuild.

## Default Shortcuts

| Scope | Shortcut | Action |
|-------|----------|--------|
| **Global** | `⌃A` / `⌃⌥A` | Toggle Annotate (with / without Control Bar) |
| **Global** | `⌃S` / `⌃L` / `⌃Z` | Toggle Cursor Highlight / Spotlight / Zoom |
| **Session** | `⌃=` / `⌃-` | Step active size up / down (Zoom lens, Spotlight, or Cursor halo) |
| **Session** | `⌃.` / `⌃,` | Zoom magnification in / out (`1.5×`–`8.0×`) |
| **Session** | `⌃/` | Toggle Magnifying Lens ↔ Full-Screen Zoom |
| **Annotate** | `F` `H` `A` `R` `C` `T` `E` | Freehand, Highlighter, Arrow, Rectangle, Circle, Text, Eraser |
| **Annotate** | `W` | Switch between Desktop canvas and Whiteboard |
| **Annotate** | `1`–`5` / `6` | Favorite colors / Gradient palette (press `6` again to cycle) |
| **Annotate** | `[` / `]` | Decrease / increase line width |
| **Annotate** | `⌘Z` / `⇧⌘Z` | Undo / Redo |
| **Annotate** | `⌫` / `S` / `/` / `⎋` | Clear canvas / Save screenshot / Shortcuts HUD / Exit |

## Configuration & Project Structure

- **User config**: `~/Library/Application Support/CueMark/config.toml` (auto-created on save; partial files fall back to defaults and clamp bounds).
- **Default screenshot folder**: `~/Pictures/CueMark`

```text
.
├── Cargo.toml / Cargo.lock        # Rust 2024 crate & objc2 / ScreenCaptureKit / global-hotkey deps
├── resources/Info.plist           # Bundle ID dev.cuemark.app, LSMinimumSystemVersion 13.0, LSUIElement
├── scripts/bundle.sh              # Builds release/debug binary, generates AppIcon.icns, bundles & signs .app
├── src/
│   ├── geometry.rs                # Coordinates, stroke decimation, smoothing, snapping, hit-testing
│   ├── config.rs                  # TOML schema, sanitization, atomic persistence, shortcut conflict checks
│   ├── actions.rs                 # AppAction enum & action dispatch callback
│   ├── canvas.rs                  # Per-layer annotation state, modifiers, auto-erase, undo/redo stacks
│   ├── cursor_state.rs            # Cursor highlight, click ripples, spotlight, and zoom state machine
│   ├── hotkeys.rs                 # Global & session Carbon/CG hotkey manager
│   ├── permissions.rs             # Screen Recording, Input Monitoring, Accessibility & SMAppService helpers
│   ├── lib.rs / main.rs           # Library exports and NSApplication entry point
│   └── platform/
│       ├── mod.rs                 # AppController lifecycle, event monitors, 60 Hz active / 20 Hz idle timer
│       ├── overlay_window.rs      # Transparent non-activating NSPanel overlays & multi-monitor frames
│       ├── screen_capture.rs      # ScreenCaptureKit SCStream live capture & SCScreenshotManager export
│       ├── annotate_view.rs       # CoreGraphics annotation rendering, gradients, pressure & inline text
│       ├── control_bar.rs         # Floating draggable Control Bar & Shortcuts HUD overlay
│       ├── cursor_overlay.rs      # CAShapeLayer cursor halo, ripples & even-odd Spotlight cutout
│       ├── zoom_overlay.rs        # Live IOSurface magnifying lens / full-screen zoom & HUD pill
│       ├── menu_bar.rs            # NSStatusItem menu bar controls & dynamic checkmarks
│       └── settings_window.rs     # Native 7-tab Preferences window
└── tests/
    └── comprehensive_tests.rs     # Core logic, TOML resilience & CoreGraphics rendering integration tests
```
