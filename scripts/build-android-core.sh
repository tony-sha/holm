#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

# Remap local absolute build paths out of Rust crates, Cargo registry, rustup sysroot, and bundled C sources
# (e.g. libsqlite3-sys) so distributed Android `.so` binaries never embed local `/Users/<user>/...` or `$HOME` paths.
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
C_REMAP_FLAGS="-ffile-prefix-map=${ROOT_DIR}=/holm-src -ffile-prefix-map=${CARGO_HOME_DIR}=/holm-cargo -ffile-prefix-map=${RUSTUP_HOME_DIR}=/holm-rustup -ffile-prefix-map=${HOME}=/holm-home -ffile-prefix-map=/Users=/users"
export CFLAGS="${CFLAGS:+$CFLAGS }${C_REMAP_FLAGS}"
export CXXFLAGS="${CXXFLAGS:+$CXXFLAGS }${C_REMAP_FLAGS}"
export RUST_BACKTRACE=0

ANDROID_MIN_SDK="${ANDROID_MIN_SDK:-26}"
JNI_LIBS_DIR="${HOLM_ANDROID_JNI_LIBS_DIR:-$ROOT_DIR/android/app/src/main/jniLibs}"
KOTLIN_OUT_DIR="${HOLM_ANDROID_KOTLIN_OUT_DIR:-$ROOT_DIR/android/app/src/main/java/uniffi/holm_ffi}"
BUILD_TMP_DIR="$ROOT_DIR/target/uniffi-android"
VERIFY_NO_LOCAL_PATHS=1
SKIP_BINDINGS=0
ABIS=("arm64-v8a" "x86_64")

while [ "$#" -gt 0 ]; do
  case "$1" in
    --jni-out)
      JNI_LIBS_DIR="$2"
      shift 2
      ;;
    --kotlin-out)
      KOTLIN_OUT_DIR="$2"
      shift 2
      ;;
    --abi)
      ABIS=("$2")
      shift 2
      ;;
    --min-sdk)
      ANDROID_MIN_SDK="$2"
      shift 2
      ;;
    --skip-bindings)
      SKIP_BINDINGS=1
      shift
      ;;
    --verify-no-local-paths)
      VERIFY_NO_LOCAL_PATHS=1
      shift
      ;;
    *)
      echo "Unknown argument: $1" >&2
      exit 1
      ;;
  esac
done

# Resolve Android SDK/NDK without hardcoding user-specific paths.
if [ -z "${ANDROID_NDK_HOME:-}" ]; then
  if [ -n "${ANDROID_HOME:-}" ] && [ -d "$ANDROID_HOME/ndk" ]; then
    LATEST_NDK="$(ls -1d "$ANDROID_HOME/ndk/"* 2>/dev/null | sort -V | tail -n 1 || true)"
    if [ -n "$LATEST_NDK" ]; then
      export ANDROID_NDK_HOME="$LATEST_NDK"
    fi
  elif [ -n "${ANDROID_SDK_ROOT:-}" ] && [ -d "$ANDROID_SDK_ROOT/ndk" ]; then
    LATEST_NDK="$(ls -1d "$ANDROID_SDK_ROOT/ndk/"* 2>/dev/null | sort -V | tail -n 1 || true)"
    if [ -n "$LATEST_NDK" ]; then
      export ANDROID_NDK_HOME="$LATEST_NDK"
    fi
  fi
fi

if [ -z "${ANDROID_NDK_HOME:-}" ] || [ ! -d "$ANDROID_NDK_HOME" ]; then
  echo "ERROR: ANDROID_NDK_HOME is not set or does not exist." >&2
  exit 1
fi

if ! command -v cargo-ndk >/dev/null 2>&1; then
  echo "ERROR: cargo-ndk is required (install via: cargo install cargo-ndk)." >&2
  exit 1
fi

