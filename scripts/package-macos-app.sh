#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

CONFIGURATION="release"
while [ "$#" -gt 0 ]; do
  case "$1" in
    --debug)
      CONFIGURATION="debug"
      shift
      ;;
    --release)
      CONFIGURATION="release"
      shift
      ;;
    -h|--help)
      cat <<'EOF'
Usage: ./scripts/package-macos-app.sh [--debug|--release]

Builds HolmMacApp and packages a runnable macOS application bundle at build/Holm.app.
EOF
      exit 0
      ;;
    *)
      echo "Unknown argument: $1" >&2
      exit 1
      ;;
  esac
done

XCFRAMEWORK_PATH="$ROOT_DIR/apple/Frameworks/HolmCore.xcframework"
FFI_SWIFT_PATH="$ROOT_DIR/apple/HolmKit/Sources/HolmCoreFFI/holm_ffi.swift"
if [ ! -d "$XCFRAMEWORK_PATH" ] || [ ! -f "$FFI_SWIFT_PATH" ]; then
  echo "==> HolmCore.xcframework not found; running scripts/build-xcframework.sh..."
  "$ROOT_DIR/scripts/build-xcframework.sh"
fi

echo "==> Building HolmMacApp ($CONFIGURATION, Swift 6 + warnings-as-errors)..."
swift build --package-path "$ROOT_DIR/apple" \
  -c "$CONFIGURATION" \
  --product HolmMacApp \
  -Xswiftc -warnings-as-errors \
  -Xswiftc -debug-prefix-map -Xswiftc "${ROOT_DIR}=/holm-src" \
  -Xswiftc -debug-prefix-map -Xswiftc "${HOME}=/holm-home" \
  -Xswiftc -file-prefix-map -Xswiftc "${ROOT_DIR}=/holm-src" \
  -Xswiftc -file-prefix-map -Xswiftc "${HOME}=/holm-home"

BIN_DIR="$(swift build --package-path "$ROOT_DIR/apple" -c "$CONFIGURATION" --product HolmMacApp --show-bin-path)"
EXECUTABLE_SRC="$BIN_DIR/HolmMacApp"
BUNDLE_SRC="$BIN_DIR/HolmKit_HolmKit.bundle"

if [ ! -x "$EXECUTABLE_SRC" ]; then
  echo "ERROR: Built executable not found at $EXECUTABLE_SRC" >&2
  exit 1
fi

if [ ! -d "$BUNDLE_SRC" ]; then
  echo "ERROR: SwiftPM resource bundle not found at $BUNDLE_SRC" >&2
  exit 1
fi

APP_DIR="$ROOT_DIR/build/Holm.app"
CONTENTS_DIR="$APP_DIR/Contents"
MACOS_DIR="$CONTENTS_DIR/MacOS"
RESOURCES_DIR="$CONTENTS_DIR/Resources"

echo "==> Assembling $APP_DIR..."
rm -rf "$APP_DIR"
mkdir -p "$MACOS_DIR" "$RESOURCES_DIR"

cp "$EXECUTABLE_SRC" "$MACOS_DIR/Holm"
chmod +x "$MACOS_DIR/Holm"

cp -R "$BUNDLE_SRC" "$RESOURCES_DIR/"

APP_ICON_SRC="$ROOT_DIR/apple/HolmApp/Resources/AppIcon.icns"
if [ ! -f "$APP_ICON_SRC" ]; then
  echo "==> AppIcon.icns not found; running scripts/generate-app-icon.sh..."
  "$ROOT_DIR/scripts/generate-app-icon.sh"
fi
cp "$APP_ICON_SRC" "$RESOURCES_DIR/AppIcon.icns"

cat > "$CONTENTS_DIR/Info.plist" <<'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>zh_CN</string>
  <key>CFBundleDisplayName</key>
  <string>Holm</string>
  <key>CFBundleExecutable</key>
  <string>Holm</string>
  <key>CFBundleIconFile</key>
  <string>AppIcon</string>
  <key>CFBundleIconName</key>
  <string>AppIcon</string>
  <key>CFBundleIdentifier</key>
  <string>dev.holm.app</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>Holm</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>0.2.0</string>
  <key>CFBundleURLTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeRole</key>
      <string>Viewer</string>
      <key>CFBundleURLName</key>
      <string>dev.holm.app.deeplink</string>
      <key>CFBundleURLSchemes</key>
      <array>
        <string>holm</string>
      </array>
    </dict>
  </array>
  <key>CFBundleVersion</key>
  <string>2</string>
  <key>LSMinimumSystemVersion</key>
  <string>15.0</string>
  <key>NSAppTransportSecurity</key>
  <dict>
    <key>NSAllowsLocalNetworking</key>
    <true/>
  </dict>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>NSPrincipalClass</key>
  <string>NSApplication</string>
</dict>
</plist>
EOF

printf 'APPL????' > "$CONTENTS_DIR/PkgInfo"

if [ "$CONFIGURATION" = "release" ]; then
  echo "==> Scrubbing SwiftPM resource-bundle fallback path and stripping symbols..."
  python3 - "$MACOS_DIR/Holm" "$ROOT_DIR" "$HOME" <<'PY'
import pathlib, sys
binary = pathlib.Path(sys.argv[1])
root = sys.argv[2].encode("utf-8")
home = sys.argv[3].encode("utf-8")
data = bytearray(binary.read_bytes())

def scrub_prefix(buf: bytearray, prefix: bytes, label: bytes) -> int:
    if not prefix or len(prefix) < len(label):
        return 0
    # Replace prefix with equal-length synthetic path `/holm-src/...` using `/` filler segments
    # so Swift static string lengths and Mach-O offsets remain unchanged.
    repl = label + b"/" * (len(prefix) - len(label))
    count = 0
    start = 0
    while True:
        idx = buf.find(prefix, start)
        if idx == -1:
            break
        buf[idx:idx + len(prefix)] = repl
        count += 1
        start = idx + len(prefix)
    return count

n_root = scrub_prefix(data, root, b"/holm-src")
n_home = scrub_prefix(data, home, b"/holm-home")
if n_root or n_home:
    binary.write_bytes(data)
    print(f"    Scrubbed {n_root} repo path(s) and {n_home} home path(s).")
PY
  strip -x "$MACOS_DIR/Holm"
  LEAK_ARGS=(-e "/Users/")
  if [ -n "${USER:-}" ]; then
    LEAK_ARGS+=(-e "$USER")
  fi
  if strings "$MACOS_DIR/Holm" | grep -qiF "${LEAK_ARGS[@]}"; then
    echo "ERROR: Local build path leaked into $MACOS_DIR/Holm:" >&2
    strings "$MACOS_DIR/Holm" | grep -iF "${LEAK_ARGS[@]}" | head -n 20 >&2
    exit 1
  fi
fi

echo "==> Ad-hoc signing $APP_DIR..."
codesign --force --deep --sign - "$APP_DIR"
touch "$APP_DIR"

echo "==> Packaged Holm.app successfully!"
echo "    App Bundle: $APP_DIR"
echo "    Launch via: open \"$APP_DIR\""
echo "    Or run:     ./scripts/run-macos.sh"
