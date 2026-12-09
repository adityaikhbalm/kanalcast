# KanalCast

Lightweight, local-first **Rust + Tauri v2 + Svelte 5** creator studio and headless CLI for automating multi-platform video and post publishing across **YouTube, YouTube Shorts, Instagram Reels, Facebook Page, Threads, and TikTok**, paired with **Smart Preflight**, **FFmpeg Video Auto-QC**, **Calendar Pro** with anti-duplicate recovery, an FFmpeg `16:9 -> 9:16` vertical auto-clipper, **Highlight Montage v2**, local ONNX AI Vision subject tracking, dual-mode Whisper `.SRT`/`.ASS` subtitles, transcript-first anti-slop AI SEO, Trend Radar, and 100% real-data retention analytics. Built and optionally scheduled via **GitHub Actions** with zero Docker, VPS, or central server overhead.

## Desktop GUI Preview

| Studio & 9:16 Auto-Clip | YouTube Feed Simulator |
| :---: | :---: |
| ![KanalCast Studio & Auto-Clip](docs/screenshots/studio-autoclip.png) | ![KanalCast YouTube Feed Simulator](docs/screenshots/youtube-feed-simulator.png) |
| Dual-mode 16:9 + 9:16 preview stage, Undo/Redo, keyboard shortcuts, Multi-Platform Composer, and Smart Preflight & Auto-QC. | Interactive Mobile Feed & Desktop Grid simulator (Dark / Light) previewing thumbnail & real 2-line YouTube title clamping. |

| Calendar Pro & Reliability Queue | Algorithm & Optimal Publishing Analytics |
| :---: | :---: |
| ![KanalCast Calendar Pro](docs/screenshots/calendar-pro.png) | ![KanalCast Analytics Dashboard](docs/screenshots/dashboard-analytics.png) |
| Week & Month views with drag-and-drop rescheduling, `<2h` conflict warnings, `NeedsReview` anti-duplicate recovery, and JSON/CSV log export. | 100% real-data retention curves, 7x24 local-timezone optimal publishing heatmaps, and audience timezone conversion. |

## Architecture

```text
kanalcast/
├── crates/
│   ├── core/          # Shared Rust engine (YouTube/Meta/Threads/TikTok APIs, Smart Preflight, FFmpeg Auto-QC & Highlight Montage, ONNX Vision auto-track, 1-Click SHA-256 FFmpeg setup, Whisper/SEO/ASS, SQLite v4 migrations, R2 SigV4 + KCENC2, encrypted KCBKP2 backups, real-data analytics)
│   └── cli/           # Headless CLI binary (`kanalcast`) for local workflows and GitHub Actions cron runners
├── apps/desktop/      # Tauri v2 + Svelte 5 Broadcast Editorial Studio (ID/EN i18n, Dark/Light themes, direct OAuth, Safe-Zone & YouTube Feed previews, Calendar Pro, Storage Breakdown, About & Signed Auto-Update)
├── site/              # Static GitHub Pages site (landing page, Privacy Policy, Terms of Service, client-side OAuth callback helper)
├── scripts/           # Shared CI/release validation scripts (`check_version_sync.py`)
├── docs/              # API setup documentation & curated GUI screenshots
└── .github/workflows/
    ├── ci-release.yml        # Fast PR CI (Rust + lean CLI + UI unit tests + Windows check) & tag-triggered Ed25519-signed Windows releases
    ├── pr-security.yml       # Gitleaks secret scan, RustSec & pnpm CVE audit, version sync, em-dash, site & privacy guard
    ├── pages.yml             # Static GitHub Pages deployment for `site/`
    ├── scheduled-publish.yml # 30-min cron runner executing queued Instagram/TikTok/Threads jobs from encrypted private R2 queue
    └── analytics-sync.yml    # Daily cron pulling 5-platform analytics into encrypted private R2 snapshot
```

## Key Capabilities

