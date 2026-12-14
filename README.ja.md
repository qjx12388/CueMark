# CueMark

[English](README.md) | [简体中文](README.zh-CN.md) | **日本語** | [Español](README.es.md) | [العربية](README.ar.md)

**CueMark**（`dev.cuemark.app`）は、Rust（`objc2`、AppKit、CoreGraphics、QuartzCore、ScreenCaptureKit）で実装されたネイティブ macOS 向け画面注釈・プレゼンテーション支援アプリです。[Presentify](https://presentify.compzets.com/) をモデルに、画面上への直接描画、ホワイトボード、カーソル強調、スポットライト、ライブ画面ズームを提供します。

| ![画面注釈＆フローティングコントロールバー](docs/screenshots/annotate-canvas.png)<br/>**画面注釈＆フローティングコントロールバー** | ![ライブ画面ズーム・スポットライト・カーソル強調](docs/screenshots/zoom-spotlight.png)<br/>**ライブ画面ズーム・スポットライト・カーソル強調** |
| :---: | :---: |
| ![ホワイトボードモード＆ショートカット HUD](docs/screenshots/whiteboard-hud.png)<br/>**ホワイトボードモード＆ショートカット HUD** | ![ネイティブ 7 タブ macOS 設定ウィンドウ](docs/screenshots/preferences-general.png)<br/>**ネイティブ 7 タブ macOS 設定ウィンドウ** |

## 主な機能

- **画面注釈（`⌃A` / コントロールバー非表示 `⌃⌥A`）**:
  - **7種類のツール**: フリーハンド（`F`）、蛍光ペン（`H`）、矢印（`A`）、長方形（`R`）、円（`C`）、テキスト（`T`）、ストローク対応消しゴム（`E`）。
  - **カラー＆線種**: 5色のお気に入りカラー（`1`–`5`）、6種類のグラデーションパレット（`6`、再押下で切り替え）、線幅調整（`[` / `]`、`1`–`32 pt`）、スタイラス筆圧対応、蛍光ペンの幅・不透明度設定。
  - **インライン複数行テキスト（`T`）**: 日本語などの IME 入力に対応（`↩` で確定、`⇧↩` で改行、`⎋` でキャンセル）。
  - **修飾キー＆ホールドキーによるパススルー**:
    - `⇧` — 直線スナップ、矢印の15°刻みスナップ、長方形・円の縦横比1:1ロック。
    - `⌥` — 塗りつぶし長方形・円の描画。
    - `⌘` + ドラッグ — アクティブレイヤー上の既存注釈を移動。
    - `⌃` — 現在のストロークのみ自動消去を一時反転。
    - **ホールドキーによる操作透過**（`Fn`、`Caps Lock`、`Right Option`）— **Default**（押している間背後のアプリを操作）と **Interactive**（押している間だけ描画）の両モードに対応。
  - **自動消去・履歴・PNG書き出し**: 自動消去フェードアウト、レイヤー別の取り消し/やり直し（`⌘Z` / `⇧⌘Z`）、ドラッグ可能なフローティングコントロールバー、ショートカット一覧 HUD（`/`）、および `SCScreenshotManager` によるデスクトップ＋ベクター合成 Retina PNG 書き出し（`S`、既定保存先 `~/Pictures/CueMark`、クリップボードコピー対応、画面収録権限なし時は注釈のみフォールバック書き出し）。
- **ホワイトボードモード（`W`）**: デスクトップ注釈と分離された専用キャンバスレイヤー。背景色・不透明度・プリセット（*White*、*Blackboard*、*Chalk Green*）をカスタマイズ可能。
- **カーソル強調（`⌃S`）**: *Circle* / *Squircle* / *Rhombus* 形状、ライブサイズ変更（`⌃=` / `⌃-`）、塗りつぶし/枠線カスタマイズ、左クリック（`#007AFF`）・右クリック（`#FF3B30`）の波紋エフェクト、クリック時のみ表示モード、無操作時自動フェードに対応。
- **スポットライト（`⌃L`）**: *Circle* / *Squircle* / *Rectangle* の切り抜き付き全画面暗転オーバーレイ。縦横比、暗転カラー/不透明度、枠線、ライブサイズ変更（`⌃=` / `⌃-`）、無操作時自動非表示を設定可能。
- **ライブ画面ズーム（`⌃Z`）**: `ScreenCaptureKit`（`SCStream` / `IOSurface`）を用いたハードウェアアクセラレーションによるライブ拡大（自己キャプチャ再帰除外対応）。拡大レンズ（*Circle* / *Squircle* / *Rectangle*、`⌃=` / `⌃-` でサイズ変更）と全画面ズーム（`⌃/`）の切り替え、`1.5×`–`8.0×` の倍率変更（`⌃.` / `⌃,`）と HUD 表示、ズーム中の同時注釈に対応。
- **ネイティブ macOS 統合**: メニューバー常駐（`LSUIElement`）、Dock アイコン表示切替、ログイン時起動（`SMAppService`）、アクティブ画面限定または全ディスプレイ注釈、7タブ構成のネイティブ設定ウィンドウ（*General*、*Annotate*、*Whiteboard*、*Cursor*、*Spotlight*、*Zoom*、*Shortcuts*）、スコープ内ショートカット競合検出付きのアトミック TOML 保存。

## 動作要件＆クイックスタート

- **動作要件**: macOS 13.0 以降（Ventura+）および Rust ツールチェーン（`cargo`、Rust 2024 edition）。

```bash
# Release ビルド、dist/CueMark.app バンドル作成、Info.plist 検証、ad-hoc 署名を実行
./scripts/bundle.sh
open dist/CueMark.app

# Debug バンドル作成、またはバンドルせずに直接実行
./scripts/bundle.sh --debug
cargo run --release
```

### テスト＆静的解析

```bash
cargo test
cargo clippy --all-targets -- -D warnings
```

## macOS アクセス権限

権限の状態確認と設定画面への移動は **Preferences → General** から行えます。

| 権限 | 有効になる機能 |
|------|----------------|
| **Screen Recording（画面収録）** | `SCStream` によるライブズームおよび `SCScreenshotManager` による背景付きスクリーンショット書き出し。 |
| **Input Monitoring（入力監視）** ＆ **Accessibility（アクセシビリティ）** | 他アプリ上のグローバルクリック波紋、クロスアプリのホールドキー透過（`Fn` / `Caps Lock` / `Right Option`）、システム全体のホットキー/ポインター追跡。 |

> **再ビルド時の注意**: `./scripts/bundle.sh` は ad-hoc 署名（`codesign --sign -`）を行います。`dist/CueMark.app` を再ビルドすると署名（CDHash）が変わるため、macOS「プライバシーとセキュリティ」で権限を一度オフにしてからオンに戻す必要がある場合があります。

## デフォルトショートカット

| スコープ | ショートカット | 動作 |
|----------|----------------|------|
| **グローバル** | `⌃A` / `⌃⌥A` | 画面注釈の切替（コントロールバーあり / なし） |
| **グローバル** | `⌃S` / `⌃L` / `⌃Z` | カーソル強調 / スポットライト / ライブズームの切替 |
| **セッション中** | `⌃=` / `⌃-` | アクティブ機能のサイズ拡大 / 縮小（ズームレンズ、スポットライト、カーソル） |
| **セッション中** | `⌃.` / `⌃,` | ズーム倍率の拡大 / 縮小（`1.5×`–`8.0×`） |
| **セッション中** | `⌃/` | 拡大レンズ ↔ 全画面ズームの切替 |
| **注釈モード** | `F` `H` `A` `R` `C` `T` `E` | フリーハンド、蛍光ペン、矢印、長方形、円、テキスト、消しゴム |
| **注釈モード** | `W` | デスクトップキャンバス ↔ ホワイトボード切替 |
| **注釈モード** | `1`–`5` / `6` | お気に入りカラー / グラデーション（`6` 再押下で切り替え） |
| **注釈モード** | `[` / `]` | 線幅を細く / 太くする |
| **注釈モード** | `⌘Z` / `⇧⌘Z` | 取り消し / やり直し |
| **注釈モード** | `⌫` / `S` / `/` / `⎋` | キャンバスクリア / スクリーンショット保存 / ショートカット HUD / 終了 |

## 設定ファイル＆プロジェクト構成

- **設定ファイル**: `~/Library/Application Support/CueMark/config.toml`（保存時に自動生成。部分的な設定は既定値補完と範囲クランプを実施）。
- **既定スクリーンショット保存先**: `~/Pictures/CueMark`

```text
.
├── Cargo.toml / Cargo.lock        # Rust 2024 クレート設定と objc2 / ScreenCaptureKit / global-hotkey 依存関係
├── resources/Info.plist           # Bundle ID dev.cuemark.app、LSMinimumSystemVersion 13.0、LSUIElement
├── scripts/bundle.sh              # バイナリビルド、AppIcon.icns 生成、.app バンドル＆署名スクリプト
├── src/
│   ├── geometry.rs                # 座標変換、ストローク間引き、スムージング、スナップ、ヒットテスト
│   ├── config.rs                  # TOML スキーマ、サニタイズ、アトミック保存、競合チェック
│   ├── actions.rs                 # AppAction 列挙型とアクションディスパッチ
│   ├── canvas.rs                  # レイヤー別注釈状態、修飾キー、自動消去、Undo/Redo スタック
│   ├── cursor_state.rs            # カーソル強調、波紋、スポットライト、ズームの状態管理
│   ├── hotkeys.rs                 # グローバル＆セッションホットキー管理
│   ├── permissions.rs             # Screen Recording / Input Monitoring / Accessibility / SMAppService
│   ├── lib.rs / main.rs           # ライブラリ公開と NSApplication エントリポイント
│   └── platform/
│       ├── mod.rs                 # AppController ライフサイクル、イベント監視、適応タイマー（60 Hz / 20 Hz）
│       ├── overlay_window.rs      # 透過・非アクティブ化 NSPanel オーバーレイとマルチディスプレイ座標
│       ├── screen_capture.rs      # ScreenCaptureKit SCStream 取得と SCScreenshotManager 書き出し
│       ├── annotate_view.rs       # CoreGraphics 注釈描画、グラデーション、筆圧、インラインテキスト
│       ├── control_bar.rs         # ドラッグ可能フローティングコントロールバーとショートカット HUD
│       ├── cursor_overlay.rs      # CAShapeLayer カーソル強調・波紋・Spotight 切り抜き描画
│       ├── zoom_overlay.rs        # IOSurface 拡大レンズ / 全画面ズーム表示と倍率 HUD
│       ├── menu_bar.rs            # NSStatusItem メニューバー項目と状態同期
│       └── settings_window.rs     # ネイティブ 7 タブ Preferences ウィンドウ
└── tests/
    └── comprehensive_tests.rs     # ロジック、TOML 耐性、CoreGraphics 描画統合テスト
```
