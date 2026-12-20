#!/usr/bin/env bash
# Prepare the multi-platform Xcode project (apple/Holm.xcodeproj) for building / running on
# an iPhone or the iOS Simulator. Zero external dependencies: only the system Python 3 is
# needed (xcodegen is NOT required). Safe to re-run (idempotent).
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

APPLE_DIR="$ROOT_DIR/apple"
PROJECT="$APPLE_DIR/Holm.xcodeproj"
PBXPROJ="$PROJECT/project.pbxproj"
CONFIG_DIR="$APPLE_DIR/Config"
LOCAL_XCCONFIG="$CONFIG_DIR/LocalSigning.xcconfig"
LOCAL_EXAMPLE="$CONFIG_DIR/LocalSigning.xcconfig.example"
XCFRAMEWORK_PATH="$APPLE_DIR/Frameworks/HolmCore.xcframework"
FFI_SWIFT_PATH="$APPLE_DIR/HolmKit/Sources/HolmCoreFFI/holm_ffi.swift"
ICON_PNG="$APPLE_DIR/HolmApp/Resources/Assets.xcassets/AppIcon.appiconset/AppIcon-1024.png"

REBUILD_RUST=0
REGEN_ICONS=0
REGEN_XCODEPROJ=0
RUN_VERIFY=0
TEAM_ID=""
BUNDLE_PREFIX=""

usage() {
  cat <<'EOF'
Usage: ./scripts/setup-ios-project.sh [options]

Checks the toolchain, makes sure HolmCore.xcframework, the iOS app icon and
apple/Holm.xcodeproj exist, creates the gitignored apple/Config/LocalSigning.xcconfig
(from LocalSigning.xcconfig.example) and verifies the project lists both app targets.

Options:
  --team <TEAM_ID>          write DEVELOPMENT_TEAM into LocalSigning.xcconfig (10 chars,
                            your own Apple Developer / Personal Team id)
  --bundle-prefix <prefix>  write HOLM_BUNDLE_ID_PREFIX (reverse-DNS, must be unique per
                            Apple account; final bundle id is <prefix>.app)
  --rebuild-rust            force ./scripts/build-xcframework.sh
  --regen-icons             force ./scripts/generate-app-icon.sh
  --regen-xcodeproj         force `python3 scripts/gen_xcodeproj.py`
  --verify                  also run HolmMac + iOS Xcode build verification
  -h, --help                show this help

Nothing personal is ever written to tracked files; LocalSigning.xcconfig is gitignored.
EOF
}

while [ "$#" -gt 0 ]; do
  case "$1" in
    --team)
      [ "$#" -ge 2 ] || { echo "ERROR: --team needs a value" >&2; exit 1; }
      TEAM_ID="$2"
      shift 2
      ;;
    --bundle-prefix)
      [ "$#" -ge 2 ] || { echo "ERROR: --bundle-prefix needs a value" >&2; exit 1; }
      BUNDLE_PREFIX="$2"
      shift 2
      ;;
    --rebuild-rust)
      REBUILD_RUST=1
      shift
      ;;
    --regen-icons)
      REGEN_ICONS=1
      shift
      ;;
    --regen-xcodeproj)
      REGEN_XCODEPROJ=1
      shift
      ;;
    --verify)
      RUN_VERIFY=1
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "Unknown argument: $1" >&2
      usage >&2
      exit 1
      ;;
  esac
done

if [ -n "$TEAM_ID" ] && ! printf '%s' "$TEAM_ID" | grep -Eq '^[A-Z0-9]{10}$'; then
  echo "ERROR: --team must be a 10-character Apple Team ID (A-Z, 0-9)" >&2
  exit 1
fi
if [ -n "$BUNDLE_PREFIX" ] && ! printf '%s' "$BUNDLE_PREFIX" | grep -Eq '^[A-Za-z0-9]([A-Za-z0-9-]*[A-Za-z0-9])?(\.[A-Za-z0-9]([A-Za-z0-9-]*[A-Za-z0-9])?)+$'; then
  echo "ERROR: --bundle-prefix must look like a reverse-DNS prefix, e.g. com.example.me.holm" >&2
  exit 1
fi

# ---------------------------------------------------------------------------------------
echo "==> Checking toolchain..."
MISSING=0
for cmd in swift xcodebuild python3 plutil; do
  if command -v "$cmd" >/dev/null 2>&1; then
    echo "    ok: $cmd"
  else
    echo "    MISSING: $cmd" >&2
    MISSING=1
  fi
done
if [ "$MISSING" -ne 0 ]; then
  echo "ERROR: install Xcode 16+ (with command line tools) and re-run." >&2
  exit 1
fi

NEED_RUST=0
if [ "$REBUILD_RUST" -eq 1 ] || [ ! -d "$XCFRAMEWORK_PATH" ] || [ ! -f "$FFI_SWIFT_PATH" ]; then
  NEED_RUST=1