1. **Publishing Reliability, Smart Preflight, Auto-QC & Calendar Pro**:
   - **Smart Preflight Engine**: Validates platform copy/hashtag/link rules (including Threads 5-unique-link limits and `is_made_with_ai`), OAuth token expiry against future `scheduled_for` slots, rolling 24-hour API volume quotas, local media & R2 staging readiness, video specs, and subtitle reading speed (CPS) before dispatching.
   - **Deterministic FFmpeg Auto-QC**: Single-pass local media scan (`blackdetect`, `freezedetect`, `volumedetect`) flagging black frames, frozen video spans, audio clipping risk, and overly quiet mixes.
   - **Anti-Duplicate `NeedsReview` Recovery & Attempt Logs**: Structured publish error taxonomy (`AuthExpired`, `RateLimited`, `MediaInvalid`, `NetworkAmbiguous`, `QuotaExceeded`, `PermissionDenied`), full SQLite `job_attempts` history with 1-click remediation hints, automatic crash recovery into `NeedsReview` (preventing blind duplicate retries), JSON/CSV publishing log export, and optional SSRF-safe failure webhook alerts (Discord, Slack, Telegram).
   - **Calendar Pro**: List, Week, and Month views with drag-and-drop rescheduling (preserving local publish time), `<2h` same-platform conflict warnings, and color-coded project grouping pills.
2. **Direct GUI OAuth Sign-In & Automatic Token Lifecycle Tracking**:
   - **1-Click Local Browser Login (YouTube)**: Starts a temporary `127.0.0.1:8765` listener with strict path and constant-time `state` verification, opens your browser, and stores tokens directly in your OS Credential Manager.
   - **2-Step HTTPS Sign-In (Meta IG/FB, Threads & TikTok)**: Opens authorization with your registered `https://` redirect URI, enforces constant-time anti-CSRF `state` verification on the pasted full redirect URL, and auto-detects your Facebook Page ID (`META_PAGE_ID`) and linked Instagram Business ID (`META_IG_USER_ID`).
   - **Expiry Lifecycle & 1-Click Threads Refresh**: Reads OAuth expiry metadata directly from each provider response (detecting YouTube Testing 7-day vs Production tokens, Meta/Threads 60-day expiry, and TikTok 365-day refresh rotation) and offers a 1-click **Extend 60 Days** button (`th_refresh_token`) for Threads.
3. **Direct Local Publishing Without Cloudflare R2**:
   - **YouTube Data v3 & YouTube Shorts**: Resumable 8 MiB chunked upload, full **YouTube Shorts** (`<= 180s`, `9:16` vertical, dedicated Shorts copy) support, `categoryId`, `defaultLanguage`, custom thumbnail (`thumbnails.set`), `.srt` captions (`captions.insert`), Playlist assignment, native `publishAt` scheduling, and a pre-audit `private` lock toggle.
   - **Instagram Reels (Graph v25.0)**: Direct binary resumable upload (`rupload.facebook.com`, zero R2 needed for immediate publishing) or private R2 staging for unattended GitHub Actions cron scheduling, plus Insights (`views`, `reach`, `saved`, `likes`, `comments`, `shares`) and real `online_followers` audience activity.
   - **Facebook Page (Graph v25.0)**: Direct binary upload + native `scheduled_publish_time` for both Page Videos and Reels (`video_reels`), first comment automation, and `video_insights`.
   - **Threads (`graph.threads.net/v1.0`)**: Text-only posts (up to 500 chars, zero R2 needed), multi-post **Threads reply chains** (separated by `---` lines via sequential `reply_to_id`), AI content disclosure (`is_made_with_ai`), and video posts (up to 5 min / 1 GB via 45-minute private R2 Presigned GET + auto-delete), with `topic_tag`, `reply_control`, and Insights.
   - **TikTok Content Posting v2**: Chunked `FILE_UPLOAD` (10 MiB chunks) supporting both `UPLOAD` (Inbox Draft for pre-audit apps) and `DIRECT_POST` (post-audit), with int64-safe post ID parsing.
