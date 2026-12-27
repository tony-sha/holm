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

Optional environment variables:
  HOLM_VERSION               Override CFBundleShortVersionString (defaults to apple/Config/Base.xcconfig).
  HOLM_BUILD_NUMBER          Override CFBundleVersion (defaults to apple/Config/Base.xcconfig).
  APPLE_SIGNING_IDENTITY     Developer ID signing identity for hardened-runtime codesigning.
                             (DEVELOPER_ID_APPLICATION is accepted as a fallback alias.)
                             When unset, falls back honestly to ad-hoc signing (`codesign --sign -`).
  APPLE_ENTITLEMENTS_PATH    Optional entitlements plist passed to codesign when using Developer ID.
EOF
      exit 0
      ;;
    *)
      echo "Unknown argument: $1" >&2
      exit 1
      ;;
  esac
done

read_xcconfig_value() {
  local key="$1"
  local file="$ROOT_DIR/apple/Config/Base.xcconfig"
  if [ -f "$file" ]; then
    awk -F= -v k="$key" '
      $1 ~ "^[[:space:]]*" k "[[:space:]]*$" {
        val=$2
        sub(/^[[:space:]]+/, "", val)
        sub(/[[:space:]]+$/, "", val)
        print val
        exit
      }
    ' "$file"
  fi
}

APP_VERSION="${HOLM_VERSION:-$(read_xcconfig_value MARKETING_VERSION)}"
APP_VERSION="${APP_VERSION:-1.0.0}"
APP_BUILD="${HOLM_BUILD_NUMBER:-$(read_xcconfig_value CURRENT_PROJECT_VERSION)}"
APP_BUILD="${APP_BUILD:-7}"

if ! [[ "$APP_VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "ERROR: HOLM_VERSION must match X.Y.Z (got '$APP_VERSION')" >&2
  exit 1
fi
if ! [[ "$APP_BUILD" =~ ^[0-9]+$ ]]; then
  echo "ERROR: HOLM_BUILD_NUMBER must be a positive integer (got '$APP_BUILD')" >&2
  exit 1
fi

XCFRAMEWORK_PATH="$ROOT_DIR/apple/Frameworks/HolmCore.xcframework"
FFI_SWIFT_PATH="$ROOT_DIR/apple/HolmKit/Sources/HolmCoreFFI/holm_ffi.swift"
if [ ! -d "$XCFRAMEWORK_PATH" ] || [ ! -f "$FFI_SWIFT_PATH" ]; then
  echo "==> HolmCore.xcframework not found; running scripts/build-xcframework.sh..."
  "$ROOT_DIR/scripts/build-xcframework.sh"
fi

echo "==> Building HolmMacApp ($CONFIGURATION, v$APP_VERSION build $APP_BUILD, Swift 6 + warnings-as-errors)..."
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

echo "==> Building bundled holm CLI ($CONFIGURATION, v$APP_VERSION)..."
CARGO_HOME_DIR="${CARGO_HOME:-$HOME/.cargo}"
RUSTUP_HOME_DIR="${RUSTUP_HOME:-$HOME/.rustup}"
CLI_RUSTFLAGS="${RUSTFLAGS:+${RUSTFLAGS} }--remap-path-prefix=/Users=/users --remap-path-prefix=${HOME}=/holm-home --remap-path-prefix=${RUSTUP_HOME_DIR}=/holm-rustup --remap-path-prefix=${CARGO_HOME_DIR}=/holm-cargo --remap-path-prefix=${ROOT_DIR}=/holm-src"
CLI_CFLAGS="${CFLAGS:+${CFLAGS} }-ffile-prefix-map=${ROOT_DIR}=/holm-src -ffile-prefix-map=${CARGO_HOME_DIR}=/holm-cargo -ffile-prefix-map=${RUSTUP_HOME_DIR}=/holm-rustup -ffile-prefix-map=${HOME}=/holm-home -ffile-prefix-map=/Users=/users"
if [ "$CONFIGURATION" = "release" ]; then
  RUSTFLAGS="$CLI_RUSTFLAGS" CFLAGS="$CLI_CFLAGS" CXXFLAGS="$CLI_CFLAGS" \
    MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-15.0}" \
    cargo build -p holm-cli --bin holm --release
  CLI_SRC="$ROOT_DIR/target/release/holm"
else
  RUSTFLAGS="$CLI_RUSTFLAGS" CFLAGS="$CLI_CFLAGS" CXXFLAGS="$CLI_CFLAGS" \
    MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-15.0}" \
    cargo build -p holm-cli --bin holm
  CLI_SRC="$ROOT_DIR/target/debug/holm"
