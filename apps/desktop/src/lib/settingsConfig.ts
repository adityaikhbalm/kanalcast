import type { AppConfig } from './types';
import {
  INDONESIA_TIMEZONES,
  INDONESIA_TZ_IDS,
  getWorldTimezones,
} from './timezones.ts';

export { INDONESIA_TIMEZONES, INDONESIA_TZ_IDS };
export const ALL_WORLD_TIMEZONES: string[] = getWorldTimezones();

export type SettingsSubTab = 'accounts' | 'ai' | 'brand' | 'advanced';

export const YT_REDIRECT_URI = 'http://127.0.0.1:8765/callback/youtube';

export const TREND_REGIONS = [
  { code: 'ID', label: 'Indonesia (ID)' },
  { code: 'US', label: 'United States (US)' },
  { code: 'GB', label: 'United Kingdom (GB)' },
  { code: 'MY', label: 'Malaysia (MY)' },
  { code: 'SG', label: 'Singapore (SG)' },
  { code: 'JP', label: 'Japan (JP)' },
  { code: 'KR', label: 'South Korea (KR)' },
  { code: 'AU', label: 'Australia (AU)' },
  { code: 'IN', label: 'India (IN)' },
] as const;

export const YT_CATEGORIES = [
  { id: '27', idLabel: '27 - Edukasi', enLabel: '27 - Education' },
  { id: '28', idLabel: '28 - Sains & Teknologi', enLabel: '28 - Science & Technology' },
  { id: '22', idLabel: '22 - Orang & Blog', enLabel: '22 - People & Blogs' },
  { id: '24', idLabel: '24 - Hiburan', enLabel: '24 - Entertainment' },
  { id: '20', idLabel: '20 - Game', enLabel: '20 - Gaming' },
  { id: '26', idLabel: '26 - Panduan & Gaya', enLabel: '26 - Howto & Style' },
  { id: '1', idLabel: '1 - Film & Animasi', enLabel: '1 - Film & Animation' },
  { id: '10', idLabel: '10 - Musik', enLabel: '10 - Music' },
  { id: '25', idLabel: '25 - Berita & Politik', enLabel: '25 - News & Politics' },
  { id: '17', idLabel: '17 - Olahraga', enLabel: '17 - Sports' },
  { id: '19', idLabel: '19 - Perjalanan & Acara', enLabel: '19 - Travel & Events' },
  { id: '23', idLabel: '23 - Komedi', enLabel: '23 - Comedy' },
  { id: '29', idLabel: '29 - Nirlaba & Aktivisme', enLabel: '29 - Nonprofits & Activism' },
] as const;

export const YT_CATEGORY_ID_SET = new Set<string>(YT_CATEGORIES.map((c) => c.id));

export const CONTENT_LANGUAGES = [
  { code: 'id', label: 'Bahasa Indonesia (id)' },
  { code: 'en', label: 'English (en)' },
  { code: 'ms', label: 'Bahasa Melayu (ms)' },
  { code: 'ja', label: 'Japanese (ja)' },
  { code: 'ko', label: 'Korean (ko)' },
  { code: 'zh', label: 'Chinese (zh)' },
  { code: 'ar', label: 'Arabic (ar)' },
  { code: 'es', label: 'Spanish (es)' },
  { code: 'fr', label: 'French (fr)' },
  { code: 'de', label: 'German (de)' },
  { code: 'pt', label: 'Portuguese (pt)' },
  { code: 'hi', label: 'Hindi (hi)' },
  { code: 'ru', label: 'Russian (ru)' },
  { code: 'auto', label: 'Auto-Detect (Whisper Multilingual)' },
] as const;

export const DEFAULT_MODELS_BY_PROVIDER: Record<string, string[]> = {
  gemini: ['gemini-2.5-flash', 'gemini-2.5-pro', 'gemini-2.0-flash'],
  openai: ['gpt-4o-mini', 'gpt-4o', 'gpt-4.1-mini'],
  anthropic: ['claude-3-5-haiku-latest', 'claude-3-5-sonnet-latest', 'claude-3-7-sonnet-latest'],
  openai_compatible: [
    'google/gemini-2.5-flash',
    'llama-3.3-70b-versatile',
    'deepseek-chat',
    'qwen2.5:7b',
  ],
};

