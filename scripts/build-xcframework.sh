#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

# Remap local absolute build paths out of Rust crates, Cargo registry, rustup sysroot, and bundled C sources
# (e.g. libsqlite3-sys) so distributed binaries never embed `/Users/<user>/...` paths.
CARGO_HOME_DIR="${CARGO_HOME:-$HOME/.cargo}"
RUSTUP_HOME_DIR="${RUSTUP_HOME:-$HOME/.rustup}"
SEP=$'\x1f'
REMAP_FLAGS=""
append_rustflag() {
  if [ -z "$REMAP_FLAGS" ]; then
    REMAP_FLAGS="$1"
  else
    REMAP_FLAGS="${REMAP_FLAGS}${SEP}$1"
  fi
}
if [ -n "${CARGO_ENCODED_RUSTFLAGS:-}" ]; then
  REMAP_FLAGS="$CARGO_ENCODED_RUSTFLAGS"
fi
append_rustflag "--remap-path-prefix=/Users=/users"
append_rustflag "--remap-path-prefix=${HOME}=/holm-home"
append_rustflag "--remap-path-prefix=${RUSTUP_HOME_DIR}=/holm-rustup"
append_rustflag "--remap-path-prefix=${CARGO_HOME_DIR}=/holm-cargo"
append_rustflag "--remap-path-prefix=${ROOT_DIR}=/holm-src"
export CARGO_ENCODED_RUSTFLAGS="$REMAP_FLAGS"
C_REMAP_FLAGS="-ffile-prefix-map=${ROOT_DIR}=/holm-src -ffile-prefix-map=${CARGO_HOME_DIR}=/holm-cargo -ffile-prefix-map=${RUSTUP_HOME_DIR}=/holm-rustup -ffile-prefix-map=${HOME}=/holm-home"
export CFLAGS="${CFLAGS:+$CFLAGS }${C_REMAP_FLAGS}"
export CXXFLAGS="${CXXFLAGS:+$CXXFLAGS }${C_REMAP_FLAGS}"
export RUST_BACKTRACE=0

SWIFT_OUT_DIR="${HOLM_SWIFT_OUT_DIR:-$ROOT_DIR/apple/HolmKit/Sources/HolmCoreFFI}"
XCFRAMEWORK_OUT="${HOLM_XCFRAMEWORK_OUT:-$ROOT_DIR/apple/Frameworks/HolmCore.xcframework}"
BUILD_TMP_DIR="$ROOT_DIR/target/uniffi-xcframework"
HEADERS_DIR="$BUILD_TMP_DIR/headers"
MACOS_ONLY=0

while [ "$#" -gt 0 ]; do
  case "$1" in
    --swift-out)
      SWIFT_OUT_DIR="$2"
      shift 2
      ;;
    --xcframework-out)
      XCFRAMEWORK_OUT="$2"
      shift 2
      ;;
    --macos-only)
      MACOS_ONLY=1
      shift
      ;;
    *)
      echo "Unknown argument: $1" >&2
      exit 1
      ;;
  esac
done

echo "==> Building holm-ffi host dynamic library for uniffi-bindgen metadata..."
cargo build -p holm-ffi --lib --release

HOST_DYLIB="$ROOT_DIR/target/release/libholm_ffi.dylib"
if [ ! -f "$HOST_DYLIB" ]; then
  echo "ERROR: Expected host dylib at $HOST_DYLIB" >&2
  exit 1
fi

echo "==> Generating Swift bindings via built-in uniffi-bindgen..."
rm -rf "$BUILD_TMP_DIR"
mkdir -p "$BUILD_TMP_DIR/generated" "$HEADERS_DIR" "$SWIFT_OUT_DIR" "$(dirname "$XCFRAMEWORK_OUT")"

cargo run -p holm-ffi --release --bin uniffi-bindgen -- generate \
  --library "$HOST_DYLIB" \
  --language swift \
  --out-dir "$BUILD_TMP_DIR/generated"