fi

if [ ! -x "$CLI_SRC" ]; then
  echo "ERROR: Built holm CLI executable not found at $CLI_SRC" >&2
  exit 1
fi

APP_DIR="$ROOT_DIR/build/Holm.app"
CONTENTS_DIR="$APP_DIR/Contents"
MACOS_DIR="$CONTENTS_DIR/MacOS"
HELPERS_DIR="$CONTENTS_DIR/Helpers"
RESOURCES_DIR="$CONTENTS_DIR/Resources"

echo "==> Assembling $APP_DIR..."
rm -rf "$APP_DIR"
mkdir -p "$MACOS_DIR" "$HELPERS_DIR" "$RESOURCES_DIR"

cp "$EXECUTABLE_SRC" "$MACOS_DIR/Holm"
chmod +x "$MACOS_DIR/Holm"

cp "$CLI_SRC" "$HELPERS_DIR/holm"
chmod +x "$HELPERS_DIR/holm"

cp -R "$BUNDLE_SRC" "$RESOURCES_DIR/"

APP_ICON_SRC="$ROOT_DIR/apple/HolmApp/Resources/AppIcon.icns"
if [ ! -f "$APP_ICON_SRC" ]; then
  echo "==> AppIcon.icns not found; running scripts/generate-app-icon.sh..."
  "$ROOT_DIR/scripts/generate-app-icon.sh"
fi
cp "$APP_ICON_SRC" "$RESOURCES_DIR/AppIcon.icns"

cat > "$CONTENTS_DIR/Info.plist" <<EOF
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
  <string>${APP_VERSION}</string>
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
  <string>${APP_BUILD}</string>
  <key>LSMinimumSystemVersion</key>
  <string>15.0</string>
  <key>NSAppTransportSecurity</key>
  <dict>
    <key>NSAllowsLocalNetworking</key>
    <true/>
  </dict>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>NSMicrophoneUsageDescription</key>
  <string>Holm uses the microphone only when you tap the voice-input button to capture notes and ask questions. Depending on your voice settings, recorded audio is sent only to your configured AI endpoint for transcription or processed on your device.</string>
  <key>NSSpeechRecognitionUsageDescription</key>
  <string>Holm uses Apple on-device speech recognition only when you tap the voice-input button with on-device dictation enabled.</string>
  <key>NSPrincipalClass</key>
  <string>NSApplication</string>
</dict>
</plist>
EOF

echo "==> Verifying microphone and speech-recognition usage descriptions..."
python3 - "$CONTENTS_DIR/Info.plist" <<'PY'
import plistlib
import sys

plist_path = sys.argv[1]
with open(plist_path, "rb") as handle:
    info = plistlib.load(handle)

required_keys = (
    "NSMicrophoneUsageDescription",
    "NSSpeechRecognitionUsageDescription",
)
missing = [
    key
    for key in required_keys
    if not isinstance(info.get(key), str) or not info[key].strip()
]
if missing:
    sys.exit(
        "ERROR: %s must contain non-empty string values for: %s"
        % (plist_path, ", ".join(missing))
    )
for key in required_keys:
    print("    [OK] %s (%d chars)" % (key, len(info[key])))
PY

printf 'APPL????' > "$CONTENTS_DIR/PkgInfo"

if [ "$CONFIGURATION" = "release" ]; then
  echo "==> Scrubbing local build paths and stripping symbols from Holm and bundled holm CLI..."
  for BIN_TARGET in "$MACOS_DIR/Holm" "$HELPERS_DIR/holm"; do
    python3 - "$BIN_TARGET" "$ROOT_DIR" "$HOME" <<'PY'
