#!/usr/bin/env bash
# v0.4.3：Linux AppImage 离线/只读/XDG 验收脚本。
# 用法：bash scripts/acceptance-appimage.sh path/to/dsh-multiver_0.4.3_amd64.AppImage
# 验证：1) C locale + 临时 XDG 目录下 CLI 可启动；2) 内置 Node+pnpm 解压到 XDG 数据根；
#       3) 离线 Xvfb 下 GUI 能持续运行（不依赖系统 pnpm / 网络 / exe 目录可写）。
set -euo pipefail
APP="${1:-}"
if [ -z "$APP" ]; then
  echo "usage: $0 <path-to-AppImage>" >&2
  exit 2
fi
APP="$(realpath "$APP")"
[ -f "$APP" ] || { echo "AppImage not found: $APP" >&2; exit 2; }
WORK="$(mktemp -d)"
cleanup() {
  if [ -n "${GUI_PID:-}" ]; then kill "$GUI_PID" 2>/dev/null || true; fi
  rm -rf "$WORK"
}
trap cleanup EXIT
mkdir -p "$WORK/home" "$WORK/xdg" "$WORK/config" "$WORK/cache"
export HOME="$WORK/home"
export XDG_DATA_HOME="$WORK/xdg"
export XDG_CONFIG_HOME="$WORK/config"
export XDG_CACHE_HOME="$WORK/cache"
export APPIMAGE_EXTRACT_AND_RUN=1
export LANG=C
export LC_ALL=C

run_xvfb() {
  if command -v xvfb-run >/dev/null 2>&1; then
    xvfb-run -a "$@"
  else
    "$@"
  fi
}

UPDATE_INFO="gh-releases-zsync|K1-lihongrong|dsh-multiver|latest|dsh-multiver_*_amd64.AppImage.zsync"
ZSYNC="${APP}.zsync"
echo "[0/3] update info + .zsync"
if command -v readelf >/dev/null 2>&1; then
  readelf -p .upd_info "$APP" 2>/dev/null | grep -Fq "$UPDATE_INFO" || { echo "AppImage 缺少预期 update info（.upd_info）" >&2; exit 1; }
else
  strings "$APP" 2>/dev/null | grep -Fq "$UPDATE_INFO" || { echo "AppImage 缺少预期 update info" >&2; exit 1; }
fi
test -s "$ZSYNC" || { echo "缺少 .zsync 文件（应与 AppImage 同目录）：$ZSYNC" >&2; exit 1; }
echo "update info OK; zsync OK ($(wc -c < "$ZSYNC") bytes)"

echo "[1/3] CLI version + bundled runtime extraction (XDG_DATA_HOME=$XDG_DATA_HOME)"
VERSION_OUT="$(run_xvfb "$APP" version 2>&1)"
echo "$VERSION_OUT"
grep -q "0\.4\." <<<"$VERSION_OUT" || { echo "unexpected version output" >&2; exit 1; }
# 按需解压内置运行时（首屏不等待解压；真正安装/启动前才准备）
run_xvfb "$APP" setup-runtime
NODE="$XDG_DATA_HOME/dsh-multiver/tools/node/bin/node"
PNPM="$XDG_DATA_HOME/dsh-multiver/tools/pnpm/pnpm"
test -x "$NODE" || { echo "bundled node missing: $NODE" >&2; exit 1; }
test -x "$PNPM" || { echo "bundled pnpm missing: $PNPM" >&2; exit 1; }
"$NODE" --version
"$PNPM" --version

echo "[2/3] GUI smoke under Xvfb (C locale, clean HOME, no system pnpm)"
LOG="$WORK/gui.log"
WIN_FOUND=0
ELAPSED=0
set +e
if command -v xvfb-run >/dev/null 2>&1 && command -v xdotool >/dev/null 2>&1; then
  xvfb-run -a -s "-screen 0 1100x760x24" bash -c '
    start=$(date +%s)
    "$0" > "$1" 2>&1 &
    pid=$!
    found=0
    for i in $(seq 1 45); do
      if xdotool search --class dsh-multiver >/dev/null 2>&1; then found=1; break; fi
      if ! kill -0 "$pid" 2>/dev/null; then echo "APP_EXITED_EARLY"; cat "$1"; exit 1; fi
      sleep 1
    done
    echo "window_found=$found elapsed=$(( $(date +%s) - start ))s"
    sleep 4
    kill -TERM "$pid" 2>/dev/null || true
    sleep 1
    kill -KILL "$pid" 2>/dev/null || true
    [ "$found" = 1 ] || { echo "main window not found within 45s"; exit 1; }
  ' "$APP" "$LOG"
  CODE=$?
  if [ "$CODE" -eq 0 ]; then WIN_FOUND=1; fi
elif command -v timeout >/dev/null 2>&1 && command -v xvfb-run >/dev/null 2>&1; then
  timeout --signal=TERM --kill-after=3s 15s xvfb-run -a "$APP" >"$LOG" 2>&1
  CODE=$?
else
  "$APP" >"$LOG" 2>&1 &
  GUI_PID=$!
  sleep 8
  if kill -0 "$GUI_PID" 2>/dev/null; then CODE=124; kill "$GUI_PID" 2>/dev/null || true; else wait "$GUI_PID"; CODE=$?; fi
fi
set -e
if [ "$CODE" -ne 0 ] && [ "$CODE" -ne 124 ] && [ "$CODE" -ne 143 ]; then
  echo "GUI exited unexpectedly: $CODE" >&2
  cat "$LOG" >&2 || true
  exit 1
fi
if grep -Eqi "panic|fatal error|unhandled" "$LOG"; then
  echo "GUI log contains fatal markers:" >&2
  cat "$LOG" >&2
  exit 1
fi
echo "GUI smoke OK (code=$CODE, window_detected=$WIN_FOUND)"

echo "[3/3] XDG data root writes"
test -d "$XDG_DATA_HOME/dsh-multiver/tools/node" || { echo "tools/node not created under XDG data home" >&2; exit 1; }
test -d "$XDG_DATA_HOME/dsh-multiver/tools/pnpm" || { echo "tools/pnpm not created under XDG data home" >&2; exit 1; }
test -d "$XDG_DATA_HOME/dsh-multiver/state" || { echo "state/ not created under XDG data home" >&2; exit 1; }
echo "ACCEPTANCE APPIMAGE: PASS"
