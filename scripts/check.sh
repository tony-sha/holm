#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

REBUILD_XCFRAMEWORK=0
while [ "$#" -gt 0 ]; do
  case "$1" in
    --with-xcframework)
      REBUILD_XCFRAMEWORK=1
      shift
      ;;
    *)
      echo "Unknown argument: $1" >&2
      exit 1
      ;;
  esac
done

echo "==> Checking seed JSON parity across seeds/, Apple HolmKit bundle, and Android assets..."
for seed in agent_approvals eval_cockpit agent_task_inbox local_knowledge_cards caffeine_tracker daily_ledger habit_pulse life_lab weekend_handoff decision_journal object_afterlife temp_rule_lab user_manual; do
  diff -u "$ROOT_DIR/seeds/${seed}.json" \
    "$ROOT_DIR/apple/HolmKit/Sources/HolmKit/Resources/Seeds/${seed}.json"
  diff -u "$ROOT_DIR/seeds/${seed}.json" \
    "$ROOT_DIR/android/app/src/main/assets/seeds/${seed}.json"
done

echo "==> Running cargo fmt --check..."
cargo fmt --all -- --check

echo "==> Running cargo clippy --workspace --all-targets -- -D warnings..."
cargo clippy --workspace --all-targets -- -D warnings

echo "==> Running cargo test --workspace..."
cargo test --workspace

XCFRAMEWORK_PATH="$ROOT_DIR/apple/Frameworks/HolmCore.xcframework"
if [ "$REBUILD_XCFRAMEWORK" -eq 1 ] || [ ! -d "$XCFRAMEWORK_PATH/ios-arm64-simulator" ]; then
  echo "==> Building HolmCore.xcframework and UniFFI Swift bindings..."
  "$ROOT_DIR/scripts/build-xcframework.sh"
fi

if [ ! -f "$ROOT_DIR/apple/HolmKit/Sources/HolmCoreFFI/holm_ffi.swift" ]; then
  echo "ERROR: Missing generated UniFFI bindings at apple/HolmKit/Sources/HolmCoreFFI/holm_ffi.swift" >&2
  exit 1
fi

echo "==> Running swift test (Swift 6 strict concurrency + warnings-as-errors)..."
swift test --package-path "$ROOT_DIR/apple" -Xswiftc -warnings-as-errors

echo "==> Building HolmMacApp (macOS 15, Swift 6 + warnings-as-errors)..."
swift build --package-path "$ROOT_DIR/apple" \
  --product HolmMacApp \
  -Xswiftc -warnings-as-errors

echo "==> Verifying HolmKit iOS 18 Simulator build (Swift 6 + warnings-as-errors)..."
IOS_SIM_SDK="$(xcrun --sdk iphonesimulator --show-sdk-path)"
swift build --package-path "$ROOT_DIR/apple" \
  --target HolmKit \
  --sdk "$IOS_SIM_SDK" \
  --triple arm64-apple-ios18.0-simulator \
  -Xswiftc -warnings-as-errors

echo "==> Typechecking HolmApp (iOS 18 Simulator, Swift 6 + warnings-as-errors)..."
swiftc -typecheck -swift-version 6 -warnings-as-errors \
  -target arm64-apple-ios18.0-simulator \
  -sdk "$IOS_SIM_SDK" \
  -I "$ROOT_DIR/apple/.build/arm64-apple-ios-simulator/debug/Modules" \
  -I "$XCFRAMEWORK_PATH/ios-arm64-simulator/Headers" \
  "$ROOT_DIR/apple/HolmApp/Shared/"*.swift \
  "$ROOT_DIR/apple/HolmApp/iOS/"*.swift

echo "==> Verifying zero-network dependency isolation across all 11 core Rust crates..."
CORE_CRATES=(
  holm-ir
  holm-expr
  holm-storage
  holm-sync
  holm-runtime
  holm-validator
  holm-agent-bridge
  holm-model-hub
  holm-html
  holm-cli
  holm-ffi
)
for crate in "${CORE_CRATES[@]}"; do
  TREE_OUT="$(cargo tree -p "$crate" -e normal --prefix none)"
  if printf '%s\n' "$TREE_OUT" | grep -E '^(tokio|reqwest|hyper|ureq|holm-eval) '; then
    echo "ERROR: $crate must not depend on tokio/reqwest/hyper/ureq/holm-eval (zero-network invariant)" >&2
    exit 1
  fi
done

echo "==> Running localization and anti-jargon gates..."
python3 "$ROOT_DIR/scripts/check-l10n.py"
python3 "$ROOT_DIR/scripts/check-jargon.py"

echo "==> Checking personal signing isolation..."
if git ls-files --error-unmatch apple/Config/LocalSigning.xcconfig >/dev/null 2>&1; then
  echo "ERROR: apple/Config/LocalSigning.xcconfig must NOT be tracked by git!" >&2
  exit 1
fi
if grep -Eq '^[[:space:]]*DEVELOPMENT_TEAM[[:space:]]*=[[:space:]]*[A-Za-z0-9]+' \
  "$ROOT_DIR/apple/Config/Base.xcconfig" \
  "$ROOT_DIR/apple/Holm.xcodeproj/project.pbxproj"; then
  echo "ERROR: Non-empty DEVELOPMENT_TEAM found in tracked Xcode config!" >&2
  exit 1
