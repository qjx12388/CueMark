# CueMark

[English](README.md) | [简体中文](README.zh-CN.md) | [日本語](README.ja.md) | **Español** | [العربية](README.ar.md)

**CueMark** (`dev.cuemark.app`) es una utilidad nativa de macOS para presentaciones y anotaciones en pantalla escrita en Rust (`objc2`, AppKit, CoreGraphics, QuartzCore y ScreenCaptureKit), inspirada en [Presentify](https://presentify.compzets.com/). Permite dibujar en cualquier parte de la pantalla, cambiar a una pizarra dedicada, resaltar el cursor y sus clics, enfocar con un reflector y ampliar la pantalla en tiempo real.

| ![Anotación en pantalla y barra de control flotante](docs/screenshots/annotate-canvas.png)<br/>**Anotación en pantalla y barra de control flotante** | ![Zoom en vivo, reflector y resaltado del cursor](docs/screenshots/zoom-spotlight.png)<br/>**Zoom en vivo, reflector y resaltado del cursor** |
| :---: | :---: |
| ![Modo Pizarra y panel HUD de atajos](docs/screenshots/whiteboard-hud.png)<br/>**Modo Pizarra y panel HUD de atajos** | ![Preferencias nativas de macOS con 7 pestañas](docs/screenshots/preferences-general.png)<br/>**Preferencias nativas de macOS con 7 pestañas** |

## Características principales

- **Anotación en pantalla (`⌃A` / `⌃⌥A` sin barra de controles)**:
  - **7 herramientas**: Trazo libre (`F`), Resaltador (`H`), Flecha (`A`), Rectángulo (`R`), Círculo (`C`), Texto (`T`) y Borrador por trazos (`E`).
  - **Color y trazo**: 5 colores favoritos personalizables (`1`–`5`), 6 paletas de degradado (`6`, pulsa de nuevo para rotar), grosor ajustable (`[` / `]`, `1`–`32 pt`), soporte de presión para lápiz óptico y ancho/opacidad configurables del resaltador.
  - **Texto multilínea en línea (`T`)**: Haz clic en cualquier punto para escribir con soporte IME/CJK nativo (`↩` confirma, `⇧↩` inserta salto de línea, `⎋` cancela).
  - **Modificadores y tecla de paso (*Pass-Through*)**:
    - `⇧` — Ajusta líneas rectas, flechas en incrementos de 15° y proporción 1:1 para cuadrados/círculos.
    - `⌥` — Dibuja rectángulos o círculos rellenos.
    - `⌘` + arrastrar — Mueve anotaciones existentes en la capa activa.
    - `⌃` — Invierte temporalmente el borrado automático para el trazo actual.
    - **Tecla de paso mantenida** (`Fn`, `Caps Lock` u `Option derecho`) — Compatible con modo **Default** (mantener para interactuar con otras apps) y modo **Interactive** (mantener para dibujar).
  - **Auto-borrado, historial y exportación**: Desvanecimiento automático configurable, Deshacer/Rehacer independiente por capa (`⌘Z` / `⇧⌘Z`), barra flotante arrastrable, panel HUD de atajos (`/`), y exportación Retina PNG con escritorio + vectores (`S`) mediante `SCScreenshotManager` (guardada por defecto en `~/Pictures/CueMark` con copia opcional al portapapeles y respaldo de solo anotaciones si falta el permiso de pantalla).
- **Modo Pizarra (`W`)**: Capa de lienzo aislada de las anotaciones del escritorio, con color de fondo, opacidad y preajustes personalizables (*White*, *Blackboard*, *Chalk Green*).
- **Resaltado del cursor (`⌃S`)**: Formas *Circle*, *Squircle* y *Rhombus*, redimensionado en vivo (`⌃=` / `⌃-`), relleno/borde personalizables, ondas expansivas independientes para clic izquierdo (`#007AFF`) y clic derecho (`#FF3B30`), modo *solo al hacer clic* y ocultación automática por inactividad.
- **Reflector / Spotlight (`⌃L`)**: Capa de oscurecimiento en pantalla completa con recorte *Circle*, *Squircle* o *Rectangle*, relación de aspecto configurable, color/opacidad de atenuación, borde opcional, tamaño en vivo (`⌃=` / `⌃-`) y ocultación automática por inactividad.
- **Zoom en vivo (`⌃Z`)**: Ampliación por hardware con `ScreenCaptureKit` (`SCStream` / `IOSurface`) sin recursión de autocaptura. Admite Lente de aumento (*Circle*, *Squircle*, *Rectangle*; redimensionable con `⌃=` / `⌃-`) y Zoom de pantalla completa (`⌃/`), pasos de `1.5×`–`8.0×` (`⌃.` / `⌃,`) con indicador HUD y anotación simultánea sobre el zoom.
- **Integración nativa con macOS**: App de barra de menús (`LSUIElement`), icono en el Dock opcional, inicio de sesión (`SMAppService`), anotación en la pantalla activa o en todos los monitores, y ventana de Preferencias nativa de 7 pestañas (*General*, *Annotate*, *Whiteboard*, *Cursor*, *Spotlight*, *Zoom*, *Shortcuts*) con persistencia atómica en TOML y detección de conflictos de atajos.

## Requisitos e inicio rápido

- **Requisitos**: macOS 13.0 o superior (Ventura+) y la cadena de herramientas de Rust (`cargo`, edición 2024).

```bash
# Compilar versión release, empaquetar dist/CueMark.app, validar Info.plist y firmar ad-hoc
./scripts/bundle.sh
open dist/CueMark.app

# Empaquetado debug o ejecución directa sin .app
./scripts/bundle.sh --debug
cargo run --release
```

### Pruebas y análisis estático

```bash
cargo test
cargo clippy --all-targets -- -D warnings
```

## Permisos de macOS

Puedes consultar y abrir los ajustes desde **Preferences → General**:

| Permiso | Funcionalidad habilitada |
|---------|--------------------------|
| **Screen Recording (Grabación de pantalla)** | Zoom en vivo por hardware (`SCStream`) y exportación PNG compuesta del escritorio (`SCScreenshotManager`). |
| **Input Monitoring (Monitorización de entrada)** y **Accessibility (Accesibilidad)** | Ondas de clic globales sobre aplicaciones en segundo plano, tecla de paso global (`Fn` / `Caps Lock` / `Option derecho`) y atajos/seguimiento global del puntero. |

> **Nota sobre recompilación**: `./scripts/bundle.sh` aplica una firma ad-hoc (`codesign --sign -`). Al recompilar `dist/CueMark.app` cambia el CDHash del binario, por lo que puede ser necesario desactivar y volver a activar los permisos en Privacidad y Seguridad de macOS.

## Atajos predeterminados

| Ámbito | Atajo | Acción |
|--------|-------|--------|
| **Global** | `⌃A` / `⌃⌥A` | Activar/desactivar anotación (con / sin barra de controles) |
| **Global** | `⌃S` / `⌃L` / `⌃Z` | Alternar resaltado del cursor / spotlight / zoom |
| **Sesión** | `⌃=` / `⌃-` | Aumentar / reducir tamaño activo (lente, spotlight o halo) |
| **Sesión** | `⌃.` / `⌃,` | Aumentar / disminuir nivel de zoom (`1.5×`–`8.0×`) |
| **Sesión** | `⌃/` | Alternar lente de aumento ↔ zoom en pantalla completa |
| **Anotación** | `F` `H` `A` `R` `C` `T` `E` | Trazo libre, resaltador, flecha, rectángulo, círculo, texto, borrador |
| **Anotación** | `W` | Alternar entre lienzo de escritorio y pizarra |
| **Anotación** | `1`–`5` / `6` | Colores favoritos / paleta degradada (pulsa `6` otra vez para rotar) |
| **Anotación** | `[` / `]` | Reducir / aumentar grosor de línea |
| **Anotación** | `⌘Z` / `⇧⌘Z` | Deshacer / Rehacer |
| **Anotación** | `⌫` / `S` / `/` / `⎋` | Limpiar lienzo / Guardar captura / Panel de atajos / Salir |

## Configuración y estructura del proyecto

- **Archivo de configuración**: `~/Library/Application Support/CueMark/config.toml` (se crea automáticamente al guardar; los archivos parciales completan valores predeterminados y validan rangos).
- **Carpeta predeterminada de capturas**: `~/Pictures/CueMark`

```text
.
├── Cargo.toml / Cargo.lock        # Crate Rust 2024 y dependencias objc2 / ScreenCaptureKit / global-hotkey
├── resources/Info.plist           # Bundle ID dev.cuemark.app, LSMinimumSystemVersion 13.0, LSUIElement
├── scripts/bundle.sh              # Compila release/debug, genera AppIcon.icns, empaqueta y firma .app
├── src/
│   ├── geometry.rs                # Coordenadas, diezmado y suavizado de trazos, ajuste angular y hit-testing
│   ├── config.rs                  # Esquema TOML, saneamiento, guardado atómico y conflictos de atajos
│   ├── actions.rs                 # Enum AppAction y despacho de acciones
│   ├── canvas.rs                  # Estado de anotaciones por capa, modificadores, auto-borrado y Undo/Redo
│   ├── cursor_state.rs            # Máquina de estados para cursor, ondas, spotlight y zoom
│   ├── hotkeys.rs                 # Gestor de atajos globales y de sesión
│   ├── permissions.rs             # Screen Recording, Input Monitoring, Accessibility y SMAppService
│   ├── lib.rs / main.rs           # Exportaciones de librería y punto de entrada NSApplication
│   └── platform/
│       ├── mod.rs                 # Ciclo de vida de AppController, monitores de eventos y temporizador 60/20 Hz
│       ├── overlay_window.rs      # Paneles NSPanel transparentes no activadores y geometría multimonitor
│       ├── screen_capture.rs      # Captura SCStream y exportación PNG con SCScreenshotManager
│       ├── annotate_view.rs       # Renderizado CoreGraphics, degradados, presión y texto en línea
│       ├── control_bar.rs         # Barra de controles flotante arrastrable y HUD de atajos
│       ├── cursor_overlay.rs      # Capas CAShapeLayer para halo, ondas y recorte par-impar de spotlight
│       ├── zoom_overlay.rs        # Lente/zoom a pantalla completa con IOSurface e indicador HUD
│       ├── menu_bar.rs            # Barra de menús NSStatusItem y sincronización de estados
│       └── settings_window.rs     # Ventana nativa de Preferencias con 7 pestañas
└── tests/
    └── comprehensive_tests.rs     # Pruebas de lógica, resiliencia TOML y renderizado CoreGraphics
```
