#!/usr/bin/env bash
set -euo pipefail

MIN_RUSTC_MINOR=82
REQUIRED_TARGETS=(
  "aarch64-apple-darwin"
  "aarch64-apple-ios"
  "aarch64-apple-ios-sim"
)

echo "==> Checking Rust toolchain..."
if ! command -v rustc >/dev/null 2>&1; then
  echo "ERROR: rustc not found. Install Rust via https://rustup.rs" >&2
  exit 1
fi

RUSTC_VER="$(rustc --version | awk '{print $2}')"
RUSTC_MAJOR="$(echo "$RUSTC_VER" | cut -d. -f1)"
RUSTC_MINOR="$(echo "$RUSTC_VER" | cut -d. -f2)"
echo "Found rustc $RUSTC_VER"

if [ "$RUSTC_MAJOR" -lt 1 ] || { [ "$RUSTC_MAJOR" -eq 1 ] && [ "$RUSTC_MINOR" -lt "$MIN_RUSTC_MINOR" ]; }; then
  echo "ERROR: rustc >= 1.$MIN_RUSTC_MINOR required, found $RUSTC_VER. Run 'rustup update stable'." >&2
  exit 1
fi

if ! command -v rustup >/dev/null 2>&1; then
  echo "ERROR: rustup not found." >&2
  exit 1
fi

INSTALLED_TARGETS="$(rustup target list --installed)"
MISSING_TARGETS=()
for target in "${REQUIRED_TARGETS[@]}"; do
  if ! echo "$INSTALLED_TARGETS" | grep -qx "$target"; then
    MISSING_TARGETS+=("$target")
  fi
done

if [ "${#MISSING_TARGETS[@]}" -gt 0 ]; then
  echo "Installing missing Rust targets: ${MISSING_TARGETS[*]}"
  rustup target add "${MISSING_TARGETS[@]}"
fi

echo "All required targets installed:"
for target in "${REQUIRED_TARGETS[@]}"; do
  echo "  - $target"
done

echo "==> Checking Xcode & Swift..."
if ! command -v xcodebuild >/dev/null 2>&1; then
  echo "ERROR: xcodebuild not found. Install Xcode and run 'xcode-select --switch'." >&2
  exit 1
fi
xcodebuild -version
swift --version

echo "==> Environment bootstrap check passed."
