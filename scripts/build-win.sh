#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

PROFILE="debug"
RUN_AFTER=false

for arg in "$@"; do
  case "$arg" in
    --release)
      PROFILE="release"
      ;;
    --run)
      RUN_AFTER=true
      ;;
    *)
      echo "Unknown option: $arg (supported: --release, --run)" >&2
      exit 1
      ;;
  esac
done

echo "==> [1/4] Building frontend (pnpm build)..."
pnpm build

WIN_LOCALAPPDATA="$(cmd.exe /c "echo %LOCALAPPDATA%" </dev/null 2>/dev/null | tr -d '\r\n')"
if [ -z "$WIN_LOCALAPPDATA" ]; then
  echo "Error: failed to resolve Windows %LOCALAPPDATA%" >&2
  exit 1
fi

SRC_WIN="$(wslpath -w "$ROOT_DIR")"
DEST_WIN="${WIN_LOCALAPPDATA}\\WSLForward-build"
DEST_WSL="$(wslpath -u "$DEST_WIN")"

echo "==> [2/4] Syncing project to ${DEST_WIN} (preserving Windows Cargo cache)..."
mkdir -p "$DEST_WSL"
set +e
robocopy.exe "$SRC_WIN" "$DEST_WIN" /MIR /XD target node_modules .git /NFL /NDL /NJH /NJS /NP </dev/null >/dev/null
RC=$?
set -e
if [ "$RC" -ge 8 ]; then
  echo "Error: robocopy failed with exit code $RC" >&2
  exit "$RC"
fi

echo "==> [3/4] Compiling Windows ${PROFILE} binary via cargo.exe..."
CARGO_WIN="$(command -v cargo.exe || echo "/mnt/c/Users/${WIN_LOCALAPPDATA#*\\Users\\}/../.cargo/bin/cargo.exe")"
if [ ! -x "$CARGO_WIN" ] && [ -x "/mnt/c/Users/$(whoami)/.cargo/bin/cargo.exe" ]; then
  CARGO_WIN="/mnt/c/Users/$(whoami)/.cargo/bin/cargo.exe"
fi

CARGO_ARGS=(build --features tauri/custom-protocol --manifest-path "${DEST_WIN}\\src-tauri\\Cargo.toml")
if [ "$PROFILE" = "release" ]; then
  CARGO_ARGS=(build --release --features tauri/custom-protocol --manifest-path "${DEST_WIN}\\src-tauri\\Cargo.toml")
fi
"$CARGO_WIN" "${CARGO_ARGS[@]}" </dev/null

echo "==> [4/4] Staging WSLForward.exe..."
EXE_SRC="${DEST_WSL}/src-tauri/target/${PROFILE}/wslforward.exe"
EXE_DST="${DEST_WSL}/WSLForward.exe"
OUT_WIN="${DEST_WIN}\\WSLForward.exe"

if cp -f "$EXE_SRC" "$EXE_DST" 2>/dev/null; then
  :
else
  EXE_DST="${DEST_WSL}/WSLForward-new.exe"
  OUT_WIN="${DEST_WIN}\\WSLForward-new.exe"
  cp -f "$EXE_SRC" "$EXE_DST"
  echo "Note: WSLForward.exe is currently running/locked, staged as WSLForward-new.exe"
fi

echo ""
echo "Build complete (${PROFILE}):"
echo "  Windows path : ${OUT_WIN}"
echo "  WSL path     : ${EXE_DST}"
echo ""
echo "Run as Administrator from PowerShell or WSL:"
echo "  powershell.exe -Command \"Start-Process '${OUT_WIN}' -Verb RunAs\""

if [ "$RUN_AFTER" = true ]; then
  powershell.exe -NoProfile -Command "Start-Process '${OUT_WIN}' -Verb RunAs" </dev/null
fi