fi

if [ "$NEED_RUST" -eq 1 ]; then
  for cmd in cargo rustup; do
    if ! command -v "$cmd" >/dev/null 2>&1; then
      echo "ERROR: $cmd is required to build HolmCore.xcframework (https://rustup.rs)" >&2
      exit 1
    fi
  done
  INSTALLED_TARGETS="$(rustup target list --installed 2>/dev/null || true)"
  for target in aarch64-apple-darwin aarch64-apple-ios aarch64-apple-ios-sim; do
    if ! printf '%s\n' "$INSTALLED_TARGETS" | grep -qx "$target"; then
      echo "ERROR: missing Rust target $target; run: rustup target add $target" >&2
      exit 1
    fi
  done
  echo "    ok: cargo, rustup and the 3 Apple Rust targets"
else
  echo "    (cargo/rustup checks skipped: HolmCore.xcframework already present)"
fi

# ---------------------------------------------------------------------------------------
if [ "$NEED_RUST" -eq 1 ]; then
  echo "==> Building HolmCore.xcframework + UniFFI bindings..."
  "$ROOT_DIR/scripts/build-xcframework.sh"
else
  echo "==> HolmCore.xcframework and holm_ffi.swift present (use --rebuild-rust to rebuild)"
fi

if [ "$REGEN_ICONS" -eq 1 ] || [ ! -f "$ICON_PNG" ]; then
  echo "==> Generating app icons..."
  "$ROOT_DIR/scripts/generate-app-icon.sh"
else
  echo "==> iOS AppIcon-1024.png present (use --regen-icons to regenerate)"
fi

if [ "$REGEN_XCODEPROJ" -eq 1 ] || [ ! -f "$PBXPROJ" ]; then
  echo "==> Generating Holm.xcodeproj (pure python3, no xcodegen)..."
  python3 "$ROOT_DIR/scripts/gen_xcodeproj.py"
else
  echo "==> Holm.xcodeproj present (use --regen-xcodeproj to regenerate)"
fi

# ---------------------------------------------------------------------------------------
# Insert or replace "KEY = VALUE" in the local xcconfig (also replaces a commented example).
set_local_setting() {
  local key="$1" value="$2" tmp
  tmp="$(mktemp "${TMPDIR:-/tmp}/holm-xcconfig.XXXXXX")"
  awk -v key="$key" -v value="$value" '
    BEGIN { done = 0 }
    {
      line = $0
      stripped = line
      sub(/^\/\/ */, "", stripped)
      if (!done && index(stripped, key " =") == 1) {
        print key " = " value
        done = 1
      } else {
        print line
      }
    }
    END { if (!done) print key " = " value }
  ' "$LOCAL_XCCONFIG" > "$tmp"
  mv "$tmp" "$LOCAL_XCCONFIG"
}

if [ ! -f "$LOCAL_XCCONFIG" ]; then
  echo "==> Creating gitignored apple/Config/LocalSigning.xcconfig from the example template..."
  cp "$LOCAL_EXAMPLE" "$LOCAL_XCCONFIG"
else
  echo "==> apple/Config/LocalSigning.xcconfig already exists (kept)"
fi
if [ -n "$TEAM_ID" ]; then
  set_local_setting DEVELOPMENT_TEAM "$TEAM_ID"
  echo "    set DEVELOPMENT_TEAM (local file only)"
fi
if [ -n "$BUNDLE_PREFIX" ]; then
  set_local_setting HOLM_BUNDLE_ID_PREFIX "$BUNDLE_PREFIX"
  echo "    set HOLM_BUNDLE_ID_PREFIX=$BUNDLE_PREFIX"
fi

# ---------------------------------------------------------------------------------------
echo "==> Verifying Xcode project..."
plutil -lint "$PBXPROJ" >/dev/null
python3 "$ROOT_DIR/scripts/gen_xcodeproj.py" --check >/dev/null || {
  echo "WARNING: committed project.pbxproj differs from scripts/gen_xcodeproj.py output;" >&2
  echo "         run ./scripts/setup-ios-project.sh --regen-xcodeproj to sync it." >&2
}
LIST_OUT="$(xcodebuild -project "$PROJECT" -list 2>&1)" || {
  printf '%s\n' "$LIST_OUT" >&2
  echo "ERROR: xcodebuild -list failed" >&2
  exit 1
}
for target in Holm HolmMac; do
  if ! printf '%s\n' "$LIST_OUT" | grep -Eq "^[[:space:]]+${target}$"; then
    echo "ERROR: target '$target' not found in $PROJECT" >&2
    exit 1
  fi
done
echo "    targets: Holm (iOS), HolmMac (macOS)"