SWIFT_FILE="$(find "$BUILD_TMP_DIR/generated" -maxdepth 1 -name '*.swift' | head -n 1)"
HEADER_FILE="$(find "$BUILD_TMP_DIR/generated" -maxdepth 1 -name '*.h' | head -n 1)"
MODULEMAP_FILE="$(find "$BUILD_TMP_DIR/generated" -maxdepth 1 -name '*.modulemap' | head -n 1)"

if [ -z "$SWIFT_FILE" ] || [ -z "$HEADER_FILE" ] || [ -z "$MODULEMAP_FILE" ]; then
  echo "ERROR: uniffi-bindgen did not produce expected .swift / .h / .modulemap files" >&2
  ls -la "$BUILD_TMP_DIR/generated" >&2
  exit 1
fi

cp "$SWIFT_FILE" "$SWIFT_OUT_DIR/"
cp "$HEADER_FILE" "$HEADERS_DIR/"
cp "$MODULEMAP_FILE" "$HEADERS_DIR/module.modulemap"

if [ "$MACOS_ONLY" -eq 1 ]; then
  TARGETS=("aarch64-apple-darwin")
else
  TARGETS=(
    "aarch64-apple-darwin"
    "aarch64-apple-ios"
    "aarch64-apple-ios-sim"
  )
fi

for target in "${TARGETS[@]}"; do
  echo "==> Building holm-ffi staticlib for $target..."
  case "$target" in
    aarch64-apple-darwin)
      MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-15.0}" \
        cargo build -p holm-ffi --lib --release --target "$target"
      ;;
    aarch64-apple-ios|aarch64-apple-ios-sim)
      IPHONEOS_DEPLOYMENT_TARGET="${IPHONEOS_DEPLOYMENT_TARGET:-18.0}" \
        cargo build -p holm-ffi --lib --release --target "$target"
      ;;
    *)
      cargo build -p holm-ffi --lib --release --target "$target"
      ;;
  esac
done

DARWIN_LIB="$ROOT_DIR/target/aarch64-apple-darwin/release/libholm_ffi.a"
IOS_LIB="$ROOT_DIR/target/aarch64-apple-ios/release/libholm_ffi.a"
IOS_SIM_LIB="$ROOT_DIR/target/aarch64-apple-ios-sim/release/libholm_ffi.a"

if [ "$MACOS_ONLY" -eq 1 ]; then
  if [ ! -f "$DARWIN_LIB" ]; then
    echo "ERROR: Missing built static library: $DARWIN_LIB" >&2
    exit 1
  fi
  echo "==> Packaging macOS-only XCFramework at $XCFRAMEWORK_OUT..."
  rm -rf "$XCFRAMEWORK_OUT"
  xcodebuild -create-xcframework \
    -library "$DARWIN_LIB" -headers "$HEADERS_DIR" \
    -output "$XCFRAMEWORK_OUT"
else
  for lib in "$DARWIN_LIB" "$IOS_LIB" "$IOS_SIM_LIB"; do
    if [ ! -f "$lib" ]; then
      echo "ERROR: Missing built static library: $lib" >&2
      exit 1
    fi
  done
  echo "==> Packaging XCFramework at $XCFRAMEWORK_OUT..."
  rm -rf "$XCFRAMEWORK_OUT"
  xcodebuild -create-xcframework \
    -library "$DARWIN_LIB" -headers "$HEADERS_DIR" \
    -library "$IOS_LIB" -headers "$HEADERS_DIR" \
    -library "$IOS_SIM_LIB" -headers "$HEADERS_DIR" \
    -output "$XCFRAMEWORK_OUT"
fi

echo "==> Done!"
echo "    Swift bindings: $SWIFT_OUT_DIR/$(basename "$SWIFT_FILE")"
echo "    XCFramework:    $XCFRAMEWORK_OUT"
