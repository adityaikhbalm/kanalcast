## Summary
<!-- Briefly describe what changed and why -->

## Pre-Merge Checklist
- [ ] `pnpm check:ui`, `pnpm test:ui`, and `pnpm build:ui` pass with 0 errors
- [ ] `cargo clippy --locked --workspace --all-targets -- -D warnings`, `cargo clippy --locked -p kanalcast-cli --all-targets -- -D warnings`, and `cargo test --locked -p kanalcast-core -p kanalcast-cli` pass
- [ ] No API keys, tokens, `.env` files, or personal URLs are included in the commit
- [ ] Versions are synced across `Cargo.toml`, `package.json`, `apps/desktop/package.json`, `tauri.conf.json`, and `api.ts` (when bumping version)