export const SECRET_OPTIONS = [
  'YOUTUBE_CLIENT_ID',
  'YOUTUBE_CLIENT_SECRET',
  'YOUTUBE_REFRESH_TOKEN',
  'META_APP_ID',
  'META_APP_SECRET',
  'META_ACCESS_TOKEN',
  'THREADS_APP_ID',
  'THREADS_APP_SECRET',
  'THREADS_ACCESS_TOKEN',
  'TIKTOK_CLIENT_KEY',
  'TIKTOK_CLIENT_SECRET',
  'TIKTOK_REFRESH_TOKEN',
  'R2_ACCESS_KEY_ID',
  'R2_SECRET_ACCESS_KEY',
  'KANALCAST_QUEUE_KEY',
  'LLM_API_KEY_COMPATIBLE',
  'LLM_API_KEY_GEMINI',
  'LLM_API_KEY_OPENAI',
  'LLM_API_KEY_ANTHROPIC',
  'LLM_API_KEY',
  'WHISPER_API_KEY',
] as const;

export const GH_SECRET_COMMANDS = `gh secret set YOUTUBE_CLIENT_ID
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
gh secret set KANALCAST_QUEUE_KEY`;

export const SETTINGS_TAB_FIELD_GROUPS: Record<SettingsSubTab, (keyof AppConfig)[]> = {
  accounts: [
    'oauth_https_redirect_uri',
    'youtube_default_category_id',
    'tiktok_post_mode',
    'youtube_audit_locked_private',
    'youtube_advanced_features_enabled',
    'trend_default_region',
  ],
  ai: [
    'llm_provider',
    'llm_base_url',
    'llm_model',
    'whisper_mode',
    'whisper_base_url',
    'whisper_model',
    'whisper_offline_model',
    'vision_subject_mode',
    'vision_model_tier',
    'auto_whisper_on_import',
  ],
  brand: [
    'default_language',
    'timezone',
    'brand_youtube_footer',
    'brand_default_tags',
    'brand_short_cta',
    'brand_ai_instructions',
  ],
  advanced: [
    'ffmpeg_bin',
    'ffprobe_bin',
    'meta_page_id',
    'meta_ig_user_id',
    'threads_user_id',
    'tiktok_open_id',
    'r2_account_id',
    'r2_bucket',
    'alert_webhook_url',
  ],
};

export const SECRET_KEY_TO_TAB: Record<string, SettingsSubTab> = {
  YOUTUBE_CLIENT_ID: 'accounts',
  YOUTUBE_CLIENT_SECRET: 'accounts',
  META_APP_ID: 'accounts',
  META_APP_SECRET: 'accounts',
  THREADS_APP_ID: 'accounts',
  THREADS_APP_SECRET: 'accounts',
  TIKTOK_CLIENT_KEY: 'accounts',
  TIKTOK_CLIENT_SECRET: 'accounts',
  LLM_API_KEY: 'ai',
  LLM_API_KEY_GEMINI: 'ai',
  LLM_API_KEY_OPENAI: 'ai',
  LLM_API_KEY_COMPATIBLE: 'ai',
  LLM_API_KEY_ANTHROPIC: 'ai',
  WHISPER_API_KEY: 'ai',
  R2_ACCESS_KEY_ID: 'advanced',
  R2_SECRET_ACCESS_KEY: 'advanced',
  KANALCAST_QUEUE_KEY: 'advanced',
};

