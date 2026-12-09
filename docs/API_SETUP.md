# KanalCast API & GitHub Actions Setup Guide

This guide walks through setting up official developer credentials for **YouTube, Instagram, Facebook, Threads, and TikTok**, plus optional **private Cloudflare R2 (free 10 GB tier)** and **GitHub Actions Secrets** so your scheduled uploads and daily analytics run 24/7 even when your PC is powered off.

---

## 1. YouTube Data API v3 + YouTube Analytics API v2 (Google Cloud)

1. Open [Google Cloud Console](https://console.cloud.google.com/) and create a project (e.g., `kanalcast-studio`).
2. Enable two APIs under **APIs & Services -> Library**:
   - **YouTube Data API v3**
   - **YouTube Analytics API**
3. Configure **Google Auth Platform -> Audience & Branding** (formerly *OAuth consent screen*):
   - Choose **External**, fill **App name**, **User support email**, and **Developer contact email**.
   - **Personal use (fastest):** Stay in **Testing** mode and add your channel Google account under **Audience -> Test users** (refresh tokens expire every 7 days; click **Sign in with YouTube** once in Settings to renew in 5 seconds).
   - **Long-lived tokens (> 7 days):** Remove any uploaded App logo, add your Homepage URL, Privacy Policy URL, and Authorized Domain on **Branding -> Save**, then click **Publish app** on **Audience**.
   - Scopes requested automatically during login:
     - `https://www.googleapis.com/auth/youtube.upload`
     - `https://www.googleapis.com/auth/youtube`
     - `https://www.googleapis.com/auth/youtube.force-ssl`
     - `https://www.googleapis.com/auth/yt-analytics.readonly`
4. Under **Credentials -> Create Credentials -> OAuth Client ID**:
   - Application type: **Web application** (or **Desktop app**)
   - Authorized redirect URI: `http://127.0.0.1:8765/callback/youtube`
5. Save `YOUTUBE_CLIENT_ID` and `YOUTUBE_CLIENT_SECRET` in KanalCast **Settings -> Accounts & OAuth**, then click **Sign in with YouTube** right inside the Settings GUI (or run `kanalcast auth youtube` in CLI). Your browser opens automatically and stores the refresh token securely.

> **YouTube Compliance Audit Note:** New Google Cloud projects created after July 2020 lock API-uploaded videos to **`private`** until passing the [YouTube API Services Compliance Audit](https://support.google.com/youtube/contact/yt_api_form) (typically 2-4 weeks). `youtube_audit_locked_private` defaults to `false`; if your project has not passed audit yet, enable it in Settings (and set `YOUTUBE_AUDIT_LOCKED_PRIVATE=true` in GitHub Repository Variables if using CI cron): KanalCast still uploads your video, title, chapters, tags, thumbnail, `.srt` captions, and playlist automatically so you only click **Schedule / Public** once in YouTube Studio. Once approved, disable the toggle for full native `publishAt` publishing.

---

## 2. Instagram Reels & Facebook Page (Meta for Developers)

1. Ensure your Instagram account is switched to **Professional (Creator or Business)** and linked to a **Facebook Page**.
2. Open [Meta for Developers](https://developers.facebook.com/) -> **Create App** -> **Other -> Business**.
3. Add **Facebook Login for Business** and register a valid **`https://` Valid OAuth Redirect URI** (Meta enforces HTTPS for Facebook Login and rejects plain `http://127.0.0.1`; host your own static HTTPS callback page, such as a copy of `site/callback.html` on your own domain).
4. Save `META_APP_ID` and `META_APP_SECRET` in **Settings -> Accounts & OAuth**, then use the **2-Step HTTPS Sign-In** card:
   - Enter your registered `https://` Redirect URI and click **1. Sign in Meta (IG & FB)**.
   - After approving in the browser, copy the **full redirected URL** (including `?code=...&state=...` for CSRF verification), paste it into Step 2, and click **Complete Sign-In**.
   - KanalCast exchanges the code for a 60-day long-lived token and auto-detects your Facebook Page ID (`META_PAGE_ID`) and linked Instagram Business Account ID (`META_IG_USER_ID`) automatically.
   - Or run via CLI:
     ```bash
     kanalcast auth meta --redirect-uri https://your-domain/callback.html
     kanalcast auth meta --redirect-uri https://your-domain/callback.html --code "<FULL_REDIRECT_URL>"
     ```
5. In **Development Mode**, publishing works for accounts assigned as Admin/Tester on your Meta App. Submit Meta App Review if you later switch to Live Mode for external accounts.

---

## 2.5 Threads API v1.0 (Separate Meta App Use-Case)

Posting to Instagram via Graph API does **not** cross-post to Threads. Meta exposes Threads through a separate API (`graph.threads.net/v1.0/`) with its own App ID, App Secret, and OAuth token:

1. In [Meta for Developers](https://developers.facebook.com/), create an app (or add a use-case) selecting **Access the Threads API**.
2. Enable permissions: `threads_basic`, `threads_content_publish`, `threads_manage_insights`.
3. Under **Use cases -> Access the Threads API -> Settings**, copy your **Threads App ID** (`THREADS_APP_ID`) and **Threads App Secret** (`THREADS_APP_SECRET`) (note: these differ from the top-level Meta App ID/Secret).
4. Add a valid **`https://` Redirect Callback URL** (Threads rejects `http://localhost`; host your own static HTTPS callback page, such as a copy of `site/callback.html` on your own domain) and add your Threads account as a **Threads Tester** in **App roles -> Roles**, then accept the invite in the Threads app (**Settings -> Account -> Website permissions -> Invitations**).
5. Save `THREADS_APP_ID` and `THREADS_APP_SECRET` in **Settings -> Accounts & OAuth**, then complete **2-Step HTTPS Sign-In** (paste the **full redirected URL** including `state`), or run via CLI:
   ```bash
   kanalcast auth threads --redirect-uri https://your-domain/callback.html
   kanalcast auth threads --redirect-uri https://your-domain/callback.html --code "<FULL_REDIRECT_URL>"
   ```
   KanalCast exchanges it for a 60-day long-lived `THREADS_ACCESS_TOKEN` and saves `THREADS_USER_ID` automatically.
6. **Zero-R2 vs Video:** Text-only Threads posts (`<= 500` chars) publish directly with **no Cloudflare R2** required. Attaching video (`<= 5` min, `<= 1` GB) stages the clip temporarily in your private Cloudflare R2 bucket via a 45-minute Presigned GET URL and deletes it immediately after publishing.

---

## 3. TikTok Content Posting API v2

1. Open [TikTok for Developers](https://developers.tiktok.com/) -> create an app and add **Login Kit** + **Content Posting API**.
2. Request scopes: `user.info.basic`, `user.info.stats`, `video.list`, `video.upload`, `video.publish`.
3. TikTok rejects `http://localhost` redirect URIs. Register a valid **`https://` Redirect URI** (host your own static HTTPS callback page, such as a copy of `site/callback.html` on your own domain).
4. Save `TIKTOK_CLIENT_KEY` and `TIKTOK_CLIENT_SECRET` in **Settings -> Accounts & OAuth**, then complete **2-Step HTTPS Sign-In** (paste the **full redirected URL** including `state`), or run via CLI:
   ```bash
   kanalcast auth tiktok --redirect-uri https://your-domain/callback.html
   kanalcast auth tiktok --redirect-uri https://your-domain/callback.html --code "<FULL_REDIRECT_URL>"
   ```
5. **Audit note:** Keep `TIKTOK_POST_MODE=UPLOAD` until your TikTok app passes audit (videos land safely in your TikTok mobile Inbox Draft for 1-tap publish). Once audited, switch to `DIRECT_POST`.
6. **GitHub Actions refresh-token note:** Because GitHub Actions runners are stateless and read `TIKTOK_REFRESH_TOKEN` from Repository Secrets, if TikTok rotates your refresh token during a CI run, update `TIKTOK_REFRESH_TOKEN` in GitHub Secrets with the newly issued token (KanalCast logs a redacted warning whenever rotation occurs in CI env-override mode).

---

## 4. Cloudflare R2 (Optional: 100% Private Bucket for 24/7 Cron & Threads Video)

Direct publishing from your PC works **without Cloudflare R2** for YouTube (resumable upload + native `publishAt`), Facebook Page Videos/Reels (direct binary + native `scheduled_publish_time`), Instagram Reels (direct binary `rupload.facebook.com`), TikTok (`FILE_UPLOAD`), and **Threads text-only posts**.

You only need Cloudflare R2 ($0/month free 10 GB tier) if you want **Threads video attachments** (`video_url`), **unattended scheduled publishing for Instagram Reels, TikTok, or Threads via GitHub Actions Cron while your PC is powered off**, or daily CI analytics sync:

1. In [Cloudflare Dashboard](https://dash.cloudflare.com/) -> **R2 Object Storage**, create a private bucket (e.g., `kanalcast-staging`).
2. Keep **Public Development URL (`pub-xxxx.r2.dev`) DISABLED** so your bucket remains **100% Private**. YouTube, TikTok, Instagram Reels, and Facebook cron jobs download directly via SigV4, while Threads Video uses a temporary 45-minute SigV4 Presigned GET URL and auto-deletes right after publish.
3. Create an R2 API Token with **Object Read & Write** scoped solely to your bucket.
4. Generate a 32-byte AES-256-GCM encryption key (`KCENC2` with object-key AAD) for your private schedule queue:
   ```bash
   openssl rand -hex 32
   ```
5. Save `R2_ACCESS_KEY_ID`, `R2_SECRET_ACCESS_KEY`, and `KANALCAST_QUEUE_KEY` in KanalCast **Settings -> Advanced & Automation**.

---

## 5. Enable 24/7 Scheduling & Daily Analytics via GitHub Actions

Push your secrets once via the `gh` CLI (encrypted by GitHub, never exposed in public repo code or logs):

```bash
gh secret set YOUTUBE_CLIENT_ID
gh secret set YOUTUBE_CLIENT_SECRET
gh secret set YOUTUBE_REFRESH_TOKEN
gh secret set META_APP_ID
gh secret set META_APP_SECRET
gh secret set META_ACCESS_TOKEN
gh secret set THREADS_APP_ID
gh secret set THREADS_APP_SECRET
gh secret set THREADS_ACCESS_TOKEN
gh secret set TIKTOK_CLIENT_KEY
gh secret set TIKTOK_CLIENT_SECRET
gh secret set TIKTOK_REFRESH_TOKEN
gh secret set R2_ACCESS_KEY_ID
gh secret set R2_SECRET_ACCESS_KEY
gh secret set KANALCAST_QUEUE_KEY

# Optional failure alert webhook (Discord, Slack, or Telegram Bot API with ?chat_id=<ID>):
# gh secret set ALERT_WEBHOOK_URL

# Non-secret repository variables:
gh variable set R2_ACCOUNT_ID --body "<your-r2-account-id>"
gh variable set R2_BUCKET --body "kanalcast-staging"
gh variable set META_PAGE_ID --body "<your-fb-page-id>"
gh variable set META_IG_USER_ID --body "<your-ig-user-id>"
gh variable set THREADS_USER_ID --body "<your-threads-user-id>"
gh variable set KANALCAST_TIMEZONE --body "Asia/Jakarta"
gh variable set YOUTUBE_AUDIT_LOCKED_PRIVATE --body "true"   # set to "false" after YouTube audit approval
gh variable set TIKTOK_POST_MODE --body "UPLOAD"              # set to "DIRECT_POST" after TikTok audit approval
gh variable set ENABLE_AUTO_PUBLISH --body "true"
gh variable set ENABLE_ANALYTICS_SYNC --body "true"
```

Once enabled:
- **YouTube & Facebook** publish natively via platform scheduling APIs.
- **Instagram Reels, TikTok & Threads** publish automatically every 30 minutes via `.github/workflows/scheduled-publish.yml` (enforcing `--require-encryption`) and clean up temporary R2 files right after success.
- **Daily Analytics** sync across all 5 platforms at `08:00 WIB` via `.github/workflows/analytics-sync.yml` into your encrypted private R2 snapshot.

---

## 6. Optional Text AI Packaging & Dual-Mode Whisper Audio-to-`.SRT`

KanalCast works fully offline with its deterministic local SEO engine. In **Settings -> AI & Whisper**, Text AI (Titles, Descriptions, Tags, Captions, Threads) and Whisper Audio-to-`.SRT` are configured independently:

### Text AI & SEO Assistant
1. Choose your **AI Provider** (`Gemini`, `OpenAI`, `Anthropic`, or `OpenAI-Compatible`) and optionally click a 1-click preset (`OpenRouter`, `Groq`, `DeepSeek`, `Ollama`, or `LM Studio`).
2. Save your provider-specific API key directly inside the card (`LLM_API_KEY_GEMINI`, `LLM_API_KEY_OPENAI`, `LLM_API_KEY_ANTHROPIC`, or `LLM_API_KEY_COMPATIBLE`, with legacy `LLM_API_KEY` fallback; never sent to `http://localhost` / `http://127.0.0.1` endpoints).
3. Click **Load Models** to auto-fetch live model IDs from your provider's `/models` endpoint (or type any custom model ID manually), then verify with **Test AI Connection** (or `kanalcast test-ai` / `kanalcast models`).

### Whisper Audio-to-`.SRT` (Offline 1-Click or Online API)
- **Offline Local (`whisper.cpp`, Free Forever):** Choose a multilingual model size (`large-v3-turbo-q5_0` ~547 MB recommended for Indonesian + ~99 languages, `small-q5_1` ~190 MB, or `base` ~142 MB) and click **Download Engine & Model** (or run `kanalcast whisper download --model large-v3-turbo-q5_0`). Every binary and model is verified against pinned SHA-256 checksums before installation and stored outside git in `%APPDATA%\kanalcast\whisper\` (Windows), `~/.config/kanalcast/whisper/` (Linux), or `~/Library/Application Support/kanalcast/whisper/` (macOS).
- **Online API (Groq / OpenAI / Custom):** Switch Whisper mode to **Online API**, click the **Groq** (`whisper-large-v3-turbo`) or **OpenAI** (`whisper-1`) preset, and save `WHISPER_API_KEY` (automatically falls back to `LLM_API_KEY` only when sharing the same endpoint).
- **Audio-First Studio Flow:** When an MP4 has no `.TXT` script attached, clicking **Enhance with AI** automatically runs Whisper once if ready (or shows a non-intrusive choice banner to download Offline Whisper, attach a `.TXT` script, or configure Online Whisper). You can also enable `auto_whisper_on_import` in **Settings -> AI & Whisper** to transcribe newly imported MP4 projects automatically. Attaching a `.TXT` script skips Whisper automatically.

---

## 7. OAuth Token Lifecycle Summary

KanalCast reads expiry timestamps directly from each provider's token response and displays them inside **Settings -> Accounts & OAuth**:

- **YouTube**: Automatically detects **Testing (7-day)** when Google includes `refresh_token_expires_in` (~604,800s) vs **Production (long-lived)** when Google omits it.
- **Meta (Instagram & Facebook)**: Long-lived User Access Token lasts ~60 days (`expires_in`); complete 2-Step HTTPS Sign-In again before expiry to renew.
- **Threads**: Long-lived token lasts ~60 days (`expires_in`); click **Extend 60 Days** in Settings (or run `kanalcast auth refresh-threads`) anytime after 24 hours and before expiry.
- **TikTok**: Access token refreshes automatically using the ~365-day `refresh_token` (`refresh_expires_in`), and rotated refresh tokens are persisted back to the Credential Vault automatically.
