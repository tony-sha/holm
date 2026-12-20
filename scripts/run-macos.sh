#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

REBUILD=0
DIRECT=0
BUILD_ARGS=()
while [ "$#" -gt 0 ]; do
  case "$1" in
    --rebuild)
      REBUILD=1
      shift
      ;;
    --direct)
      DIRECT=1
      shift
      ;;
    --debug|--release)
      REBUILD=1
      BUILD_ARGS+=("$1")
      shift
      ;;
    -h|--help)
      cat <<'EOF'
Usage: ./scripts/run-macos.sh [--rebuild] [--debug|--release] [--direct]

Packages build/Holm.app (when missing or when --rebuild/--debug/--release is passed)
and launches it with `open build/Holm.app` (forwarding allowlisted Model Hub API key
environment variables via `--env` without logging secret values) or runs the binary
directly when `--direct` is passed.
EOF
      exit 0
      ;;
    *)
      echo "Unknown argument: $1" >&2
      exit 1
      ;;
  esac
done

APP_DIR="$ROOT_DIR/build/Holm.app"
if [ "$REBUILD" -eq 1 ] || [ ! -d "$APP_DIR" ]; then
  "$ROOT_DIR/scripts/package-macos-app.sh" ${BUILD_ARGS[@]+"${BUILD_ARGS[@]}"}
fi

if [ "$DIRECT" -eq 1 ]; then
  echo "==> Launching $APP_DIR/Contents/MacOS/Holm directly..."
  exec "$APP_DIR/Contents/MacOS/Holm"
fi

WHITELIST_ENV_VARS=(
  OPENAI_API_KEY
  ANTHROPIC_API_KEY
  GEMINI_API_KEY
  DEEPSEEK_API_KEY
  DASHSCOPE_API_KEY
  OPENROUTER_API_KEY
)
OPEN_ENV_ARGS=()
FORWARDED_ENV_NAMES=()

for var_name in "${WHITELIST_ENV_VARS[@]}"; do
  eval "var_value=\"\${${var_name}:-}\""
  if [ -n "$var_value" ]; then
    OPEN_ENV_ARGS+=(--env "${var_name}=${var_value}")
    FORWARDED_ENV_NAMES+=("$var_name")
  fi
done

if [ "${#FORWARDED_ENV_NAMES[@]}" -gt 0 ]; then
  echo "==> Forwarding allowlisted API key env vars (values redacted): ${FORWARDED_ENV_NAMES[*]}"
fi

echo "==> Launching $APP_DIR..."
open ${OPEN_ENV_ARGS[@]+"${OPEN_ENV_ARGS[@]}"} "$APP_DIR"
