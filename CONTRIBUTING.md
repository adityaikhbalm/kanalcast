# Contributing to KanalCast

Thank you for your interest in contributing to KanalCast!

## Prerequisites

- **Rust** (stable toolchain with `clippy`)
- **Node.js** 22.18+ (24 LTS recommended) and **pnpm** 10+
- **FFmpeg & FFprobe** on `PATH` (optional for compiling, required for media workflows)
- On Linux without GTK/WebKit2GTK Tauri system libraries installed, scope Rust commands to `-p kanalcast-core -p kanalcast-cli` instead of `--workspace`.

## Local Development Setup

```bash
# Install frontend dependencies (locked)
pnpm install --frozen-lockfile

# Run frontend type-check, unit tests, and production bundle
pnpm check:ui
pnpm test:ui
pnpm build:ui

# Run Rust lints (workspace + lean CLI without vision-onnx) and unit tests (locked)
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo clippy --locked -p kanalcast-cli --all-targets -- -D warnings
cargo test --locked -p kanalcast-core -p kanalcast-cli

# Launch the desktop app in development mode
pnpm tauri:dev
```

## Pull Request Workflow

1. Create a focused feature or fix branch from `main` (e.g. `feat/short-name` or `fix/short-name`).
2. Keep PR titles, descriptions, and code comments in **English** using Conventional Commits style (`feat(...)`, `fix(...)`, `chore(...)`, `docs(...)`).
3. Ensure all local checks pass before pushing:
   - `pnpm check:ui`
   - `pnpm test:ui`
   - `pnpm build:ui`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
   - `cargo clippy --locked -p kanalcast-cli --all-targets -- -D warnings`
   - `cargo test --locked -p kanalcast-core -p kanalcast-cli`
4. Never commit `.env`, `secrets.local.json`, SQLite `.db` files, API keys, OAuth tokens, or personal URLs.
5. If bumping the application version, keep all 5 version declarations synchronized (`Cargo.toml`, `package.json`, `apps/desktop/package.json`, `apps/desktop/src-tauri/tauri.conf.json`, and `apps/desktop/src/lib/api.ts`) and run `cargo check --workspace` to update `Cargo.lock`.
6. Open a Pull Request against `main` and wait for all required CI and security checks (`Test Rust Core, CLI & Svelte UI`, `Windows Compile Check (Tauri v2 & Workspace)`, `Secret Scan (Gitleaks)`, `Dependency Vulnerability Audit (RustSec & pnpm)`, and `Version Sync & Privacy Guard`) to pass green.

## Reporting Bugs & Suggesting Features

- For bugs or feature ideas, use the structured templates under **Issues -> New issue**.
- For security issues, follow [SECURITY.md](SECURITY.md) and report privately instead of opening a public issue.
