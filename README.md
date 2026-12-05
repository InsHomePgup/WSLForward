# WSLForward

> Windows 下的 WSL2 端口转发与服务发现工具 —— 零命令行自动发现 WSL2 / Docker 服务、一键切换本机或局域网访问、配置自动监听策略与内置应用内更新。

[English](README.en.md)

---

## 界面预览

> 支持**中英文界面**与**浅色 / 深色主题**（下方截图穿插展示中文与 English 界面，并随 GitHub 深浅色主题自动切换）。

### 1. 端口转发规则（置顶保活 · 连续段折叠 · 卡片/列表切换）

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="./docs/screenshots/rules-dark.png">
  <source media="(prefers-color-scheme: light)" srcset="./docs/screenshots/rules-light.png">
  <img alt="端口转发规则页面截图" src="./docs/screenshots/rules-light.png">
</picture>

### 2. 活跃服务（English 界面 · 6 类智能分类 · 批量切换本机 / 局域网）

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="./docs/screenshots/services-dark.png">
  <source media="(prefers-color-scheme: light)" srcset="./docs/screenshots/services-light.png">
  <img alt="活跃服务页面截图" src="./docs/screenshots/services-light.png">
</picture>

### 3. 应用设置（可选托盘 / 无托盘静默常驻 · 中英独立系统字体）

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="./docs/screenshots/settings-dark.png">
  <source media="(prefers-color-scheme: light)" srcset="./docs/screenshots/settings-light.png">
  <img alt="应用设置页面截图" src="./docs/screenshots/settings-light.png">
</picture>

---

## 核心特性（v2.0）

- **超快冷启动与原生性能**：防火墙查询采用原生 Win32 COM（`INetFwPolicy2`），权限检测采用原生 Token API，支持首屏「转发规则」渐进秒开与异步 WSL / Docker 状态补齐
- **端口转发规则管理**：卡片 / 列表双模式切换、连续端口段自动折叠、规则固定置顶保活（停服不回收，常驻顶部）、WSL2 IP 一键同步
- **活跃服务智能发现**：自动发现多发行版 WSL2 监听服务与 Docker 容器，智能划分为 `Vite / 前端 / Docker / 后端 / 数据库 / AI 工具 / 其他`，支持批量转发与仅 `127.0.0.1` 绑定桥接
- **自动监听策略 & 安全护栏**：支持按端口段、进程名、Docker 项目或发行版配置自动转发策略；支持冲突自动顺延、按需清理未运行规则与一键急停
- **可定制界面与后台模式**：默认关闭即直接退出（已生效的 `netsh` 规则不受影响）；也可开启后台常驻（可选显示托盘或无托盘静默秒唤）与开机后台启动；支持自选侧边栏快捷面板及独立设置中英文系统字体

## 系统要求

- Windows 10 / 11
- WSL2
- **需以管理员身份运行**才能操作 Windows `netsh portproxy` 与防火墙规则（非管理员启动可在侧边栏一键提权重启）

## 安装

从 [Releases](https://github.com/InsHomePgup/WSLForward/releases) 页面下载最新版本：

- `WSLForward_x.x.x_x64-setup.exe` — 安装版（支持应用内检查更新与自动升级）
- `WSLForward_x.x.x_x64-portable.zip` — 绿色便携版（解压即用）

无需额外运行时，WebView2 在 Windows 10 / 11 上已预装。

## 从源码构建

**前置条件：** Rust（stable）、Node.js 24+、pnpm

```bash
git clone https://github.com/InsHomePgup/WSLForward.git
cd WSLForward
pnpm install --ignore-scripts
pnpm tauri build
```

构建产物输出至 `src-tauri/target/release/bundle/`。

### WSL2 本地快速编译与调试 Windows 版本

在 WSL2 中开发时，可直接调用 Windows 侧 Rust 工具链进行增量本地构建：

```bash
# 极速增量调试构建（默认 debug 模式 + 内嵌前端资源，支持 DevTools）
pnpm build:win

# 编译完成后直接以管理员权限启动测试
pnpm build:win -- --run

# 如需本地出优化版 Release 包
pnpm build:win -- --release
```

- **产物位置**：`%LOCALAPPDATA%\WSLForward-build\WSLForward.exe`（若旧版仍在运行占用文件，会自动输出为 `WSLForward-new.exe`）。
- **实现要点**：[build-win.sh](scripts/build-win.sh) 先在 WSL2 编译前端 `dist/`，再通过 `robocopy.exe` 增量同步到 Windows 目录（保留 Windows 侧 `target/` 编译缓存），并携带 `--features tauri/custom-protocol` 内嵌前端资源。

## 技术栈

| 层级 | 技术 |
|------|------|
| 前端 | Vue 3 + TypeScript + Vite |
| 样式 | UnoCSS（兼容 Tailwind） |
| 后端 | Rust（Tauri v2 + Win32 COM / Registry / GDI） |
| 更新 | `tauri-plugin-updater` + `tauri-plugin-process` |
| 打包 | Tauri bundler（NSIS）+ Portable |
| CI | GitHub Actions（windows-latest） |