import pathlib, sys
binary = pathlib.Path(sys.argv[1])
root = sys.argv[2].encode("utf-8")
home = sys.argv[3].encode("utf-8")
data = bytearray(binary.read_bytes())

def scrub_prefix(buf: bytearray, prefix: bytes, label: bytes) -> int:
    if not prefix or len(prefix) < len(label):
        return 0
    # Replace prefix with equal-length synthetic path `/holm-src/...` using `/` filler segments
    # so static string lengths and Mach-O offsets remain unchanged.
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
    print(f"    {binary.name}: scrubbed {n_root} repo path(s) and {n_home} home path(s).")
PY
    strip -x "$BIN_TARGET"
    python3 - "$BIN_TARGET" "${USER:-}" <<'PY'
import pathlib
import sys

binary = pathlib.Path(sys.argv[1])
user = sys.argv[2].strip()
data = binary.read_bytes()

# Case-sensitive `/Users/` catches real macOS home paths without false-positive
# matches on benign lowercase `/users/` sanitizer literals.
if b"/Users/" in data:
    sys.stderr.write(f"ERROR: Local macOS path '/Users/' leaked into {binary}\n")
    sys.exit(1)

if len(user) >= 3 and user.lower() not in {"root", "admin", "user", "runner"}:
    needle = user.encode("utf-8").lower()
    if needle in data.lower():
        sys.stderr.write(f"ERROR: Local username token leaked into {binary}\n")
        sys.exit(1)
PY
  done
fi

SIGNING_IDENTITY="${APPLE_SIGNING_IDENTITY:-${DEVELOPER_ID_APPLICATION:-}}"
if [ -n "$SIGNING_IDENTITY" ]; then
  echo "==> Signing $APP_DIR with hardened runtime using APPLE_SIGNING_IDENTITY..."
  CODESIGN_ARGS=(--force --options runtime --timestamp --sign "$SIGNING_IDENTITY")
  if [ -n "${APPLE_ENTITLEMENTS_PATH:-}" ]; then
    if [ ! -f "$APPLE_ENTITLEMENTS_PATH" ]; then
      echo "ERROR: APPLE_ENTITLEMENTS_PATH does not exist: $APPLE_ENTITLEMENTS_PATH" >&2
      exit 1
    fi
    CODESIGN_ARGS+=(--entitlements "$APPLE_ENTITLEMENTS_PATH")
  fi
  # Sign nested executable bundles/frameworks/dylibs inside-out before signing the app bundle.
  find "$CONTENTS_DIR" \( -name "*.dylib" -o -name "*.framework" -o -name "*.appex" -o -name "*.xpc" \) -print0 \
    | while IFS= read -r -d '' item; do
        codesign --force --options runtime --timestamp --sign "$SIGNING_IDENTITY" "$item"
      done
  codesign "${CODESIGN_ARGS[@]}" "$HELPERS_DIR/holm"
  codesign "${CODESIGN_ARGS[@]}" "$MACOS_DIR/Holm"
  codesign "${CODESIGN_ARGS[@]}" "$APP_DIR"
  SIGNING_MODE="developer-id"
else
  echo "==> No APPLE_SIGNING_IDENTITY set; ad-hoc signing $APP_DIR (not notarized)..."
  codesign --force --sign - "$HELPERS_DIR/holm"
  codesign --force --deep --sign - "$APP_DIR"
  SIGNING_MODE="adhoc"
fi

codesign --verify --strict "$HELPERS_DIR/holm"
codesign --verify --deep --strict "$APP_DIR"
touch "$APP_DIR"

echo "==> Packaged Holm.app successfully!"
echo "    App Bundle:   $APP_DIR"
echo "    Version:      $APP_VERSION ($APP_BUILD)"
echo "    Signing Mode: $SIGNING_MODE"
echo "    Launch via:   open \"$APP_DIR\""
echo "    Or run:       ./scripts/run-macos.sh"