LLVM_STRIP="$(find "$ANDROID_NDK_HOME/toolchains/llvm/prebuilt" -maxdepth 3 -name llvm-strip \( -type f -o -type l \) 2>/dev/null | head -n 1 || true)"
if [ -z "$LLVM_STRIP" ] || [ ! -x "$LLVM_STRIP" ]; then
  echo "ERROR: Could not locate executable llvm-strip inside ANDROID_NDK_HOME ($ANDROID_NDK_HOME)" >&2
  exit 1
fi

# Note: cargo-ndk passes host-style flags cleanly; disable Android-only rustflags leakage when building host bindgen.
if [ "$SKIP_BINDINGS" -eq 0 ]; then
  echo "==> Building holm-ffi host dynamic library for uniffi-bindgen metadata..."
  cargo build -p holm-ffi --lib --release

  UNAME_S="$(uname -s)"
  case "$UNAME_S" in
    Darwin)
      HOST_LIB="$ROOT_DIR/target/release/libholm_ffi.dylib"
      ;;
    Linux)
      HOST_LIB="$ROOT_DIR/target/release/libholm_ffi.so"
      ;;
    *)
      echo "ERROR: Unsupported host OS for uniffi-bindgen: $UNAME_S" >&2
      exit 1
      ;;
  esac

  if [ ! -f "$HOST_LIB" ]; then
    echo "ERROR: Expected host dynamic library at $HOST_LIB" >&2
    exit 1
  fi

  echo "==> Generating Kotlin bindings via built-in uniffi-bindgen..."
  rm -rf "$BUILD_TMP_DIR"
  mkdir -p "$BUILD_TMP_DIR/generated" "$KOTLIN_OUT_DIR"

  cargo run -p holm-ffi --release --bin uniffi-bindgen -- generate \
    --library "$HOST_LIB" \
    --language kotlin \
    --out-dir "$BUILD_TMP_DIR/generated"

  KT_FILE="$(find "$BUILD_TMP_DIR/generated" -name 'holm_ffi.kt' -type f | head -n 1)"
  if [ -z "$KT_FILE" ]; then
    echo "ERROR: uniffi-bindgen did not produce holm_ffi.kt" >&2
    find "$BUILD_TMP_DIR/generated" -type f >&2
    exit 1
  fi

  cp "$KT_FILE" "$KOTLIN_OUT_DIR/holm_ffi.kt"

  # Fix two known UniFFI 0.29 Kotlin codegen collisions without modifying crates/holm-ffi:
  # 1. `FfiFlatNodeKind.List` shadows `kotlin.collections.List<...>` inside the sealed class body.
  # 2. `HolmFfiException` variants with field `message` collide with `Throwable.message`.
  python3 - "$KOTLIN_OUT_DIR/holm_ffi.kt" <<'PYEOF'
import sys
from pathlib import Path

path = Path(sys.argv[1])
text = path.read_text(encoding="utf-8")

# 1. Qualify List< inside sealed class FfiFlatNodeKind { ... }
start_marker = "sealed class FfiFlatNodeKind {"
end_marker = "\n    companion object\n}"
s_idx = text.find(start_marker)
if s_idx != -1:
    e_idx = text.find(end_marker, s_idx)
    if e_idx != -1:
        block = text[s_idx:e_idx]
        block = block.replace(": List<", ": kotlin.collections.List<")
        text = text[:s_idx] + block + text[e_idx:]

# 2. Rename HolmFfiException variant `message` field to `errorMessage`
exc_start = text.find("sealed class HolmFfiException")
assert exc_start != -1, "HolmFfiException declaration not found in holm_ffi.kt"
err_conv_start = text.find("public object FfiConverterTypeHolmFfiError", exc_start)
assert err_conv_start != -1, "FfiConverterTypeHolmFfiError not found in holm_ffi.kt"
next_obj = text.find("\n/**\n * @suppress\n */", err_conv_start)
end_idx = next_obj if next_obj != -1 else len(text)
block = text[exc_start:end_idx]
block = block.replace("val `message`: kotlin.String", "val `errorMessage`: kotlin.String")
block = block.replace('get() = "message=${ `message` }"', 'get() = `errorMessage`')
block = block.replace("value.`message`", "value.`errorMessage`")
text = text[:exc_start] + block + text[end_idx:]

