## Ringkasan Perubahan
<!-- Jelaskan singkat apa yang diubah dan kenapa -->

## Checklist Sebelum Merge
- [ ] `pnpm --dir apps/desktop run check` & `pnpm --dir apps/desktop run build` lulus tanpa error
- [ ] `cargo clippy --workspace --all-targets --locked -- -D warnings` & `cargo test --workspace --locked` lulus
- [ ] Tidak ada API key, token, file `.env`, atau URL pribadi yang ikut masuk commit
- [ ] Versi sinkron di `Cargo.toml`, `package.json`, `apps/desktop/package.json`, `tauri.conf.json`, dan `api.ts` (jika bump versi)