has_ios_sim_runtime() {
  xcrun simctl list runtimes -j 2>/dev/null | python3 -c '
import json, sys
try:
    data = json.load(sys.stdin)
except Exception:
    sys.exit(1)
for rt in data.get("runtimes", []):
    if not rt.get("isAvailable", False):
        continue
    plat = (rt.get("platform") or "").lower()
    ident = (rt.get("identifier") or "").lower()
    name = (rt.get("name") or "").lower()
    if plat == "ios" or "simruntime.ios-" in ident or name.startswith("ios "):
        sys.exit(0)
sys.exit(1)
'
}

if has_ios_sim_runtime; then
  echo "    iOS Simulator runtime: installed"
else
  echo "    INFO: No iOS Simulator runtime installed on this host (xcrun simctl runtime list has no iOS runtime)."
  echo "          Simulator builds and actool require downloading an iOS runtime via Xcode > Settings > Components (or xcodebuild -downloadPlatform iOS)."
fi

if [ "$RUN_VERIFY" -eq 1 ]; then
  XCODE_VERIFY_DIR="$ROOT_DIR/build/XcodeVerify"
  echo "==> Verifying HolmMac (macOS) Xcode build..."
  xcodebuild -project "$PROJECT" \
    -scheme HolmMac \
    -destination 'platform=macOS' \
    -derivedDataPath "$XCODE_VERIFY_DIR/DerivedData" \
    CODE_SIGNING_ALLOWED=NO \
    build

  if has_ios_sim_runtime; then
    echo "==> Verifying Holm (iOS Simulator) unsigned Xcode build..."
    xcodebuild -project "$PROJECT" \
      -scheme Holm \
      -destination 'generic/platform=iOS Simulator' \
      -derivedDataPath "$XCODE_VERIFY_DIR/DerivedData" \
      CODE_SIGNING_ALLOWED=NO \
      build
  else
    echo "==> Testing Holm (generic/platform=iOS) unsigned Xcode build..."
    IOS_LOG="$XCODE_VERIFY_DIR/ios-device-fallback.log"
    mkdir -p "$XCODE_VERIFY_DIR"
    set +e
    xcodebuild -project "$PROJECT" \
      -scheme Holm \
      -destination 'generic/platform=iOS' \
      -derivedDataPath "$XCODE_VERIFY_DIR/DerivedData" \
      CODE_SIGNING_ALLOWED=NO \
      build >"$IOS_LOG" 2>&1
    IOS_RC=$?
    set -e
    if [ "$IOS_RC" -eq 0 ]; then
      echo "    INFO: iOS Simulator runtime not installed; verified generic/platform=iOS unsigned build instead."
    elif grep -Eq 'is not installed|No available simulator runtimes|Unable to find a destination|Found no destinations' "$IOS_LOG"; then
      echo "    INFO: generic/platform=iOS also hit missing iOS runtime/platform component on this host; falling back to HolmMac + SwiftPM arm64-apple-ios18.0-simulator + Xcode Holm target build (skipping actool)."
      IOS_SIM_SDK="$(xcrun --sdk iphonesimulator --show-sdk-path)"
      swift build --package-path "$APPLE_DIR" \
        --target HolmKit \
        --sdk "$IOS_SIM_SDK" \
        --triple arm64-apple-ios18.0-simulator \
        -Xswiftc -warnings-as-errors
      xcodebuild -project "$PROJECT" \
        -target Holm \
        -sdk iphonesimulator \
        -configuration Debug \
        SYMROOT="$XCODE_VERIFY_DIR/Products" \
        OBJROOT="$XCODE_VERIFY_DIR/Intermediates" \
        ARCHS=arm64 \
        ONLY_ACTIVE_ARCH=YES \
        ASSETCATALOG_COMPILER_APPICON_NAME= \
        CODE_SIGNING_ALLOWED=NO \
        build
    else
      cat "$IOS_LOG" >&2
      exit "$IOS_RC"
    fi
  fi
fi

cat <<'EOF'

==> Ready. Next steps

  Simulator (no signing needed):
    open apple/Holm.xcodeproj, pick scheme "Holm" + an iPhone simulator, press Cmd+R.

  Real iPhone with a free personal Apple ID (no paid program, no iCloud entitlement):
    1. Xcode > Settings > Accounts: add your Apple ID (creates a "Personal Team").
    2. ./scripts/setup-ios-project.sh --team <YOUR_TEAM_ID> --bundle-prefix com.<you>.holm
       (or edit apple/Config/LocalSigning.xcconfig by hand; it is gitignored).
    3. Plug in the iPhone, trust the Mac, enable Settings > Privacy & Security > Developer Mode.
    4. Open apple/Holm.xcodeproj, scheme "Holm", choose your iPhone, press Cmd+R.
    5. First launch: iPhone Settings > General > VPN & Device Management > trust your developer
       profile. Free profiles expire after 7 days; just press Cmd+R again to re-sign.

  macOS app: scheme "HolmMac" (ad-hoc "Sign to Run Locally", no team needed).
EOF
