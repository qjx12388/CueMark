#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

PROFILE="release"
CARGO_FLAGS=(--release)
if [[ "${1:-}" == "--debug" ]]; then
  PROFILE="debug"
  CARGO_FLAGS=()
fi

TARGET="${TARGET:-}"
SKIP_BUILD="${SKIP_BUILD:-0}"
CARGO_LOCKED="${CARGO_LOCKED:-0}"
PACKAGE_DMG="${PACKAGE_DMG:-0}"
PACKAGE_ZIP="${PACKAGE_ZIP:-0}"
VERSION="${VERSION:-$(plutil -extract CFBundleShortVersionString raw "$ROOT_DIR/resources/Info.plist")}"

case "$TARGET" in
  "")
    ARCH="$(uname -m)"
    ;;
  aarch64-apple-darwin)
    ARCH="arm64"
    ;;
  x86_64-apple-darwin)
    ARCH="x86_64"
    ;;
  universal)
    ARCH="universal"
    ;;
  *)
    echo "Unsupported TARGET: $TARGET (expected unset, aarch64-apple-darwin, x86_64-apple-darwin, or universal)" >&2
    exit 1
    ;;
esac

if [[ "$CARGO_LOCKED" == "1" ]]; then
  CARGO_FLAGS+=(--locked)
fi

if [[ "$SKIP_BUILD" != "1" ]]; then
  if [[ "$TARGET" == "universal" ]]; then
    for triple in aarch64-apple-darwin x86_64-apple-darwin; do
      echo "Building cuemark ($PROFILE, $triple)..."
      cargo build "${CARGO_FLAGS[@]}" --target "$triple"
    done
  elif [[ -n "$TARGET" ]]; then
    echo "Building cuemark ($PROFILE, $TARGET)..."
    cargo build "${CARGO_FLAGS[@]}" --target "$TARGET"
  else
    echo "Building cuemark ($PROFILE)..."
    cargo build "${CARGO_FLAGS[@]}"
  fi
fi

APP_DIR="$ROOT_DIR/dist/CueMark.app"
CONTENTS_DIR="$APP_DIR/Contents"
MACOS_DIR="$CONTENTS_DIR/MacOS"
RESOURCES_DIR="$CONTENTS_DIR/Resources"

rm -rf "$APP_DIR"
mkdir -p "$MACOS_DIR" "$RESOURCES_DIR"

if [[ "$TARGET" == "universal" ]]; then
  lipo -create \
    "$ROOT_DIR/target/aarch64-apple-darwin/$PROFILE/cuemark" \
    "$ROOT_DIR/target/x86_64-apple-darwin/$PROFILE/cuemark" \
    -output "$MACOS_DIR/cuemark"
elif [[ -n "$TARGET" ]]; then
  cp "$ROOT_DIR/target/$TARGET/$PROFILE/cuemark" "$MACOS_DIR/cuemark"
else
  cp "$ROOT_DIR/target/$PROFILE/cuemark" "$MACOS_DIR/cuemark"
fi
chmod 755 "$MACOS_DIR/cuemark"
printf 'APPL????' > "$CONTENTS_DIR/PkgInfo"
cp "$ROOT_DIR/resources/Info.plist" "$CONTENTS_DIR/Info.plist"
plutil -replace CFBundleShortVersionString -string "$VERSION" "$CONTENTS_DIR/Info.plist"

ICON_SOURCE="$ROOT_DIR/resources/AppIcon.icns"
if [[ -f "$ICON_SOURCE" ]]; then
  cp "$ICON_SOURCE" "$RESOURCES_DIR/AppIcon.icns"
elif command -v iconutil >/dev/null 2>&1 && command -v python3 >/dev/null 2>&1; then
  ICONSET_DIR="$(mktemp -d "${TMPDIR:-/tmp}/cuemark-iconset.XXXXXX")/AppIcon.iconset"
  mkdir -p "$ICONSET_DIR"
  if python3 - "$ICONSET_DIR" <<'PYEOF'
import os, struct, sys, zlib

iconset_dir = sys.argv[1]