fi

echo "==> Verifying iOS 24-bit opaque AppIcon..."
IOS_ICON_PNG="$ROOT_DIR/apple/HolmApp/Resources/Assets.xcassets/AppIcon.appiconset/AppIcon-1024.png"
if [ ! -f "$IOS_ICON_PNG" ]; then
  echo "ERROR: Missing iOS app icon at $IOS_ICON_PNG (run ./scripts/generate-app-icon.sh)" >&2
  exit 1
fi
ICON_W="$(sips -g pixelWidth "$IOS_ICON_PNG" | awk '/pixelWidth:/ {print $2}')"
ICON_H="$(sips -g pixelHeight "$IOS_ICON_PNG" | awk '/pixelHeight:/ {print $2}')"
ICON_ALPHA="$(sips -g hasAlpha "$IOS_ICON_PNG" | awk '/hasAlpha:/ {print $2}')"
if [ "$ICON_W" != "1024" ] || [ "$ICON_H" != "1024" ] || [ "$ICON_ALPHA" != "no" ]; then
  echo "ERROR: Invalid iOS app icon (${ICON_W}x${ICON_H}, hasAlpha=${ICON_ALPHA}); expected 1024x1024 hasAlpha=no" >&2
  exit 1
fi

echo "==> Verifying Xcode project (zero xcodegen dependency)..."
XCODE_PROJECT="$ROOT_DIR/apple/Holm.xcodeproj"
plutil -lint "$XCODE_PROJECT/project.pbxproj"
python3 "$ROOT_DIR/scripts/gen_xcodeproj.py" --check
XCODE_LIST_OUT="$(xcodebuild -project "$XCODE_PROJECT" -list 2>&1)"
printf '%s\n' "$XCODE_LIST_OUT"
for target in Holm HolmMac; do
  if ! printf '%s\n' "$XCODE_LIST_OUT" | grep -Eq "^[[:space:]]+${target}$"; then
    echo "ERROR: Expected target '$target' missing from $XCODE_PROJECT" >&2
    exit 1
  fi
done

XCODE_BUILD_DIR="$ROOT_DIR/build/XcodeCheck"
mkdir -p "$XCODE_BUILD_DIR"

echo "==> Building HolmMac (macOS 15) via xcodebuild..."
xcodebuild -project "$XCODE_PROJECT" \
  -scheme HolmMac \
  -destination 'platform=macOS' \
  -derivedDataPath "$XCODE_BUILD_DIR/DerivedData" \
  CODE_SIGNING_ALLOWED=NO \
  build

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
  echo "==> Building Holm (generic/platform=iOS Simulator, unsigned) via xcodebuild..."
  xcodebuild -project "$XCODE_PROJECT" \
    -scheme Holm \
    -destination 'generic/platform=iOS Simulator' \
    -derivedDataPath "$XCODE_BUILD_DIR/DerivedData" \
    CODE_SIGNING_ALLOWED=NO \
    build
else
  echo "INFO: No iOS Simulator runtime installed on host (xcrun simctl runtime list has no iOS runtime)."
  echo "==> Trying fallback: Holm (generic/platform=iOS, unsigned) via xcodebuild..."
  IOS_FALLBACK_LOG="$XCODE_BUILD_DIR/ios-device-fallback.log"
  set +e
  xcodebuild -project "$XCODE_PROJECT" \
    -scheme Holm \
    -destination 'generic/platform=iOS' \
    -derivedDataPath "$XCODE_BUILD_DIR/DerivedData" \
    CODE_SIGNING_ALLOWED=NO \
    build >"$IOS_FALLBACK_LOG" 2>&1
  IOS_RC=$?
  set -e
  if [ "$IOS_RC" -eq 0 ]; then
    echo "INFO: iOS Simulator runtime is not installed; generic/platform=iOS unsigned build (including actool) succeeded instead."
  elif grep -Eq 'is not installed|No available simulator runtimes|Unable to find a destination|Found no destinations' "$IOS_FALLBACK_LOG"; then
    echo "INFO: generic/platform=iOS also hit missing iOS platform/simulator runtime on host:"
    grep -E 'error:' "$IOS_FALLBACK_LOG" | head -n 5 || true
    echo "==> Fallback: building Xcode target Holm (-sdk iphonesimulator, skipping actool)..."
    xcodebuild -project "$XCODE_PROJECT" \
      -target Holm \
      -sdk iphonesimulator \
      -configuration Debug \
      SYMROOT="$XCODE_BUILD_DIR/Products" \
      OBJROOT="$XCODE_BUILD_DIR/Intermediates" \
      ARCHS=arm64 \
      ONLY_ACTIVE_ARCH=YES \
      ASSETCATALOG_COMPILER_APPICON_NAME= \
      CODE_SIGNING_ALLOWED=NO \
      build
  else
    cat "$IOS_FALLBACK_LOG" >&2
    exit "$IOS_RC"
  fi
fi

echo "==> All checks passed!"
