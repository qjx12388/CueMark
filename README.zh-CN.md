# CueMark

[English](README.md) | **简体中文** | [日本語](README.ja.md) | [Español](README.es.md) | [العربية](README.ar.md)

**CueMark**（`dev.cuemark.app`）是一款使用 Rust（`objc2`、AppKit、CoreGraphics、QuartzCore、ScreenCaptureKit）开发的原生 macOS 屏幕批注与演示辅助工具，功能设计对标 [Presentify](https://presentify.compzets.com/)。支持全局屏幕绘图、独立白板、光标高亮与点击涟漪、聚光灯遮罩以及实时硬件加速屏幕缩放。

| ![屏幕批注与悬浮控制栏](docs/screenshots/annotate-canvas.png)<br/>**屏幕批注与悬浮控制栏** | ![实时屏幕缩放、聚光灯与光标高亮](docs/screenshots/zoom-spotlight.png)<br/>**实时屏幕缩放、聚光灯与光标高亮** |
| :---: | :---: |
| ![白板模式与快捷键面板](docs/screenshots/whiteboard-hud.png)<br/>**白板模式与快捷键面板** | ![原生 7 标签页 macOS 偏好设置](docs/screenshots/preferences-general.png)<br/>**原生 7 标签页 macOS 偏好设置** |

## 核心功能

- **屏幕批注（`⌃A` / 无控制栏模式 `⌃⌥A`）**：
  - **7 种工具**：自由画笔（`F`）、荧光笔（`H`）、箭头（`A`）、矩形（`R`）、圆形（`C`）、文本（`T`）以及橡皮擦（`E`）。
  - **颜色与笔触**：5 个可自定义常用色（`1`–`5`）、6 套渐变色板（按 `6` 选中或循环切换）、线宽调节（`[` / `]`，`1`–`32 pt`）、压感笔支持，以及可配荧光笔宽度与透明度。
  - **行内多行文本（`T`）**：支持原生中文/日文等 IME 输入（`↩` 提交、`⇧↩` 换行、`⎋` 取消）。
  - **绘图修饰键与按键透传**：
    - `⇧` — 直线对齐、箭头按 15° 吸附、矩形/圆形等比例锁定为正方形/正圆。
    - `⌥` — 绘制实心填充矩形或圆形。
    - `⌘` + 拖拽 — 移动当前图层中已有的批注对象。
    - `⌃` — 为当前笔画临时反转“自动擦除”开关。
    - **按住透传快捷键**（`Fn`、`Caps Lock` 或 `Right Option`）— 支持**默认模式**（按住透传操作底层应用）与**交互模式**（按住时才进入绘图）。
  - **自动擦除、历史记录与截图导出**：可配置自动擦除淡出延时、桌面与白板双图层独立撤销/重做（`⌘Z` / `⇧⌘Z`）、可拖拽悬浮控制栏、快捷键面板（`/`），以及通过 `SCScreenshotManager` 导出包含桌面背景与矢量批注的 Retina PNG 截图（`S`，默认保存至 `~/Pictures/CueMark` 并可选复制到剪贴板；无录屏权限时回退为纯批注导出）。
- **白板模式（`W`）**：与桌面批注隔离的独立画布图层，可自定义背景色、不透明度及预设模板（*White*、*Blackboard*、*Chalk Green*）。
- **光标高亮（`⌃S`）**：支持 *Circle*、*Squircle*、*Rhombus* 形态，实时缩放尺寸（`⌃=` / `⌃-`），可自定义填充与边框色，支持左键（`#007AFF`）与右键（`#FF3B30`）扩散涟漪、仅点击时显示，以及静止自动隐藏。
- **聚光灯（`⌃L`）**：全屏暗化遮罩与 *Circle*、*Squircle*、*Rectangle* 镂空窗口，可调节长宽比、遮罩颜色/透明度、边框及实时尺寸（`⌃=` / `⌃-`），支持静止自动隐藏。
- **实时屏幕缩放（`⌃Z`）**：基于 `ScreenCaptureKit`（`SCStream` / `IOSurface`）的硬件加速实时放大，内置自捕获防递归排除；支持放大镜（*Circle*、*Squircle*、*Rectangle*，可用 `⌃=` / `⌃-` 调整尺寸）与全屏缩放切换（`⌃/`）、`1.5×`–`8.0×` 倍率步进（`⌃.` / `⌃,`）及 HUD 倍率提示，支持缩放与批注同时叠放显示。
- **原生 macOS 体验**：菜单栏常驻应用（`LSUIElement`）、可选 Dock 图标、开机自启（`SMAppService`）、仅当前屏幕或全显示器批注，以及原生 7 标签页设置窗口（*General*、*Annotate*、*Whiteboard*、*Cursor*、*Spotlight*、*Zoom*、*Shortcuts*），采用原子写入保存为 TOML 并内置同作用域快捷键冲突检测。

## 环境要求与快速开始

- **系统要求**：macOS 13.0 及以上版本（Ventura+），源码构建需安装 Rust 工具链（`cargo`，Rust 2024 edition）。

```bash
# 编译 Release 版本、打包 dist/CueMark.app、校验 Info.plist 并进行 ad-hoc 签名
./scripts/bundle.sh
open dist/CueMark.app

# Debug 打包或直接运行
./scripts/bundle.sh --debug
cargo run --release
```

### 测试与静态检查

```bash
cargo test
cargo clippy --all-targets -- -D warnings
```

## macOS 权限说明

可在 **Preferences → General** 中查看并跳转配置权限：

| 权限 | 用途 |
|------|------|
| **Screen Recording（屏幕录制）** | 驱动硬件加速实时缩放（`SCStream`）以及带桌面底图的 PNG 截图导出（`SCScreenshotManager`）。 |
| **Input Monitoring（输入监控）** 与 **Accessibility（辅助功能）** | 启用其他应用上方的全局点击涟漪、跨应用按住透传键（`Fn` / `Caps Lock` / `Right Option`），以及系统级快捷键和指针追踪。 |

> **重新构建提示**：`./scripts/bundle.sh` 使用 ad-hoc 签名（`codesign --sign -`）。每次重新构建 `dist/CueMark.app` 都会变更二进制签名（CDHash），需要在 macOS“隐私与安全性”设置中重新关闭并开启授权开关。

## 默认快捷键

| 作用域 | 快捷键 | 功能 |
|--------|--------|------|
| **全局** | `⌃A` / `⌃⌥A` | 开关屏幕批注（带控制栏 / 无控制栏） |
| **全局** | `⌃S` / `⌃L` / `⌃Z` | 开关光标高亮 / 聚光灯 / 实时缩放 |
| **会话中** | `⌃=` / `⌃-` | 增大 / 减小当前尺寸（放大镜、聚光灯或光标光环） |
| **会话中** | `⌃.` / `⌃,` | 放大 / 缩小缩放倍率（`1.5×`–`8.0×`） |
| **会话中** | `⌃/` | 切换放大镜模式 ↔ 全屏缩放模式 |
| **批注内** | `F` `H` `A` `R` `C` `T` `E` | 自由画笔、荧光笔、箭头、矩形、圆形、文本、橡皮擦 |
| **批注内** | `W` | 切换桌面图层 ↔ 白板图层 |
| **批注内** | `1`–`5` / `6` | 常用颜色 / 渐变色（重复按 `6` 循环切换渐变方案） |
| **批注内** | `[` / `]` | 减小 / 增大线宽 |
| **批注内** | `⌘Z` / `⇧⌘Z` | 撤销 / 重做 |
| **批注内** | `⌫` / `S` / `/` / `⎋` | 清空画布 / 保存截图 / 快捷键提示面板 / 退出批注 |

## 配置与项目结构

- **配置文件**：`~/Library/Application Support/CueMark/config.toml`（保存时自动生成；支持部分字段覆盖并自动进行越界钳制）。
- **默认截图目录**：`~/Pictures/CueMark`

```text
.
├── Cargo.toml / Cargo.lock        # Rust 2024 包配置与 objc2 / ScreenCaptureKit / global-hotkey 依赖
├── resources/Info.plist           # Bundle ID (dev.cuemark.app)、LSMinimumSystemVersion 13.0、LSUIElement
├── scripts/bundle.sh              # 构建二进制、生成 AppIcon.icns、打包并签名 .app
├── src/
│   ├── geometry.rs                # 坐标转换、采样抽稀、平滑算法、角度/比例吸附与命中检测
│   ├── config.rs                  # TOML 配置模型、边界校验、原子写入与快捷键冲突检测
│   ├── actions.rs                 # AppAction 枚举与动作分发回调
│   ├── canvas.rs                  # 双图层画布状态机、修饰键、自动擦除与撤销/重做栈
│   ├── cursor_state.rs            # 光标高亮、点击涟漪、聚光灯与缩放状态机
│   ├── hotkeys.rs                 # 全局与会话级热键管理器
│   ├── permissions.rs             # Screen Recording、Input Monitoring、Accessibility 与 SMAppService
│   ├── lib.rs / main.rs           # 库导出与 NSApplication 启动入口
│   └── platform/
│       ├── mod.rs                 # AppController 生命周期、事件监听与自适应定时器（60 Hz / 20 Hz）
│       ├── overlay_window.rs      # 透明非抢焦 NSPanel 覆盖层与多显示器几何计算
│       ├── screen_capture.rs      # ScreenCaptureKit SCStream 采集与 SCScreenshotManager 截图导出
│       ├── annotate_view.rs       # CoreGraphics 批注渲染、渐变、压感与行内文本编辑
│       ├── control_bar.rs         # 可拖拽悬浮控制栏与快捷键 HUD 面板
│       ├── cursor_overlay.rs      # CAShapeLayer 光标光环、点击涟漪与聚光灯镂空渲染
│       ├── zoom_overlay.rs        # IOSurface 实时放大镜 / 全屏缩放视图与倍率胶囊提示
│       ├── menu_bar.rs            # NSStatusItem 菜单栏项与状态同步
│       └── settings_window.rs     # 原生 7 标签页 Preferences 设置窗口
└── tests/
    └── comprehensive_tests.rs     # 核心逻辑、TOML 容错与 CoreGraphics 渲染集成测试
```