def write_png(path, size):
    # Minimal RGBA PNG: transparent rounded-ish backdrop with CueMark amber ring & blue dot
    rows = []
    cx = (size - 1) / 2.0
    cy = (size - 1) / 2.0
    r_outer = size * 0.44
    r_ring_in = size * 0.30
    r_dot = size * 0.14
    for y in range(size):
        row = bytearray([0])  # filter type 0
        for x in range(size):
            dx = x - cx
            dy = y - cy
            dist = (dx * dx + dy * dy) ** 0.5
            if dist <= r_dot:
                # Vivid blue center
                row.extend((46, 134, 255, 255))
            elif r_ring_in <= dist <= r_outer:
                # Warm amber ring
                row.extend((255, 179, 0, 255))
            elif dist < r_ring_in:
                # Dark translucent slate interior
                row.extend((24, 26, 32, 235))
            else:
                row.extend((0, 0, 0, 0))
        rows.append(bytes(row))
    raw = b"".join(rows)

    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    ihdr = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(raw, 6)) + chunk(b"IEND", b"")
    with open(path, "wb") as f:
        f.write(png)

for name, sz in [
    ("icon_16x16.png", 16),
    ("icon_16x16@2x.png", 32),
    ("icon_32x32.png", 32),
    ("icon_32x32@2x.png", 64),
    ("icon_128x128.png", 128),
    ("icon_128x128@2x.png", 256),
    ("icon_256x256.png", 256),
    ("icon_256x256@2x.png", 512),
    ("icon_512x512.png", 512),
    ("icon_512x512@2x.png", 1024),
]:
    write_png(os.path.join(iconset_dir, name), sz)
PYEOF
  then
    if iconutil -c icns "$ICONSET_DIR" -o "$RESOURCES_DIR/AppIcon.icns" 2>/dev/null; then
      echo "Generated AppIcon.icns"
    else
      echo "Skipping AppIcon.icns (iconutil did not produce an icon)"
    fi
  else
    echo "Skipping AppIcon.icns (PNG generation failed)"
  fi
  rm -rf "$(dirname "$ICONSET_DIR")"
fi

if [[ "$PACKAGE_DMG" == "1" || "$PACKAGE_ZIP" == "1" ]]; then
  if [[ ! -s "$RESOURCES_DIR/AppIcon.icns" ]]; then
    echo "Expected non-empty $RESOURCES_DIR/AppIcon.icns for release packaging" >&2
    exit 1
  fi
fi

plutil -lint "$CONTENTS_DIR/Info.plist"
codesign --force --deep --sign - "$APP_DIR"
codesign --verify --deep --strict "$APP_DIR"
echo "Bundled and verified: $APP_DIR (archs: $(lipo -archs "$MACOS_DIR/cuemark"))"

if [[ "$PACKAGE_DMG" == "1" ]]; then
  DMG_PATH="$ROOT_DIR/dist/CueMark-${VERSION}-macos-${ARCH}.dmg"
  STAGING_DIR="$(mktemp -d "${TMPDIR:-/tmp}/cuemark-dmg.XXXXXX")"
  ditto "$APP_DIR" "$STAGING_DIR/CueMark.app"
  ln -s /Applications "$STAGING_DIR/Applications"
  dmg_ok=0
  for attempt in 1 2 3; do
    if hdiutil create -volname "CueMark" -srcfolder "$STAGING_DIR" -ov -format UDZO "$DMG_PATH"; then
      dmg_ok=1
      break
    fi
    sleep 2
  done
  rm -rf "$STAGING_DIR"
  if [[ "$dmg_ok" -ne 1 ]]; then
    echo "hdiutil create failed after 3 attempts for $DMG_PATH" >&2
    exit 1
  fi
  echo "Packaged DMG: $DMG_PATH"
fi

if [[ "$PACKAGE_ZIP" == "1" ]]; then
  ZIP_PATH="$ROOT_DIR/dist/CueMark-${VERSION}-macos-${ARCH}.zip"
  rm -f "$ZIP_PATH"
  ditto -c -k --keepParent "$APP_DIR" "$ZIP_PATH"
  echo "Packaged ZIP: $ZIP_PATH"
fi
