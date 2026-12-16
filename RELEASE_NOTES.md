# DSH 版本管理器 v0.4.4

> Linux AppImage 更新元数据与 `.zsync`（2026-12-17）

## 亮点

- **AppImage 内嵌 update info**：AppImage 内写入 `gh-releases-zsync|K1-lihongrong|dsh-multiver|latest|dsh-multiver_*_amd64.AppImage.zsync`，可用 AppImageUpdate 兼容工具检测更新。
- **Release 同时提供 `.zsync`**：与 AppImage 同名并排放置，支持二进制差分下载（不必每次下载完整约 158 MiB）；`.zsync` 也纳入 `SHA256SUMS.txt`。
- **不使用额外工具也能更新**：手动下载新的 AppImage 替换旧文件即可；数据根 `~/.local/share/dsh-multiver` 不受影响。
- **验收自动化**：`scripts/acceptance-appimage.sh` 与 `release.yml` smoke 均校验 `.upd_info` 与 `.zsync`；构建脚本 `scripts/build-appimage.sh` 保证本地/CI 一致。

## 验证记录

- 自动化：`cargo test --lib` 343 passed / 1 ignored；`contracts` 4 passed / 1 ignored；`staged_failures` 4 passed；E2E 92 passed；i18n 552 keys 五语一致；commands 93 一致；Windows fmt/clippy 干净。
- Windows 本地 exe：11,757,056 B（11.21 MiB，≤ 12 MB），SHA256 `264D48FE64D6EB42C551007AEB490083DD7355FD33B496E5404EEEEFE4C0EB31`；CLI `version` 输出 `dsh-multiver 0.4.4`；原生 UIA 冒烟 PASS（主窗口、版本 0.4.4、3 个已安装版本）。
- Linux 本地 AppImage：`dsh-multiver_0.4.4_amd64.AppImage` 192,981,496 B（184.04 MiB），SHA256 `0D67929617674350E2524E183619CA530B600F71518EFCF24E4DEFC509677B00`；`.zsync` 330,043 B，SHA256 `45C5EBC1B1D7D23A4795BA7C81873CB012997870F9CAD789FB2CB8C540456C5F`。
- `readelf -p .upd_info` / `appimageupdatetool --describe`：识别更新信息为 `gh-releases-zsync|K1-lihongrong|dsh-multiver|latest|dsh-multiver_*_amd64.AppImage.zsync`，类型为 “ZSync via GitHub Releases”。
- `scripts/acceptance-appimage.sh`：**PASS**（update info OK；zsync OK；CLI 0.4.4；内置运行时 Node v22.19.0；Xvfb 窗口 11s；XDG 写入）。
- GitHub Release v0.4.4 资产（均已校验，且与 `SHA256SUMS.txt` 一致）：
  - `dsh-multiver_0.4.4_amd64.AppImage` 165,841,400 B（SHA256 `621fb3c9808ed694f2b87b8afa6a088160878d2342040f42adfef8bdc258f6fa`）
  - `dsh-multiver_0.4.4_amd64.AppImage.zsync` 283,661 B（SHA256 `7b70544d1edfeaed7c83ae4bd40624f2e404526fe7f5e84077ec861cedf9c991`）
  - `dsh-multiver.exe` 11,655,680 B（SHA256 `28a6cb31f4f9c359103ed7a54e4182eeff07977a32285a23b3d48f07c324198a`）
  - `dsh-multiver-bridge-0.2.2.tgz` 37,250 B（SHA256 `4cebc24959e9675da09831ff6663ca5f613989a61f52c4deaa24f29eae41ee4a`）
- CI（`49875739230`）与 Build and Release（`49875752284`，verify / build / build-linux / publish-npm / release）均成功；build-linux smoke 通过 `.upd_info` / `.zsync` 校验。
- 对下载的 Release AppImage 运行 `appimageupdatetool --describe`：识别 “ZSync via GitHub Releases”，并正确拼出 `https://github.com/K1-lihongrong/dsh-multiver/releases/download/v0.4.4/dsh-multiver_0.4.4_amd64.AppImage.zsync`；`--check-for-update` 退出码 0（已是最新）。真实跨版本增量更新将在下一个 Release 验证。
- AppImage 目录 PR #10545 已评论 `/retest` 并说明 v0.4.4；当前仍等待维护者重跑测试/合并（外部流程）。

## 发布说明

- v0.4.4 已发布（2026-12-17，tag `v0.4.4` → `a4d0c04`）：<https://github.com/K1-lihongrong/dsh-multiver/releases/tag/v0.4.4>
