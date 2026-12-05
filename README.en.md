# WSLForward

> A modern Windows GUI for WSL2 port forwarding (`netsh portproxy`), live service discovery, Windows Firewall LAN toggles, and auto-watch policies — zero command line needed.

[中文文档](README.md)

---

## Screenshots

> Supports **English & Chinese UI** with **Light / Dark themes** (screenshots below mix 中文 & English interfaces and adapt automatically to GitHub's color theme).

### 1. Port Forwarding Rules (Pin to Top · Fold Ranges · Card / List Views)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="./docs/screenshots/rules-dark.png">
  <source media="(prefers-color-scheme: light)" srcset="./docs/screenshots/rules-light.png">
  <img alt="Port Forwarding Rules screenshot" src="./docs/screenshots/rules-light.png">
</picture>

### 2. Active Services (English UI · Smart Categories · Batch Local / LAN Exposure)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="./docs/screenshots/services-dark.png">
  <source media="(prefers-color-scheme: light)" srcset="./docs/screenshots/services-light.png">
  <img alt="Active Services screenshot" src="./docs/screenshots/services-light.png">
</picture>

### 3. Settings (Optional Tray / Tray-less Resident · EN/ZH System Fonts)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="./docs/screenshots/settings-dark.png">
  <source media="(prefers-color-scheme: light)" srcset="./docs/screenshots/settings-light.png">
  <img alt="Settings screenshot" src="./docs/screenshots/settings-light.png">
</picture>

---

## Highlights (v2.0)

- **Instant Cold Start**: Native Win32 COM firewall enumeration (`INetFwPolicy2`), native `TokenElevation` admin check, progressive rules-first rendering, and async WSL / Docker background population
- **Port Forwarding Rules**: Switch between Card and List views, fold consecutive port ranges, pin critical rules to the top (preserved even while offline), and 1-click sync after WSL2 IP changes
- **Active Service Discovery**: Auto-discovers WSL2 listeners across distros plus Docker containers, classifies into `Vite / Frontend / Docker / Backend / Database / AI Tools / Other`, supports batch forwarding, and bridges `127.0.0.1`-only servers cleanly
- **Auto-Watch Policies & Safety**: Auto-forward by port range, process name, Docker project, or distro with conflict auto-shift, idle rule cleanup, and 1-click Emergency Stop
- **Tailored UX**: Direct-exit default (keeps existing `netsh` forwards active with 0 idle RAM) or optional background resident mode (with tray icon or tray-less instant wake-up), customizable quick sidebar panels, separate English/Chinese system fonts, and in-app updates

## Requirements

- Windows 10 / 11
- WSL2
- **Administrator privileges** required to manage Windows `netsh portproxy` and firewall rules (re-launch elevated in one click from the sidebar)

## Installation

Download the latest release from [Releases](https://github.com/InsHomePgup/WSLForward/releases):

- `WSLForward_x.x.x_x64-setup.exe` — NSIS installer (supports in-app update checks & auto-upgrade)
- `WSLForward_x.x.x_x64-portable.zip` — portable single executable (extract and run)

No extra runtime required — WebView2 is pre-installed on Windows 10 / 11.

## Build from Source

**Prerequisites:** Rust (stable), Node.js 24+, pnpm

```bash
git clone https://github.com/InsHomePgup/WSLForward.git
cd WSLForward
pnpm install --ignore-scripts
pnpm tauri build
```

The installer will be output to `src-tauri/target/release/bundle/`.

## Tech Stack

| Layer | Technology |
|-------|-----------|
| Frontend | Vue 3 + TypeScript + Vite |
| Styling | UnoCSS (Tailwind-compatible) |
| Backend | Rust (Tauri v2 + Win32 COM / Registry / GDI) |
| Updater | `tauri-plugin-updater` + `tauri-plugin-process` |
| Packaging | Tauri bundler (NSIS) + Portable |
| CI | GitHub Actions (windows-latest) |