# 3. Avoid API 33 java.lang.ref.Cleaner NewApi lint errors on minSdk 26 by using UniffiJnaCleaner directly.
old_cleaner = """private fun UniffiCleaner.Companion.create(): UniffiCleaner =
    try {
        // For safety's sake: if the library hasn't been run in android_cleaner = true
        // mode, but is being run on Android, then we still need to think about
        // Android API versions.
        // So we check if java.lang.ref.Cleaner is there, and use that…
        java.lang.Class.forName("java.lang.ref.Cleaner")
        JavaLangRefCleaner()
    } catch (e: ClassNotFoundException) {
        // … otherwise, fallback to the JNA cleaner.
        UniffiJnaCleaner()
    }

private class JavaLangRefCleaner : UniffiCleaner {
    val cleaner = java.lang.ref.Cleaner.create()

    override fun register(value: Any, cleanUpTask: Runnable): UniffiCleaner.Cleanable =
        JavaLangRefCleanable(cleaner.register(value, cleanUpTask))
}

private class JavaLangRefCleanable(
    val cleanable: java.lang.ref.Cleaner.Cleanable
) : UniffiCleaner.Cleanable {
    override fun clean() = cleanable.clean()
}"""
new_cleaner = """private fun UniffiCleaner.Companion.create(): UniffiCleaner = UniffiJnaCleaner()"""
if old_cleaner in text:
    text = text.replace(old_cleaner, new_cleaner)

path.write_text(text, encoding="utf-8")
PYEOF
fi

echo "==> Building libholm_ffi.so for ABIs: ${ABIS[*]} (platform API $ANDROID_MIN_SDK)..."
mkdir -p "$JNI_LIBS_DIR"

NDK_TARGET_ARGS=()
for abi in "${ABIS[@]}"; do
  NDK_TARGET_ARGS+=("-t" "$abi")
done

cargo ndk "${NDK_TARGET_ARGS[@]}" \
  --platform "$ANDROID_MIN_SDK" \
  -o "$JNI_LIBS_DIR" \
  build -p holm-ffi --lib --release

echo "==> Stripping .so binaries with llvm-strip..."
for abi in "${ABIS[@]}"; do
  SO_FILE="$JNI_LIBS_DIR/$abi/libholm_ffi.so"
  if [ ! -f "$SO_FILE" ]; then
    echo "ERROR: Missing expected Android library: $SO_FILE" >&2
    exit 1
  fi
  "$LLVM_STRIP" --strip-unneeded "$SO_FILE"
  ls -lh "$SO_FILE"
done

if [ "$VERIFY_NO_LOCAL_PATHS" -eq 1 ]; then
  echo "==> Verifying zero local path leaks in Android .so binaries..."
  for abi in "${ABIS[@]}"; do
    SO_FILE="$JNI_LIBS_DIR/$abi/libholm_ffi.so"
    if strings "$SO_FILE" | grep -E '/Users/' >/dev/null 2>&1; then
      echo "ERROR: Local /Users/ path leaked into $SO_FILE:" >&2
      strings "$SO_FILE" | grep -E '/Users/' | head -n 20 >&2
      exit 1
    fi
    if [ -n "${HOME:-}" ] && [ "$HOME" != "/" ]; then
      if strings "$SO_FILE" | grep -F "$HOME" >/dev/null 2>&1; then
        echo "ERROR: Local HOME path ($HOME) leaked into $SO_FILE" >&2
        exit 1
      fi
    fi
    echo "    OK: $SO_FILE (0 local path hits)"
  done
fi

echo "==> Done!"
echo "    JNI libs:        $JNI_LIBS_DIR"
if [ "$SKIP_BINDINGS" -eq 0 ]; then
  echo "    Kotlin bindings: $KOTLIN_OUT_DIR/holm_ffi.kt"
fi
