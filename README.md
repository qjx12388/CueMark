# CueMark

**English** | [简体中文](README.zh-CN.md) | [日本語](README.ja.md) | [Español](README.es.md) | [العربية](README.ar.md)

**CueMark** (`dev.cuemark.app`) is a cross-platform screen-annotation and presentation utility written in Rust, modeled after [Presentify](https://presentify.compzets.com/). On **macOS**, it runs natively on `objc2`, AppKit, CoreGraphics, QuartzCore, and ScreenCaptureKit; on **Windows** and **Linux**, it runs via `eframe`/`egui`, system tray (`tray-icon`/`ksni`), native capture, and global hotkeys. It lets you draw anywhere on screen, switch to a clean whiteboard, highlight cursor clicks, focus viewers with a spotlight, and magnify live screen content.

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
- **Native OS Integration**: Menu bar / system tray accessory, Launch at Login (`SMAppService` on macOS, Registry Run key on Windows, XDG autostart on Linux), active-display or all-display annotation, and a 7-tab Preferences window (*General*, *Annotate*, *Whiteboard*, *Cursor*, *Spotlight*, *Zoom*, *Shortcuts*) persisted atomically to TOML with intra-scope shortcut conflict detection.

## Supported Platforms & Installation

- **macOS 13.0+ (Ventura or later)** — Apple Silicon (`arm64`), Intel (`x86_64`), and Universal (`.dmg` / `.zip`).
  - *Ad-hoc Gatekeeper note*: If macOS blocks first launch, right-click `CueMark.app` → **Open**, or run `xattr -dr com.apple.quarantine /Applications/CueMark.app`.
- **Windows 10 / 11 (`x86_64`)** — Portable `CueMark-<version>-windows-x86_64.zip` (`cuemark.exe`).
- **Linux (`x86_64` and `arm64`)** — `.deb` (`amd64` / `arm64`) and portable `.tar.gz` archives (`X11` full support including global hotkeys, pointer tracking, and live zoom; `Wayland` overlay and preferences support via StatusNotifierItem tray / `grim` screenshot capture when available).
  - Debian/Ubuntu install: `sudo apt install ./cuemark_<version>_amd64.deb` (or `_arm64.deb`).

## Requirements & Quick Start

- **Requirements**: Rust toolchain (`cargo`, Rust 2024 edition).
  - **macOS**: macOS 13.0+ SDK.
  - **Linux build dependencies** (Debian/Ubuntu): `pkg-config libx11-dev libxcursor-dev libxrandr-dev libxi-dev libxkbcommon-dev libxcb1-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libwayland-dev libgl1-mesa-dev libegl1-mesa-dev`.

```bash
# macOS: build release binary, bundle dist/CueMark.app, lint Info.plist, and ad-hoc sign
./scripts/bundle.sh
open dist/CueMark.app

# Windows / Linux (or macOS debug): run directly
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

- **User config**:
  - **macOS**: `~/Library/Application Support/CueMark/config.toml`
  - **Windows**: `%APPDATA%\CueMark\config.toml`
  - **Linux**: `$XDG_CONFIG_HOME/cuemark/config.toml` (defaults to `~/.config/cuemark/config.toml`)
- **Default screenshot folder**: `~/Pictures/CueMark` (`%USERPROFILE%\Pictures\CueMark` on Windows)

```text
.
├── Cargo.toml / Cargo.lock        # Rust 2024 crate & macOS/Windows/Linux platform dependencies
├── resources/
│   ├── Info.plist                 # macOS bundle metadata (dev.cuemark.app, LSMinimumSystemVersion 13.0)
│   ├── cuemark.desktop            # Linux FreeDesktop application entry
│   ├── cuemark.ico                # Windows application icon
│   └── cuemark.png                # Linux/cross-platform 512x512 PNG icon
├── scripts/bundle.sh              # macOS bundle, AppIcon.icns, signing & DMG/ZIP packager
├── src/
│   ├── geometry.rs                # Coordinates, stroke decimation, smoothing, snapping, hit-testing
│   ├── config.rs                  # Cross-platform TOML schema, sanitization, atomic persistence, shortcut conflicts
│   ├── actions.rs                 # AppAction enum & action dispatch
│   ├── canvas.rs                  # Per-layer annotation state, modifiers, auto-erase, undo/redo stacks
│   ├── cursor_state.rs            # Cursor highlight, click ripples, spotlight, and zoom state machine
│   ├── hotkeys.rs                 # Global & session hotkey manager
│   ├── permissions.rs             # macOS TCC/SMAppService + Windows Registry / Linux XDG autostart
│   ├── software_render.rs         # Pure-Rust RGBA software vector renderer, icon generator & PNG export
│   ├── lib.rs / main.rs           # Library exports and desktop entry point
│   └── platform/
│       ├── mod.rs                 # Platform backend router (macos vs desktop)
│       ├── macos.rs               # macOS AppController lifecycle & event monitors
│       ├── ...                    # macOS AppKit / CoreGraphics / ScreenCaptureKit modules
│       └── desktop/               # Cross-platform Windows & Linux eframe/tray-icon/X11/Win32 backend
│           ├── mod.rs             # DesktopApp lifecycle, hotkeys & global pointer polling
│           ├── native.rs          # Display enumeration, global pointer, BitBlt / X11 capture & clipboard
│           ├── overlay.rs         # Transparent overlay, zoom mesh, spotlight annulus, tools & control bar
│           ├── settings.rs        # Cross-platform 7-tab Preferences viewport
│           └── tray.rs            # System tray menu (Win32 / Linux KSNI)
└── tests/
    └── comprehensive_tests.rs     # Core logic, TOML resilience, CoreGraphics & software renderer tests
```
