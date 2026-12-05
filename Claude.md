# CLAUDE.md

## Git
- **🚫 NEVER EVER auto-commit code**
  - User MUST review code before commit
  - ONLY commit when user explicitly says "提交代码" or "commit"
  - NEVER commit automatically after completing tasks
- No AI traces in commit messages (no emojis, no "Generated with Claude Code", no "Co-Authored-By")
- Simple commit format: `<type>: <brief description>` (single line, no bullet points or detailed explanation)

## Vue
- ❌ Don't add comments

## Windows Local Build (from WSL2)
- Use `pnpm build:win` (runs `scripts/build-win.sh`) or `pnpm build:win -- --run` to build and test the Windows binary locally without waiting for GitHub Actions (defaults to fast incremental `debug` mode with DevTools; pass `--release` for an optimized release binary).
- It builds `dist/` in WSL, mirrors source + `dist/` to `%LOCALAPPDATA%\WSLForward-build` via `robocopy.exe` (preserving Windows `target/` for fast incremental builds), and compiles via `cargo.exe build --features tauri/custom-protocol` so `dist/` assets are embedded (without `tauri/custom-protocol`, Tauri runs in dev mode looking for `http://localhost:1420`).
- Output: `%LOCALAPPDATA%\WSLForward-build\WSLForward.exe` (or `WSLForward-new.exe` if the old process is still running in the tray).