4. **Broadcast Editorial Desktop Studio, Highlight Montage v2 & ONNX Auto-Track**:
   - Bilingual **Bahasa Indonesia / English** interface toggle and first-class **Dark Studio / Light Daylight** themes.
   - **Studio Productivity**: Platform-specific 9:16 safe-zone overlays (`All Safe`, `YT Shorts`, `TikTok`, `IG Reels`), interactive **YouTube Feed Simulator** (Mobile/Desktop Dark/Light with real 2-line title clamp), immutable **Undo/Redo** history (`Ctrl+Z` / `Ctrl+Y`), and NLE keyboard shortcuts (`Space`, `I`, `O`, `J`, `K`, `L`, `ArrowLeft`/`ArrowRight`).
   - **Highlight Montage v2 & AI Viral Clipper**: Uses spoken Utterance-ID boundaries, Whisper word timestamps, and acoustic pause/energy envelope snapping so scenes cut cleanly between thoughts instead of mid-sentence. Supports **Find More Variations**, per-item delete/regenerate/clear, **`+ New Clip from In-Out`**, **`+ New Montage`**, and inline editing for clip ranges, hook banners, montage plans, and scene roles/timestamps.
   - **FFmpeg `16:9 -> 9:16` Studio Pro Render & Local ONNX Vision**: Framing modes (`Pad Blur`, `Pad Solid`, horizontal-pan `Crop`, `Split-Top Face`, `Split-Top Screen`), local ONNX subject tracking (**YuNet**, **YOLOX**, **AnimeHead v2.0** verified by pinned SHA-256) with speaker-snap hysteresis and manual click-to-focus override, burned-in **`.ASS` karaoke word-highlight** or `.SRT` captions, jump-cut silence removal, vocal cleanup + BGM auto-ducking, `-14 LUFS` loudnorm, GPU encoders (`NVENC`, `QSV`, `AMF`, CPU fallback), RAII process cleanup + bounded concurrency, and batch Multi-Clip Drip scheduling.
   - **Self-Sufficient Local Management**: **1-Click SHA-256 FFmpeg Installer** (Windows), **Local Storage & Cache Breakdown** with safe per-category cleanup, portable **Workspace Backup & Restore** (`.zip`, optional AES-256-GCM passphrase encryption), **Trend Radar**, `.kanalcast` snapshots, **Content Templates**, and **About & Ed25519 Signed Auto-Update**.
5. **Transcript-First Anti-Slop AI SEO & Dual-Mode Whisper Audio-to-`.SRT`**:
   - Imports generic MP4s or structured episode folders (`parts_manifest.json`, `final_timeline.py`, narration `.txt`) with optional manual `.TXT`/`.SRT` attachment and automatic local `.SRT` reuse.
   - **Transcript-First, Anti-Slop Metadata**: Grounds titles, topic chapters, descriptions, tags, dedicated `shorts_title`/`shorts_description`, and platform captions in the actual spoken audio transcript rather than raw filenames.
   - **Dual-Mode Whisper (Independent from Text AI)**: Run **1-Click Local Offline `whisper.cpp`** (`large-v3-turbo-q5_0`, `small-q5_1`, or `base` verified against pinned SHA-256 checksums) OR **Online Whisper API** (Groq `whisper-large-v3-turbo` / OpenAI `whisper-1`).
   - **Hybrid AI Model Picker**: Bring your own **Gemini, OpenAI, Anthropic, or OpenAI-Compatible** provider (1-click presets for OpenRouter, Groq, DeepSeek, Ollama, LM Studio), auto-fetch active model lists from `/models`, apply saved **Channel Brand Presets**, and verify with **Test AI Connection**.
6. **100% Real-Data Algorithm & Retention Intelligence**:
   - Zero fabricated benchmarks: retention curves and 7x24 optimal-hour heatmaps stay cleanly empty until real account data is synced.
   - Pulls YouTube Analytics v2 retention curves and traffic sources (`BROWSE`, `SUGGESTED`, `YT_SEARCH`), Instagram real `online_followers` shifted into your local timezone with DST-aware conversion, YouTube Trending Pulse, and cross-platform engagement snapshots.

