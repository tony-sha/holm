#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

DO_EXPORT=0
ARCHIVE_PATH="$ROOT_DIR/build/ios/Holm.xcarchive"
EXPORT_PATH="$ROOT_DIR/build/ios/export"
SCHEME="Holm"
CONFIGURATION="Release"

while [ "$#" -gt 0 ]; do
  case "$1" in
    --export)
      DO_EXPORT=1
      shift
      ;;
    --archive-path)
      ARCHIVE_PATH="$2"
      shift 2
      ;;
    --export-path)
      EXPORT_PATH="$2"
      shift 2
      ;;
    -h|--help)
      cat <<'EOF'
Usage: ./scripts/archive-ios-testflight.sh [--export] [--archive-path <path>] [--export-path <path>]

Archives the iOS Holm app for App Store Connect / TestFlight.
Requires APPLE_TEAM_ID to be set in the environment (never commit real Team IDs).
EOF
      exit 0
      ;;
    *)
      echo "Unknown argument: $1" >&2
      exit 1
      ;;
  esac
done

TEAM_ID="${APPLE_TEAM_ID:-}"
if [ -z "$TEAM_ID" ]; then
  echo "ERROR: APPLE_TEAM_ID must be set (10-character Apple Developer Team ID)." >&2
  exit 1
fi
if ! [[ "$TEAM_ID" =~ ^[A-Z0-9]{10}$ ]]; then
  echo "ERROR: APPLE_TEAM_ID must be 10 uppercase alphanumeric characters." >&2
  exit 1
fi

XCFRAMEWORK_PATH="$ROOT_DIR/apple/Frameworks/HolmCore.xcframework"
if [ ! -d "$XCFRAMEWORK_PATH" ]; then
  echo "==> HolmCore.xcframework not found; running scripts/build-xcframework.sh..."
  "$ROOT_DIR/scripts/build-xcframework.sh"
fi

mkdir -p "$(dirname "$ARCHIVE_PATH")"

echo "==> Archiving $SCHEME ($CONFIGURATION) for iOS..."
xcodebuild archive \
  -project "$ROOT_DIR/apple/Holm.xcodeproj" \
  -scheme "$SCHEME" \
  -configuration "$CONFIGURATION" \
  -destination "generic/platform=iOS" \
  -archivePath "$ARCHIVE_PATH" \
  DEVELOPMENT_TEAM="$TEAM_ID" \
  CODE_SIGN_STYLE=Automatic \
  -allowProvisioningUpdates

if [ "$DO_EXPORT" -eq 1 ]; then
  TEMPLATE_PLIST="$ROOT_DIR/packaging/ios/ExportOptions-AppStore.plist"
  if [ ! -f "$TEMPLATE_PLIST" ]; then
    echo "ERROR: Missing export options template: $TEMPLATE_PLIST" >&2
    exit 1
  fi
  TMP_PLIST="$(mktemp -t holm-export-options.XXXXXX.plist)"
  trap 'rm -f "$TMP_PLIST"' EXIT
  sed "s/YOUR_TEAM_ID/${TEAM_ID}/g" "$TEMPLATE_PLIST" > "$TMP_PLIST"
  plutil -lint "$TMP_PLIST"

  mkdir -p "$EXPORT_PATH"
  echo "==> Exporting archive for App Store Connect / TestFlight..."
  xcodebuild -exportArchive \
    -archivePath "$ARCHIVE_PATH" \
    -exportPath "$EXPORT_PATH" \
    -exportOptionsPlist "$TMP_PLIST" \
    -allowProvisioningUpdates
fi

echo "==> Done: $ARCHIVE_PATH"
