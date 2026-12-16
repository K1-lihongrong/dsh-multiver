#!/usr/bin/env bash
# v0.4.4 GAP-034：构建 Linux AppImage，并嵌入 AppImageUpdate 更新信息 / 生成 .zsync。
# 用法：bash scripts/build-appimage.sh（建议先运行 scripts/prepare-linux-runtime.sh）
set -euo pipefail
cd "$(dirname "$0")/.."
REPO_ROOT="$(pwd)"

VERSION="$(node -p "require('./src-tauri/tauri.conf.json').version")"
BUNDLE_DIR="src-tauri/target/release/bundle/appimage"
APP="$REPO_ROOT/$BUNDLE_DIR/dsh-multiver_${VERSION}_amd64.AppImage"
APP_DIR="$REPO_ROOT/$BUNDLE_DIR/dsh-multiver.AppDir"
ZSYNC="${APP}.zsync"
ZSYNC_BASENAME="dsh-multiver_${VERSION}_amd64.AppImage.zsync"

UPDATE_INFO="${LDAI_UPDATE_INFORMATION:-gh-releases-zsync|K1-lihongrong|dsh-multiver|latest|dsh-multiver_*_amd64.AppImage.zsync}"
export LDAI_UPDATE_INFORMATION="$UPDATE_INFO"

# 清掉可能由上一次构建遗留在 src-tauri/ 或仓库根的 .zsync，确保本次产物新鲜。
rm -f "$REPO_ROOT/src-tauri/$ZSYNC_BASENAME" "$REPO_ROOT/$ZSYNC_BASENAME"

pnpm tauri build --bundles appimage

if [ ! -f "$APP" ]; then
  echo "未找到 AppImage：$APP" >&2
  exit 1
fi

check_update_info() {
  if command -v readelf >/dev/null 2>&1; then
    readelf -p .upd_info "$1" 2>/dev/null | grep -Fq "$UPDATE_INFO"
  else
    strings "$1" 2>/dev/null | grep -Fq "$UPDATE_INFO"
  fi
}

# Tauri 的 linuxdeploy 插件可能把 .zsync 生成在 src-tauri/ 或仓库根（取决于 cwd）。
# 若 AppImage 已内嵌 update info 且找到配套 .zsync，直接移动到 AppImage 旁即可。
for CANDIDATE in "$REPO_ROOT/src-tauri/$ZSYNC_BASENAME" "$REPO_ROOT/$ZSYNC_BASENAME"; do
  if [ -s "$CANDIDATE" ] && check_update_info "$APP"; then
    mv -f "$CANDIDATE" "$ZSYNC"
    break
  fi
done

# 兜底：若 Tauri/linuxdeploy 插件未写入 update info 或没有生成 .zsync，用 Tauri 缓存中的 appimagetool 重新打包。
if [ ! -s "$ZSYNC" ] || ! check_update_info "$APP"; then
  echo "Tauri 插件未产出可用的 update info/.zsync，使用 appimagetool 后处理…"
  CACHE_DIR="${XDG_CACHE_HOME:-$HOME/.cache}/tauri"
  PLUGIN="$(find "$CACHE_DIR" -maxdepth 1 -name 'linuxdeploy-plugin-appimage*.AppImage' -print -quit 2>/dev/null || true)"
  if [ -z "$PLUGIN" ] || [ ! -f "$PLUGIN" ]; then
    echo "找不到 linuxdeploy-plugin-appimage.AppImage（$CACHE_DIR）；请先运行一次 pnpm tauri build --bundles appimage" >&2
    exit 1
  fi
  if [ ! -d "$APP_DIR" ]; then
    echo "找不到 AppDir：$APP_DIR" >&2
    exit 1
  fi
  TMP="$(mktemp -d)"
  trap 'rm -rf "$TMP"' EXIT
  ( cd "$TMP" && "$PLUGIN" --appimage-extract >/dev/null )
  OUT="$TMP/dsh-multiver_${VERSION}_amd64.AppImage"
  export PATH="$TMP/squashfs-root/appimagetool-prefix/usr/bin:$PATH"
  # appimagetool 会把 .zsync 生成在当前工作目录，因此必须在 $TMP 内执行。
  ( cd "$TMP" && "$TMP/squashfs-root/usr/bin/appimagetool" --no-appstream -u "$UPDATE_INFO" "$APP_DIR" "$OUT" )
  test -s "$OUT"
  test -s "${OUT}.zsync"
  mv -f "$OUT" "$APP"
  mv -f "${OUT}.zsync" "$ZSYNC"
  rm -rf "$TMP"
  trap - EXIT
fi

# 清理任何残留 .zsync（只保留 bundle/appimage 下的那一份）
rm -f "$REPO_ROOT/src-tauri/$ZSYNC_BASENAME" "$REPO_ROOT/$ZSYNC_BASENAME"
check_update_info "$APP" || { echo "AppImage 未包含预期 update info" >&2; exit 1; }
test -s "$ZSYNC" || { echo "缺少 .zsync：$ZSYNC" >&2; exit 1; }
echo "AppImage 已生成并内嵌 update info：$APP"
ls -lh "$APP" "$ZSYNC"
