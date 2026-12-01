## Summary
<!-- Briefly describe what changed and why -->

## Pre-Merge Checklist
- [ ] `pnpm --dir apps/desktop run check` and `pnpm --dir apps/desktop run build` pass with 0 errors
- [ ] `cargo clippy --workspace --all-targets --locked -- -D warnings` and `cargo test --workspace --locked` pass
- [ ] No API keys, tokens, `.env` files, or personal URLs are included in the commit
- [ ] Versions are synced across `Cargo.toml`, `package.json`, `apps/desktop/package.json`, `tauri.conf.json`, and `api.ts` (when bumping version)
