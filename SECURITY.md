# Security Policy

## Supported Versions

Only the latest release in the `0.4.x` line receives active security updates.

| Version | Supported |
| --- | --- |
| Latest `0.4.x` | Yes |
| Older `0.4.x` / `0.3.x` / `0.2.x` / `0.1.x` | No (please update to the latest release) |

## Reporting a Vulnerability

**Please do not report security vulnerabilities through public GitHub Issues.**

Instead, report them privately using GitHub Private Vulnerability Reporting:
- Open a private advisory at: https://github.com/adityaikhbalm/kanalcast/security/advisories/new

Include as much detail as possible:
- Affected component (`crates/core`, `crates/cli`, `apps/desktop`, or `.github/workflows`)
- Exact KanalCast version and operating system
- Reproduction steps or proof of concept
- Suggested mitigation or impact assessment

Please never include real API keys, OAuth client secrets, or personal tokens in reports.

## Release Integrity & Verification

Every official KanalCast release built by GitHub Actions includes:
1. **Ed25519 Updater Signatures (`*.sig` and `latest.json`)**: Verified cryptographically by the built-in Tauri v2 auto-updater before applying updates.
2. **SHA-256 Checksums (`SHA256SUMS.txt`)**: Published alongside every installer and CLI binary.

To verify a downloaded Windows installer locally in PowerShell:

```powershell
Get-FileHash .\KanalCast_0.4.0_x64-setup.exe -Algorithm SHA256
```

Compare the output hash against the matching entry in `SHA256SUMS.txt` from the official GitHub Release page.

### Note on Windows SmartScreen (Authenticode)

KanalCast is an independent open-source project. While every release is compiled reproducibly in public GitHub Actions and signed with **Ed25519** for auto-updates, installers do not yet carry a commercial Windows Authenticode code-signing certificate. On first download, Windows SmartScreen may show a warning until installer reputation builds or the project enrolls in an open-source signing program (such as SignPath Foundation). Always download exclusively from [GitHub Releases](https://github.com/adityaikhbalm/kanalcast/releases) and verify `SHA256SUMS.txt`.

## Security Architecture Highlights

- **Local-First Credentials**: On Windows, tokens and API keys are stored in Windows Credential Manager (`keyring`) with a Windows DPAPI-encrypted fallback (`KCDPAPI1`), never committed to git. On Linux/macOS headless CLI environments without a keyring daemon, `secrets.local.json` is written with strict `0600` owner-only file permissions (and GitHub Actions cron jobs use encrypted repository Secrets via environment variables).
- **Per-Provider AI Key Isolation & Strict Reveal Policy**: LLM API keys are isolated per provider (`LLM_API_KEY_COMPATIBLE`, `LLM_API_KEY_GEMINI`, `LLM_API_KEY_OPENAI`, `LLM_API_KEY_ANTHROPIC`), invalidated when custom endpoint origins change, and validated against accidental URL pasting. OAuth tokens, client secrets, R2 secrets, and `KANALCAST_QUEUE_KEY` are strictly write-only over desktop IPC; only user-entered AI/Whisper API keys can be previewed briefly (20s auto-hide + auto-clear on blur/tab switch).
- **Network & SSRF Hardening**: API/upload HTTP clients disable automatic redirects and enforce DNS-level non-public IP filtering (`SafeDnsResolver`) alongside strict URL validation and an explicit HTTPS allowlist for optional publish-failure webhooks (`discord.com`, `discordapp.com`, `hooks.slack.com`, `api.telegram.org`).
- **OAuth Anti-CSRF**: Both local loopback OAuth (`127.0.0.1:8765`) and 2-step HTTPS OAuth enforce constant-time `state` verification and short-lived pending sessions.
- **Encrypted Remote Queue (`KCENC2`) & Workspace Backups (`KCBKP2`)**: Optional Cloudflare R2 staging buckets stay 100% private and encrypt queued payloads with AES-256-GCM bound to the object key via AAD. Portable workspace `.zip` backups exclude all credential secrets, strip `alert_webhook_url` on unencrypted exports, and support optional passphrase-derived AES-256-GCM encryption (`KCBKP2`, 600,000-iteration PBKDF2-HMAC-SHA256 with header AAD, with backward-compatible `KCBKP1` restore).
- **Pinned SHA-256 Binary Verification**: The 1-click FFmpeg installer, offline `whisper.cpp` engine/models, and local ONNX Vision packs are verified against pinned SHA-256 digests with Zip Slip path traversal neutralization.
- **Automated CI Guardrails**: Every PR runs Gitleaks secret scanning, RustSec + pnpm vulnerability auditing, version/privacy hygiene checks, and SHA-pinned GitHub Actions.