## Security & Privacy Model

KanalCast is engineered to run safely on your own machine and remain **100% safe as a public repository**:

- **Zero Central Server & Zero Telemetry**: Communicates directly from your device (or your own GitHub Actions runner) to official platform APIs.
- **OS Credential Vault + Local Fallbacks**: Secrets live in your OS Credential Manager (`keyring`), with a Windows DPAPI-encrypted fallback (`KCDPAPI1`) on Windows and a `0600`-permission local vault (`secrets.local.json`) fallback for headless Linux/macOS CLI environments; never inside git or workspace backups.
- **Private Cloudflare R2 (`KCENC2`) & Encrypted Backups (`KCBKP2`)**: Optional remote schedules and analytics snapshots live in your own **100% private** R2 bucket encrypted with AES-256-GCM bound to the object key via AAD (`KCENC2`), and local workspace `.zip` backups support optional AES-256-GCM passphrase encryption (`KCBKP2`, 600k PBKDF2-HMAC-SHA256 + AAD, backward-compatible with `KCBKP1`).
- **Cryptographic Integrity**: Desktop auto-updates verify **Ed25519** signatures before installation (`latest.json` + `.sig`), release binaries ship with `SHA256SUMS.txt`, and the 1-click FFmpeg installer, offline `whisper.cpp` binaries, GGML models, and ONNX Vision model packs are verified against pinned **SHA-256** checksums.
- **Hardened Networking & CI/CD**: Automatic redirects disabled on API/upload clients, SSRF/private-IP blocking on custom endpoints via Safe DNS resolution, explicit HTTPS host allowlist for failure alert webhooks, strict Tauri CSP and explicit HTTPS domain allowlist in the desktop opener (`capabilities/default.json`), sanitized OAuth/API error messages, and 40-char SHA-pinned GitHub Actions with `cargo --locked`.

## Quick Start

### Download Signed Windows Installer (Recommended)

Visit the [Releases](https://github.com/adityaikhbalm/kanalcast/releases) page to download the latest signed binaries:
- `KanalCast_*_x64-setup.exe` or `KanalCast_*_x64_en-US.msi` (Desktop Studio GUI with built-in toggleable Ed25519 Auto-Update)
- `kanalcast.exe` / `kanalcast` (Headless Windows & Linux CLI)
- `SHA256SUMS.txt` (Integrity verification hashes)

### Build Locally (Optional)

```bash
# 1. Install frontend dependencies, type-check, test, and build UI bundle first
#    (required before workspace Rust checks because Tauri embeds `apps/desktop/dist`)
pnpm install --frozen-lockfile
pnpm check:ui
pnpm test:ui
pnpm build:ui

# 2. Run Rust clippy (workspace + lean CLI without vision-onnx) & unit tests (locked dependencies)
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo clippy --locked -p kanalcast-cli --all-targets -- -D warnings
cargo test --locked -p kanalcast-core -p kanalcast-cli

# 3. Run CLI
cargo run --locked -p kanalcast-cli -- status

# 4. Run Desktop GUI in dev mode
pnpm tauri:dev
```

See [docs/API_SETUP.md](docs/API_SETUP.md) for the step-by-step setup guide covering Google Cloud (YouTube), Meta Developers (Instagram, Facebook, and Threads), TikTok Developers, optional private Cloudflare R2, and GitHub Actions Secrets.

## Security & Contributing

- **Security Policy & Checksum Verification**: See [SECURITY.md](SECURITY.md) (including private vulnerability reporting, `SHA256SUMS.txt` verification, and Windows SmartScreen notes).
- **Contributing**: See [CONTRIBUTING.md](CONTRIBUTING.md) for development commands and PR guidelines.

## License

MIT License. See [LICENSE](LICENSE).