export function normalizeConfig(cfg: AppConfig): AppConfig {
  return {
    ...cfg,
    ffmpeg_bin: cfg.ffmpeg_bin ?? '',
    ffprobe_bin: cfg.ffprobe_bin ?? '',
    timezone: cfg.timezone ?? 'Asia/Jakarta',
    default_language: cfg.default_language ?? 'id',
    youtube_default_category_id: cfg.youtube_default_category_id ?? '27',
    youtube_audit_locked_private: Boolean(cfg.youtube_audit_locked_private),
    youtube_advanced_features_enabled: Boolean(cfg.youtube_advanced_features_enabled),
    trend_default_region: cfg.trend_default_region || 'ID',
    tiktok_post_mode: cfg.tiktok_post_mode || 'UPLOAD',
    r2_account_id: cfg.r2_account_id ?? '',
    r2_bucket: cfg.r2_bucket ?? '',
    meta_page_id: cfg.meta_page_id ?? '',
    meta_ig_user_id: cfg.meta_ig_user_id ?? '',
    threads_user_id: cfg.threads_user_id ?? '',
    tiktok_open_id: cfg.tiktok_open_id ?? '',
    oauth_https_redirect_uri: cfg.oauth_https_redirect_uri ?? '',
    llm_provider: cfg.llm_provider || 'gemini',
    llm_model: cfg.llm_model ?? '',
    llm_base_url: cfg.llm_base_url ?? '',
    whisper_mode: cfg.whisper_mode || 'offline',
    whisper_base_url: cfg.whisper_base_url ?? '',
    whisper_model: cfg.whisper_model ?? '',
    whisper_offline_model: cfg.whisper_offline_model || 'large-v3-turbo-q5_0',
    brand_youtube_footer: cfg.brand_youtube_footer ?? '',
    brand_default_tags: cfg.brand_default_tags ?? '',
    brand_short_cta: cfg.brand_short_cta ?? '',
    brand_ai_instructions: cfg.brand_ai_instructions ?? '',
    vision_subject_mode: cfg.vision_subject_mode || 'auto',
    vision_model_tier: cfg.vision_model_tier || 'light',
    auto_whisper_on_import: cfg.auto_whisper_on_import ?? true,
    alert_webhook_url: cfg.alert_webhook_url ?? '',
  };
}

export function isLocalhostBaseUrl(raw: string): boolean {
  try {
    const u = new URL(raw.trim());
    if (u.protocol !== 'http:' && u.protocol !== 'https:') return false;
    if (u.username || u.password) return false;
    const host = u.hostname.toLowerCase();
    return host === '127.0.0.1' || host === 'localhost' || host === '[::1]' || host === '::1';
  } catch {
    return false;
  }
}

function valuesDiffer(a: unknown, b: unknown): boolean {
  if (typeof a === 'boolean' || typeof b === 'boolean') {
    return Boolean(a) !== Boolean(b);
  }
  return String(a ?? '') !== String(b ?? '');
}

export function computeDirtyConfigSubTabs(
  draft: AppConfig | null,
  baseline: AppConfig | null,
): Set<SettingsSubTab> {
  const dirty = new Set<SettingsSubTab>();
  if (!draft || !baseline) return dirty;
  for (const [tab, fields] of Object.entries(SETTINGS_TAB_FIELD_GROUPS) as [
    SettingsSubTab,
    (keyof AppConfig)[],
  ][]) {
    if (fields.some((k) => valuesDiffer(draft[k], baseline[k]))) {
      dirty.add(tab);
    }
  }
  return dirty;
}

export function computeDirtySubTabs(
  draft: AppConfig | null,
  baseline: AppConfig | null,
  pendingSecretKeys: Iterable<string>,
): Set<SettingsSubTab> {
  const dirty = computeDirtyConfigSubTabs(draft, baseline);
  for (const k of pendingSecretKeys) {
    dirty.add(SECRET_KEY_TO_TAB[k] ?? 'advanced');
  }
  return dirty;
}

/**
 * Security guard: prevents sending an existing saved API key to a newly typed third-party
 * Base URL host until the user either enters a fresh key or saves the host change first.
 */
export function baseUrlHostChangedWithoutNewKey(params: {
  draftUrl: string;
  savedUrl: string;
  hasUnsavedNewKey: boolean;
  isActiveKeySaved: boolean;
}): boolean {
  if (params.hasUnsavedNewKey) return false;
  if (!params.isActiveKeySaved) return false;
  const draftRaw = params.draftUrl.trim();
  const savedRaw = params.savedUrl.trim();
  if (!draftRaw || isLocalhostBaseUrl(draftRaw)) return false;
  try {
    const draftOrigin = new URL(draftRaw).origin.toLowerCase();
    const savedOrigin = savedRaw ? new URL(savedRaw).origin.toLowerCase() : '';
    return draftOrigin !== savedOrigin;
  } catch {
    return false;
  }
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}
