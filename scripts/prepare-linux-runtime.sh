#!/usr/bin/env bash
# v0.4.3：为 Linux AppImage 准备内置运行时包（Node 22 + pnpm 独立版）。
# 产物：src-tauri/resources/runtime-linux-x64.tar.gz（不进 git，由 CI / 本地构建前生成）。
set -euo pipefail
cd "$(dirname "$0")/.."

NODE_VERSION="${NODE_VERSION:-22.19.0}"
PNPM_VERSION="${PNPM_VERSION:-12.11.2}"
OUT="src-tauri/resources/runtime-linux-x64.tar.gz"
TMP=".tmp/runtime-build"

if [ "${SKIP_RUNTIME_REPACK:-}" != "1" ] && [ -f "$OUT" ] && [ "$(wc -c < "$OUT")" -gt 10000000 ] && [ "${FORCE_RUNTIME_REPACK:-}" != "1" ]; then
  echo "运行时包已存在：$OUT（FORCE_RUNTIME_REPACK=1 可强制重建）"
  ls -lh "$OUT"
  exit 0
fi

rm -rf "$TMP"
mkdir -p "$TMP/src" "$TMP/dl" src-tauri/resources

fetch() {
  local url="$1" dest="$2" mirror="${3:-}"
  if curl --fail --location --retry 3 --connect-timeout 20 --max-time 600 -o "$dest" "$url"; then
    return 0
  fi
  if [ -n "$mirror" ]; then
    echo "主源失败，尝试镜像：$mirror"
    curl --fail --location --retry 3 --connect-timeout 20 --max-time 600 -o "$dest" "$mirror"
    return 0
  fi
  return 1
}

echo "下载 Node v${NODE_VERSION}（linux-x64）…"
NODE_TAR="$TMP/dl/node.tar.xz"
fetch "https://nodejs.org/dist/v${NODE_VERSION}/node-v${NODE_VERSION}-linux-x64.tar.xz" "$NODE_TAR" \
  "https://npmmirror.com/mirrors/node/v${NODE_VERSION}/node-v${NODE_VERSION}-linux-x64.tar.xz"
tar -xJf "$NODE_TAR" -C "$TMP/src"
mv "$TMP/src/node-v${NODE_VERSION}-linux-x64" "$TMP/src/node"

echo "下载 pnpm v${PNPM_VERSION}（linux-x64 独立版）…"
PNPM_TGZ="$TMP/dl/pnpm.tgz"
fetch "https://registry.npmjs.org/@pnpm/exe.linux-x64/-/exe.linux-x64-${PNPM_VERSION}.tgz" "$PNPM_TGZ" \
  "https://registry.npmmirror.com/@pnpm/exe.linux-x64/-/exe.linux-x64-${PNPM_VERSION}.tgz"
mkdir -p "$TMP/src/pnpm"
tar -xzf "$PNPM_TGZ" -C "$TMP/src/pnpm" --strip-components=1

chmod +x "$TMP/src/node/bin/node" "$TMP/src/node/bin/npm" "$TMP/src/node/bin/npx" "$TMP/src/pnpm/pnpm"
# 校验运行：Node 版本必须匹配；pnpm 独立版在构建机上可直接执行。
"$TMP/src/node/bin/node" --version | grep -q "v${NODE_VERSION}"
"$TMP/src/pnpm/pnpm" --version >/dev/null

tar --owner=0 --group=0 --numeric-owner -czf "$OUT" -C "$TMP/src" node pnpm
rm -rf "$TMP"
echo "已生成：$OUT"
ls -lh "$OUT"

