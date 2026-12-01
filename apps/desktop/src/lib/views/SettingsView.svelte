<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import {
    api,
    buildBrowserPreviewVisionStatus,
    isTauriRuntime,
    onVisionDownloadProgress,
    onWhisperDownloadProgress,
    openExternalUrl,
    pickExecutable,
  } from '../api';
  import CredentialInputRow from '../components/CredentialInputRow.svelte';
  import FloatingToast from '../components/FloatingToast.svelte';
  import Icon from '../components/Icon.svelte';
  import ModelPickerField from '../components/ModelPickerField.svelte';
  import { i18n, type Locale } from '../i18n/index.svelte';
  import { isApiKeySecretName, llmSecretKeyForProvider, looksLikeUrl } from '../security';
  import { requiredVisionModelsFor } from '../studioWorkspace';
  import { theme, type ThemeMode } from '../theme.svelte';
  import type {
    AppConfig,
    OAuthManualStart,
    SystemStatus,
    VisionDownloadProgress,
    VisionStatus,
    WhisperDownloadProgress,
  } from '../types';

  export type SettingsSubTab = 'accounts' | 'ai' | 'brand' | 'advanced';

  interface Props {
    status: SystemStatus | null;
    activeSubTab: SettingsSubTab;
    onSubTabChange: (tab: SettingsSubTab) => void;
    onRefresh: () => Promise<void>;
    onChangeLanguage: (next: Locale) => Promise<void>;
  }

  let {
    status,
    activeSubTab,
    onSubTabChange,
    onRefresh,
    onChangeLanguage,
  }: Props = $props();

  let draft = $state<AppConfig | null>(null);
  let lastSyncedConfig = $state.raw<AppConfig | null>(null);
  let lastSyncedJson = $state('');
  let whisperViewMode = $state<'offline' | 'online'>('offline');
  let whisperModeManuallyChosen = $state(false);
  let secretKey = $state('YOUTUBE_CLIENT_ID');
  let secretValue = $state('');
  let inlineSecrets = $state<Record<string, string>>({});
  let vaultRevealed = $state(false);
  let vaultRevealing = $state(false);
  let vaultRevealedSavedValue = $state<string | null>(null);
  let vaultAutoHideTimer: ReturnType<typeof setTimeout> | null = null;
  let settingsMounted = true;
  let queueKeyRevealSeq = $state(0);
  let ytCatCustomMode = $state(false);
  let savingConfig = $state(false);
  let savingSecretKey = $state<string | null>(null);
  let testingAi = $state(false);
  let refreshingThreads = $state(false);
  let copiedGh = $state(false);
  let copiedUri = $state<string | null>(null);
  let copiedGhTimer: ReturnType<typeof setTimeout> | null = null;
  let copiedUriTimer: ReturnType<typeof setTimeout> | null = null;
  let msg = $state<{ kind: 'ok' | 'err'; text: string } | null>(null);

  // Hybrid AI / Whisper model picker state
  let fetchingLlmModels = $state(false);
  let fetchedLlmModels = $state.raw<string[]>([]);
  let llmPickerRef: ModelPickerField | null = $state(null);
  let fetchingWhisperModels = $state(false);
  let fetchedWhisperModels = $state.raw<string[]>([]);
  let whisperPickerRef: ModelPickerField | null = $state(null);

  // Offline Whisper download state
  let downloadingWhisper = $state(false);
  let deletingWhisperModel = $state<string | null>(null);
  let confirmDeleteWhisperModel = $state<string | null>(null);
  let whisperProgress = $state<WhisperDownloadProgress | null>(null);
  let unlistenWhisper: (() => void) | null = null;
  let aiTestOk = $state<string | null>(null);

  // Local AI Vision ONNX pack state
  let visionStatus = $state<VisionStatus | null>(null);
  let downloadingVision = $state(false);
  let deletingVisionModel = $state<string | null>(null);
  let confirmDeleteVisionModel = $state<string | null>(null);
  let visionProgress = $state<VisionDownloadProgress | null>(null);
  let unlistenVision: (() => void) | null = null;

  // Direct GUI OAuth state
  let oauthLocalBusy = $state<'youtube' | 'meta' | null>(null);
  let httpsRedirectUri = $state('');
  let manualSession = $state<OAuthManualStart | null>(null);
  let manualCodeInput = $state('');
  let manualBusy = $state(false);
  let discoveringMetaIds = $state(false);

  const YT_REDIRECT_URI = 'http://127.0.0.1:8765/callback/youtube';

  const ytCategories = [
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
  ];
  const ytCategoryIdSet = new Set(ytCategories.map((c) => c.id));

  const indonesiaTimezones = [
    { id: 'Asia/Jakarta', label: 'WIB (UTC+7) - Asia/Jakarta' },
    { id: 'Asia/Makassar', label: 'WITA (UTC+8) - Asia/Makassar' },
    { id: 'Asia/Jayapura', label: 'WIT (UTC+9) - Asia/Jayapura' },
  ];
  const indonesiaTzIds = new Set(indonesiaTimezones.map((t) => t.id));

  const fallbackWorldTimezones = [
    'Asia/Singapore',
    'Asia/Kuala_Lumpur',
    'Asia/Bangkok',
    'Asia/Tokyo',
    'Asia/Seoul',
    'Asia/Shanghai',
    'Asia/Kolkata',
    'Asia/Dubai',
    'Australia/Sydney',
    'Europe/London',
    'Europe/Berlin',
    'America/New_York',
    'America/Chicago',
    'America/Los_Angeles',
    'UTC',
  ];

  const allWorldTimezones: string[] = (() => {
    try {
      const supported = (Intl as unknown as { supportedValuesOf?: (k: string) => string[] })
        .supportedValuesOf?.('timeZone');
      if (supported && supported.length > 0) {
        return supported.filter((tz) => !indonesiaTzIds.has(tz));
      }
    } catch {
      // Fallback for runtimes without Intl.supportedValuesOf
    }
    return fallbackWorldTimezones;
  })();

  const contentLanguages = [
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
  ];

  const llmPresets = [
    { label: () => 'OpenRouter', baseUrl: 'https://openrouter.ai/api/v1', model: 'google/gemini-2.5-flash' },
    { label: () => 'Groq', baseUrl: 'https://api.groq.com/openai/v1', model: 'llama-3.3-70b-versatile' },
    { label: () => 'DeepSeek', baseUrl: 'https://api.deepseek.com/v1', model: 'deepseek-chat' },
    { label: () => i18n.t.settings.presetOllama, baseUrl: 'http://127.0.0.1:11434/v1', model: 'qwen2.5:7b' },
    { label: () => 'LM Studio', baseUrl: 'http://127.0.0.1:1234/v1', model: 'local-model' },
  ];

  const whisperOnlinePresets = [
    {
      label: () => i18n.t.settings.presetGroqFast,
      baseUrl: 'https://api.groq.com/openai/v1',
      model: 'whisper-large-v3-turbo',
    },
    { label: () => 'OpenAI', baseUrl: 'https://api.openai.com/v1', model: 'whisper-1' },
  ];

  const defaultModelsByProvider: Record<string, string[]> = {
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

  const secretOptions = [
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
  ];

  const ghCommands = `gh secret set YOUTUBE_CLIENT_ID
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

  function normalizeConfig(cfg: AppConfig): AppConfig {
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
    };
  }

  $effect(() => {
    if (status?.config) {
      const normalized = normalizeConfig(status.config);
      const nextJson = JSON.stringify(normalized);
      if (nextJson !== lastSyncedJson) {
        draft = normalized;
        lastSyncedConfig = { ...normalized };
        lastSyncedJson = nextJson;
        whisperViewMode = normalized.whisper_mode === 'online' ? 'online' : 'offline';
        whisperModeManuallyChosen = false;
        ytCatCustomMode = !ytCategoryIdSet.has(normalized.youtube_default_category_id.trim());
        httpsRedirectUri = normalized.oauth_https_redirect_uri ?? '';
      }
    }
  });

  onMount(async () => {
    unlistenWhisper = await onWhisperDownloadProgress((p) => {
      whisperProgress = p;
    });
    unlistenVision = await onVisionDownloadProgress((p) => {
      visionProgress = p;
    });
    if (isTauriRuntime()) {
      try {
        visionStatus = await api.getVisionStatus();
      } catch {
        // Non-fatal if vision catalog status check fails on startup
      }
    } else {
      visionStatus = buildBrowserPreviewVisionStatus(
        draft?.vision_subject_mode ?? 'auto',
        draft?.vision_model_tier ?? 'light',
      );
    }
  });

  onDestroy(() => {
    settingsMounted = false;
    unlistenWhisper?.();
    unlistenVision?.();
    if (vaultAutoHideTimer) {
      clearTimeout(vaultAutoHideTimer);
      vaultAutoHideTimer = null;
    }
    vaultRevealed = false;
    vaultRevealedSavedValue = null;
    secretValue = '';
    inlineSecrets = {};
    if (copiedGhTimer) clearTimeout(copiedGhTimer);
    if (copiedUriTimer) clearTimeout(copiedUriTimer);
  });

  function setHttpsRedirectUri(val: string) {
    httpsRedirectUri = val;
    if (draft) {
      draft.oauth_https_redirect_uri = val;
    }
  }

  let activeWhisperMode = $derived<'offline' | 'online'>(
    draft?.whisper_mode === 'online' ? 'online' : 'offline',
  );

  function syncAutoWhisperMode() {
    if (!draft || !lastSyncedConfig || whisperModeManuallyChosen) return;
    const savedUrl = (lastSyncedConfig.whisper_base_url ?? '').trim();
    const savedModel = (lastSyncedConfig.whisper_model ?? '').trim();
    const curUrl = (draft.whisper_base_url ?? '').trim();
    const curModel = (draft.whisper_model ?? '').trim();
    const hasNewOnlineInput =
      (curUrl !== '' && curUrl !== savedUrl) ||
      (curModel !== '' && curModel !== savedModel);
    if (hasNewOnlineInput) {
      draft.whisper_mode = 'online';
    } else {
      draft.whisper_mode = lastSyncedConfig.whisper_mode === 'online' ? 'online' : 'offline';
    }
  }

  function valuesDiffer(a: unknown, b: unknown): boolean {
    if (typeof a === 'boolean' || typeof b === 'boolean') {
      return Boolean(a) !== Boolean(b);
    }
    return String(a ?? '') !== String(b ?? '');
  }

  const tabFieldGroups: Record<SettingsSubTab, (keyof AppConfig)[]> = {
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
    ],
  };

  const secretKeyToTab: Record<string, SettingsSubTab> = {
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

  let pendingSecretEntries = $derived(
    Object.entries(inlineSecrets)
      .map(([k, v]) => [k, v.trim()] as const)
      .filter(([, v]) => v.length > 0),
  );

  let dirtyConfigSubTabs = $derived.by(() => {
    const dirty = new Set<SettingsSubTab>();
    if (!draft || !lastSyncedConfig) return dirty;
    for (const [tab, fields] of Object.entries(tabFieldGroups) as [
      SettingsSubTab,
      (keyof AppConfig)[],
    ][]) {
      if (fields.some((k) => valuesDiffer(draft![k], lastSyncedConfig![k]))) {
        dirty.add(tab);
      }
    }
    return dirty;
  });

  let dirtySubTabs = $derived.by(() => {
    const dirty = new Set<SettingsSubTab>(dirtyConfigSubTabs);
    for (const [k] of pendingSecretEntries) {
      dirty.add(secretKeyToTab[k] ?? 'advanced');
    }
    return dirty;
  });

  let hasUnsavedConfig = $derived(dirtyConfigSubTabs.size > 0);
  let hasUnsavedChanges = $derived(dirtySubTabs.size > 0);

  let dirtyTabsLabel = $derived.by(() => {
    const names: string[] = [];
    if (dirtySubTabs.has('accounts')) names.push(i18n.t.settings.tabAccounts);
    if (dirtySubTabs.has('ai')) names.push(i18n.t.settings.tabAiWhisper);
    if (dirtySubTabs.has('brand')) names.push(i18n.t.settings.tabBrand);
    if (dirtySubTabs.has('advanced')) names.push(i18n.t.settings.tabAdvanced);
    return names.join(', ');
  });

  let savedSecretSet = $derived(new Set(status?.saved_secret_keys ?? []));
  let savedSecretHints = $derived<Record<string, string>>(status?.saved_secret_hints ?? {});

  let activeLlmSecretKey = $derived(llmSecretKeyForProvider(draft?.llm_provider));

  let activeLlmUsesLegacyFallback = $derived(
    !savedSecretSet.has(activeLlmSecretKey) &&
      Boolean(draft && lastSyncedConfig) &&
      draft!.llm_provider.trim().toLowerCase() ===
        lastSyncedConfig!.llm_provider.trim().toLowerCase() &&
      savedSecretSet.has('LLM_API_KEY'),
  );

  let isActiveLlmKeySaved = $derived(
    savedSecretSet.has(activeLlmSecretKey) || activeLlmUsesLegacyFallback,
  );

  let activeLlmKeyHint = $derived<string | null>(
    savedSecretHints[activeLlmSecretKey] ??
      (activeLlmUsesLegacyFallback ? (savedSecretHints['LLM_API_KEY'] ?? null) : null),
  );

  let activeLlmBaseLabel = $derived(
    i18n.t.settings.aiKeyLabel.replace(/\s*\(LLM_API_KEY\)\s*$/, ''),
  );

  let activeLlmRevealKey = $derived(
    savedSecretSet.has(activeLlmSecretKey)
      ? activeLlmSecretKey
      : activeLlmUsesLegacyFallback
        ? 'LLM_API_KEY'
        : activeLlmSecretKey,
  );

  async function revealSavedSecret(key: string): Promise<string | null> {
    if (!isTauriRuntime()) {
      const hint = savedSecretHints[key];
      return hint && hint !== 'INVALID_URL' ? hint : null;
    }
    try {
      return await api.revealSecret(key);
    } catch (e) {
      msg = { kind: 'err', text: String(e) };
      return null;
    }
  }

  function clearVaultAutoHideTimer() {
    if (vaultAutoHideTimer) {
      clearTimeout(vaultAutoHideTimer);
      vaultAutoHideTimer = null;
    }
  }

  function hideVaultReveal() {
    clearVaultAutoHideTimer();
    if (vaultRevealedSavedValue !== null) {
      vaultRevealed = false;
      vaultRevealedSavedValue = null;
    }
  }

  let vaultKeySaved = $derived(isSecretSaved(secretKey));
  let vaultCanRevealSaved = $derived(isApiKeySecretName(secretKey));
  let vaultShowingMask = $derived(
    vaultKeySaved && secretValue.trim().length === 0 && !vaultRevealed,
  );
  let vaultDisplayValue = $derived(
    secretValue.trim().length > 0
      ? secretValue
      : vaultRevealed && vaultRevealedSavedValue !== null
        ? vaultRevealedSavedValue
        : vaultKeySaved
          ? '\u2022'.repeat(24)
          : '',
  );

  $effect(() => {
    void secretKey;
    void activeSubTab;
    clearVaultAutoHideTimer();
    vaultRevealed = false;
    vaultRevealedSavedValue = null;
  });

  async function toggleVaultReveal() {
    if (vaultRevealed) {
      clearVaultAutoHideTimer();
      vaultRevealed = false;
      vaultRevealedSavedValue = null;
      return;
    }
    if (secretValue.trim().length > 0) {
      vaultRevealed = true;
      return;
    }
    if (vaultKeySaved && vaultCanRevealSaved) {
      const requestedKey = secretKey;
      vaultRevealing = true;
      try {
        const fetched = await revealSavedSecret(requestedKey);
        if (!settingsMounted || requestedKey !== secretKey || secretValue.trim().length > 0) {
          return;
        }
        if (fetched !== null && fetched.length > 0) {
          vaultRevealedSavedValue = fetched;
          vaultRevealed = true;
          clearVaultAutoHideTimer();
          vaultAutoHideTimer = setTimeout(() => {
            vaultAutoHideTimer = null;
            if (settingsMounted && vaultRevealedSavedValue !== null) {
              vaultRevealed = false;
              vaultRevealedSavedValue = null;
            }
          }, 20_000);
        }
      } finally {
        if (settingsMounted) vaultRevealing = false;
      }
    }
  }

  let socialCredentials = $derived(
    (status?.credentials ?? []).filter((c) =>
      ['youtube', 'instagram', 'facebook', 'threads', 'tiktok'].includes(c.platform),
    ),
  );

  let readySocialCount = $derived(
    socialCredentials.filter((c) => c.configured && c.has_token).length,
  );

  function isLocalhostBaseUrl(raw: string): boolean {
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

  let llmIsLocal = $derived(
    draft !== null &&
      draft.llm_provider === 'openai_compatible' &&
      isLocalhostBaseUrl(draft.llm_base_url ?? ''),
  );

  let activeLlmReady = $derived(
    llmIsLocal || (isActiveLlmKeySaved && activeLlmKeyHint !== 'INVALID_URL'),
  );

  let llmModelSuggestions = $derived.by(() => {
    const base =
      fetchedLlmModels.length > 0
        ? fetchedLlmModels
        : (defaultModelsByProvider[draft?.llm_provider ?? 'gemini'] ?? []);
    const q = (draft?.llm_model ?? '').trim().toLowerCase();
    if (!q || base.includes(draft?.llm_model ?? '')) {
      return base;
    }
    const filtered = base.filter((m) => m.toLowerCase().includes(q));
    return filtered.length > 0 ? filtered : base;
  });

  let selectedOfflineModelInfo = $derived.by(() => {
    const models = status?.whisper_status?.models ?? [];
    const target = draft?.whisper_offline_model ?? 'large-v3-turbo-q5_0';
    return models.find((m) => m.id === target) ?? models[0] ?? null;
  });

  let whisperEngineInstalled = $derived(Boolean(status?.whisper_status?.engine_installed));
  let selectedOfflineInstalled = $derived(Boolean(selectedOfflineModelInfo?.installed));
  let selectedOfflineIsActive = $derived(
    status?.whisper_status?.mode === 'offline' &&
      status?.whisper_status?.active_model_id ===
        (draft?.whisper_offline_model ?? 'large-v3-turbo-q5_0'),
  );
  let selectedOfflineReady = $derived(
    whisperEngineInstalled && selectedOfflineInstalled && selectedOfflineIsActive,
  );

  function hasPlatformToken(platform: string): boolean {
    return Boolean(status?.credentials.find((c) => c.platform === platform)?.has_token);
  }

  function countSavedSecrets(keys: string[]): number {
    return keys.filter((k) => savedSecretSet.has(k)).length;
  }

  let whisperModelSuggestions = $derived.by(() => {
    const base =
      fetchedWhisperModels.length > 0
        ? fetchedWhisperModels
        : ['whisper-large-v3-turbo', 'whisper-large-v3', 'whisper-1', 'gpt-4o-mini-transcribe'];
    const q = (draft?.whisper_model ?? '').trim().toLowerCase();
    if (!q || base.includes(draft?.whisper_model ?? '')) return base;
    const filtered = base.filter((m) => m.toLowerCase().includes(q));
    return filtered.length > 0 ? filtered : base;
  });

  function isSecretSaved(key: string): boolean {
    return savedSecretSet.has(key);
  }

  function detectSystemTimezone() {
    if (!draft) return;
    try {
      const tz = Intl.DateTimeFormat().resolvedOptions().timeZone;
      if (tz) {
        draft.timezone = tz;
        msg = { kind: 'ok', text: `${i18n.t.settings.tzDetectedMsg} ${tz}` };
      }
    } catch {
      // Ignore if host environment has no IANA tz
    }
  }

  function generateRandomQueueKey() {
    const bytes = new Uint8Array(32);
    crypto.getRandomValues(bytes);
    const hex = Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
    inlineSecrets = { ...inlineSecrets, KANALCAST_QUEUE_KEY: hex };
    queueKeyRevealSeq += 1;
    msg = { kind: 'ok', text: i18n.t.settings.queueKeyGeneratedMsg };
  }

  async function browseBinary(field: 'ffmpeg_bin' | 'ffprobe_bin') {
    if (!draft) return;
    if (!isTauriRuntime()) {
      msg = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const chosen = await pickExecutable();
    if (chosen) {
      draft[field] = chosen;
    }
  }

  function discardDraft() {
    if (!status?.config) return;
    const restored = normalizeConfig(status.config);
    draft = restored;
    lastSyncedConfig = { ...restored };
    lastSyncedJson = JSON.stringify(restored);
    whisperViewMode = restored.whisper_mode === 'online' ? 'online' : 'offline';
    whisperModeManuallyChosen = false;
    ytCatCustomMode = !ytCategoryIdSet.has(restored.youtube_default_category_id.trim());
    httpsRedirectUri = restored.oauth_https_redirect_uri ?? '';
    inlineSecrets = {};
  }

  async function saveConfig(): Promise<boolean> {
    if (!draft) return false;
    const secretsToSave = [...pendingSecretEntries];
    for (const [k, val] of secretsToSave) {
      if (isApiKeySecretName(k) && looksLikeUrl(val)) {
        msg = { kind: 'err', text: i18n.t.settings.apiKeyUrlBlockedErr };
        return false;
      }
    }
    if (!isTauriRuntime()) {
      msg = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return false;
    }
    savingConfig = true;
    msg = null;
    try {
      const shouldSaveConfig = hasUnsavedConfig || secretsToSave.length === 0;
      if (shouldSaveConfig) {
        const saved = normalizeConfig(await api.saveConfig({ ...draft, ui_language: i18n.locale }));
        draft = saved;
        lastSyncedConfig = { ...saved };
        lastSyncedJson = JSON.stringify(saved);
        whisperViewMode = saved.whisper_mode === 'online' ? 'online' : 'offline';
        whisperModeManuallyChosen = false;
      }
      if (secretsToSave.length > 0) {
        const nextInline = { ...inlineSecrets };
        for (const [k, val] of secretsToSave) {
          await api.saveSecret(k, val);
          nextInline[k] = '';
          if (k === secretKey) secretValue = '';
        }
        inlineSecrets = nextInline;
      }
      await onRefresh();
      msg = {
        kind: 'ok',
        text:
          secretsToSave.length > 0
            ? `${i18n.t.settings.configSavedMsg} (${secretsToSave.length} ${i18n.t.settings.keysSavedCountSuffix})`
            : i18n.t.settings.configSavedMsg,
      };
      return true;
    } catch (e) {
      msg = { kind: 'err', text: `${i18n.t.settings.saveFailPrefix} ${String(e)}` };
      return false;
    } finally {
      savingConfig = false;
    }
  }

  async function saveNamedSecret(key: string, rawValue: string) {
    const trimmed = rawValue.trim();
    if (!trimmed) return;
    if (isApiKeySecretName(key) && looksLikeUrl(trimmed)) {
      msg = { kind: 'err', text: i18n.t.settings.apiKeyUrlBlockedErr };
      return;
    }
    if (!isTauriRuntime()) {
      msg = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    savingSecretKey = key;
    msg = null;
    try {
      await api.saveSecret(key, trimmed);
      inlineSecrets = { ...inlineSecrets, [key]: '' };
      if (key === secretKey) {
        secretValue = '';
        vaultRevealed = false;
        vaultRevealedSavedValue = null;
      }
      await onRefresh();
      msg = { kind: 'ok', text: `${i18n.t.settings.secretSavedPrefix} ${key}` };
    } catch (e) {
      msg = { kind: 'err', text: `${i18n.t.settings.secretFailPrefix} ${String(e)}` };
    } finally {
      savingSecretKey = null;
    }
  }

  function llmHostChangedWithoutNewKey(): boolean {
    if (!draft || !lastSyncedConfig) return false;
    const isCompat = draft.llm_provider.trim().toLowerCase() === 'openai_compatible';
    const wasCompat = lastSyncedConfig.llm_provider.trim().toLowerCase() === 'openai_compatible';
    const hasNewKey = (inlineSecrets[activeLlmSecretKey] ?? '').trim().length > 0;
    if (hasNewKey || llmIsLocal) return false;
    if (isCompat && !wasCompat && !savedSecretSet.has('LLM_API_KEY_COMPATIBLE') && savedSecretSet.has('LLM_API_KEY')) {
      return true;
    }
    if (!isCompat || !wasCompat) return false;
    const baseChanged =
      (draft.llm_base_url ?? '').trim().replace(/\/+$/, '').toLowerCase() !==
      (lastSyncedConfig.llm_base_url ?? '').trim().replace(/\/+$/, '').toLowerCase();
    return baseChanged && isActiveLlmKeySaved;
  }

  async function handleFetchLlmModels() {
    if (!draft) return;
    if (!isTauriRuntime()) {
      msg = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    if (llmHostChangedWithoutNewKey()) {
      msg = { kind: 'err', text: i18n.t.settings.aiHostChangedKeyGuardErr };
      return;
    }
    fetchingLlmModels = true;
    msg = null;
    try {
      if (hasUnsavedChanges) {
        const ok = await saveConfig();
        if (!ok) return;
      }
      const list = await api.fetchLlmModels(draft.llm_provider, draft.llm_base_url || null, false);
      fetchedLlmModels = list;
      llmPickerRef?.openList();
      const curModel = (draft.llm_model ?? '').trim();
      const needsModelPick = list.length > 0 && curModel.length > 0 && !list.includes(curModel);
      msg = {
        kind: 'ok',
        text: `${list.length} ${needsModelPick ? i18n.t.settings.modelsLoadedNeedPickMsg : i18n.t.settings.modelsLoadedMsg}`,
      };
    } catch (e) {
      msg = { kind: 'err', text: String(e) };
    } finally {
      fetchingLlmModels = false;
    }
  }

  async function handleFetchWhisperModels() {
    if (!draft) return;
    if (!isTauriRuntime()) {
      msg = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const baseChanged =
      lastSyncedConfig !== null &&
      (draft.whisper_base_url ?? '').trim().replace(/\/+$/, '').toLowerCase() !==
        (lastSyncedConfig.whisper_base_url ?? '').trim().replace(/\/+$/, '').toLowerCase();
    const hasNewWhisperKey = (inlineSecrets['WHISPER_API_KEY'] ?? '').trim().length > 0;
    if (baseChanged && !hasNewWhisperKey && isSecretSaved('WHISPER_API_KEY')) {
      msg = { kind: 'err', text: i18n.t.settings.aiHostChangedKeyGuardErr };
      return;
    }
    fetchingWhisperModels = true;
    msg = null;
    try {
      if (hasUnsavedChanges) {
        const ok = await saveConfig();
        if (!ok) return;
      }
      const base = draft.whisper_base_url?.trim() || 'https://api.openai.com/v1';
      const all = await api.fetchLlmModels('openai_compatible', base, true);
      const audioOnly = all.filter(
        (m) => m.toLowerCase().includes('whisper') || m.toLowerCase().includes('transcribe'),
      );
      fetchedWhisperModels = audioOnly.length > 0 ? audioOnly : all;
      whisperPickerRef?.openList();
      msg = {
        kind: 'ok',
        text: `${fetchedWhisperModels.length} ${i18n.t.settings.modelsLoadedMsg}`,
      };
    } catch (e) {
      msg = { kind: 'err', text: String(e) };
    } finally {
      fetchingWhisperModels = false;
    }
  }

  async function handleDownloadWhisperOffline() {
    if (!draft) return;
    if (!isTauriRuntime()) {
      msg = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const modelId = draft.whisper_offline_model || 'large-v3-turbo-q5_0';
    downloadingWhisper = true;
    whisperProgress = { stage: 'engine', percent: 0, downloaded_mb: 0, total_mb: 0 };
    msg = null;
    try {
      await api.downloadWhisperOffline(modelId);
      await onRefresh();
      msg = { kind: 'ok', text: i18n.t.settings.whisperDownloadDoneMsg };
    } catch (e) {
      msg = { kind: 'err', text: String(e) };
    } finally {
      downloadingWhisper = false;
      whisperProgress = null;
    }
  }

  async function activateOfflineModel(modelId: string) {
    if (!draft) return;
    draft.whisper_mode = 'offline';
    draft.whisper_offline_model = modelId;
    if (!isTauriRuntime()) {
      msg = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const ok = await saveConfig();
    if (ok) {
      msg = { kind: 'ok', text: `${i18n.t.settings.whisperActivatedMsg} ${modelId}` };
    }
  }

  async function handleDeleteWhisperModel(modelId: string) {
    if (confirmDeleteWhisperModel !== modelId) {
      confirmDeleteWhisperModel = modelId;
      return;
    }
    confirmDeleteWhisperModel = null;
    if (!isTauriRuntime()) return;
    deletingWhisperModel = modelId;
    msg = null;
    try {
      await api.deleteWhisperModel(modelId);
      await onRefresh();
    } catch (e) {
      msg = { kind: 'err', text: String(e) };
    } finally {
      deletingWhisperModel = null;
    }
  }

  let activeVisionMode = $derived(draft?.vision_subject_mode || 'auto');
  let activeVisionTier = $derived(draft?.vision_model_tier || 'light');
  let requiredVisionIds = $derived(requiredVisionModelsFor(activeVisionMode, activeVisionTier));
  let activeVisionReady = $derived.by(() => {
    const models = visionStatus?.models ?? [];
    if (models.length === 0) return false;
    return requiredVisionIds.every((id) => models.find((m) => m.id === id)?.installed);
  });
  let activeVisionMissingMb = $derived.by(() => {
    const models = visionStatus?.models ?? [];
    return requiredVisionIds.reduce((sum, id) => {
      const m = models.find((item) => item.id === id);
      return sum + (m && !m.installed ? m.size_mb : 0);
    }, 0);
  });

  async function handleDownloadVisionPack() {
    if (!draft) return;
    if (!isTauriRuntime()) {
      msg = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    downloadingVision = true;
    visionProgress = {
      model_id: requiredVisionIds[0] ?? 'yunet_face',
      stage: 'download',
      percent: 0,
      downloaded_mb: 0,
      total_mb: activeVisionMissingMb,
    };
    msg = null;
    try {
      visionStatus = await api.downloadVisionPack(activeVisionMode, activeVisionTier);
      await onRefresh();
      msg = { kind: 'ok', text: i18n.t.settings.visionDownloadDoneMsg };
    } catch (e) {
      msg = { kind: 'err', text: String(e) };
    } finally {
      downloadingVision = false;
      visionProgress = null;
    }
  }

  async function handleDeleteVisionModel(modelId: string) {
    if (confirmDeleteVisionModel !== modelId) {
      confirmDeleteVisionModel = modelId;
      return;
    }
    confirmDeleteVisionModel = null;
    if (!isTauriRuntime()) return;
    deletingVisionModel = modelId;
    msg = null;
    try {
      visionStatus = await api.deleteVisionModel(modelId);
    } catch (e) {
      msg = { kind: 'err', text: String(e) };
    } finally {
      deletingVisionModel = null;
    }
  }

  async function copyGhCommands() {
    try {
      await navigator.clipboard.writeText(ghCommands);
      copiedGh = true;
      if (copiedGhTimer) clearTimeout(copiedGhTimer);
      copiedGhTimer = setTimeout(() => {
        copiedGh = false;
        copiedGhTimer = null;
      }, 2200);
    } catch {
      copiedGh = false;
    }
  }

  async function copyRedirectUri(uri: string) {
    try {
      await navigator.clipboard.writeText(uri);
      copiedUri = uri;
      if (copiedUriTimer) clearTimeout(copiedUriTimer);
      copiedUriTimer = setTimeout(() => {
        if (copiedUri === uri) copiedUri = null;
        copiedUriTimer = null;
      }, 1800);
    } catch {
      copiedUri = null;
    }
  }

  async function flushPendingAccountSecrets(keys: string[]) {
    const toSave = keys
      .map((k) => [k, (inlineSecrets[k] ?? '').trim()] as const)
      .filter(([, v]) => v.length > 0);
    if (toSave.length === 0) return;
    const nextInline = { ...inlineSecrets };
    for (const [k, v] of toSave) {
      await api.saveSecret(k, v);
      nextInline[k] = '';
    }
    inlineSecrets = nextInline;
    await onRefresh();
  }

  async function startLocalhostOAuth(provider: 'youtube' | 'meta') {
    if (!isTauriRuntime()) {
      msg = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    oauthLocalBusy = provider;
    msg = null;
    try {
      await flushPendingAccountSecrets(
        provider === 'youtube'
          ? ['YOUTUBE_CLIENT_ID', 'YOUTUBE_CLIENT_SECRET']
          : ['META_APP_ID', 'META_APP_SECRET'],
      );
      const res = await api.oauthLoginLocalhost(provider);
      await onRefresh();
      msg = { kind: 'ok', text: res.message };
    } catch (e) {
      const raw = String(e);
      if (raw.toLowerCase().includes('cancelled')) {
        msg = { kind: 'err', text: i18n.t.settings.oauthCancelledMsg };
      } else {
        msg = { kind: 'err', text: `${i18n.t.settings.oauthFailPrefix} ${raw}` };
      }
    } finally {
      oauthLocalBusy = null;
    }
  }

  async function cancelLocalhostOAuth() {
    if (!isTauriRuntime()) return;
    try {
      await api.oauthCancelLocalhost();
    } catch {
      // ignore cancel errors
    }
  }

  async function startManualOAuth(provider: 'meta' | 'threads' | 'tiktok') {
    if (!isTauriRuntime()) {
      msg = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const redir = httpsRedirectUri.trim();
    if (!redir.startsWith('https://')) {
      msg = { kind: 'err', text: i18n.t.settings.oauthNeedHttpsErr };
      return;
    }
    manualBusy = true;
    msg = null;
    try {
      const credKeys =
        provider === 'meta'
          ? ['META_APP_ID', 'META_APP_SECRET']
          : provider === 'threads'
            ? ['THREADS_APP_ID', 'THREADS_APP_SECRET']
            : ['TIKTOK_CLIENT_KEY', 'TIKTOK_CLIENT_SECRET'];
      await flushPendingAccountSecrets(credKeys);
      manualSession = await api.oauthStartManual(provider, redir);
      manualCodeInput = '';
    } catch (e) {
      msg = { kind: 'err', text: `${i18n.t.settings.oauthFailPrefix} ${String(e)}` };
    } finally {
      manualBusy = false;
    }
  }

  async function completeManualOAuth() {
    if (!manualSession) return;
    if (!isTauriRuntime()) {
      msg = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const code = manualCodeInput.trim();
    if (!code) {
      msg = { kind: 'err', text: i18n.t.settings.oauthNeedCodeErr };
      return;
    }
    manualBusy = true;
    msg = null;
    try {
      const prov: 'meta' | 'threads' | 'tiktok' =
        manualSession.provider === 'tiktok'
          ? 'tiktok'
          : manualSession.provider === 'meta'
            ? 'meta'
            : 'threads';
      const res = await api.oauthCompleteManual(
        prov,
        httpsRedirectUri.trim(),
        code,
        manualSession.verifier,
      );
      manualSession = null;
      manualCodeInput = '';
      await onRefresh();
      msg = { kind: 'ok', text: res.message };
    } catch (e) {
      msg = { kind: 'err', text: `${i18n.t.settings.oauthFailPrefix} ${String(e)}` };
    } finally {
      manualBusy = false;
    }
  }

  async function handleRefreshThreads() {
    if (!isTauriRuntime()) {
      msg = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    refreshingThreads = true;
    msg = null;
    try {
      const res = await api.oauthRefreshThreads();
      await onRefresh();
      msg = { kind: 'ok', text: res.message };
    } catch (e) {
      msg = { kind: 'err', text: `${i18n.t.settings.oauthFailPrefix} ${String(e)}` };
    } finally {
      refreshingThreads = false;
    }
  }

  async function handleDiscoverMetaIds() {
    if (!isTauriRuntime()) {
      msg = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    discoveringMetaIds = true;
    msg = null;
    try {
      const res = await api.discoverMetaIds();
      await onRefresh();
      if (res.diagnostic) {
        msg = { kind: 'err', text: res.diagnostic };
      } else {
        const foundParts: string[] = [];
        if (res.page_id) foundParts.push(`Page ID: ${res.page_id}`);
        if (res.ig_user_id) foundParts.push(`IG ID: ${res.ig_user_id}`);
        msg = {
          kind: 'ok',
          text: `${i18n.t.settings.metaIdsDetectedOk} (${foundParts.join(', ')})`,
        };
      }
    } catch (e) {
      msg = { kind: 'err', text: `${i18n.t.settings.oauthFailPrefix} ${String(e)}` };
    } finally {
      discoveringMetaIds = false;
    }
  }

  async function handleTestAi() {
    if (!isTauriRuntime()) {
      msg = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    if (llmHostChangedWithoutNewKey()) {
      msg = { kind: 'err', text: i18n.t.settings.aiHostChangedKeyGuardErr };
      return;
    }
    testingAi = true;
    msg = null;
    try {
      if (draft && hasUnsavedChanges) {
        const ok = await saveConfig();
        if (!ok) return;
      }
      const res = await api.testLlm();
      await onRefresh();
      aiTestOk = res;
      msg = { kind: 'ok', text: res };
    } catch (e) {
      aiTestOk = null;
      msg = { kind: 'err', text: String(e) };
    } finally {
      testingAi = false;
    }
  }

  function tokenLifecycleBadge(
    c: { has_token: boolean; expires_at?: string | null; token_lifecycle?: string | null },
  ): { text: string; cls: string } | null {
    if (!c.has_token) return null;
    if (c.token_lifecycle === 'production') {
      return { text: i18n.t.settings.tokenProduction, cls: 'tag-accent' };
    }
    if (c.expires_at) {
      const ms = Date.parse(c.expires_at) - Date.now();
      if (!Number.isNaN(ms)) {
        const days = Math.ceil(ms / 86_400_000);
        if (days <= 0) {
          return { text: i18n.t.settings.tokenExpired, cls: 'tag-danger' };
        }
        return {
          text: `~${days} ${i18n.t.settings.tokenDaysLeftUnit}`,
          cls: days <= 5 ? 'tag-amber' : 'tag-neutral',
        };
      }
    }
    return null;
  }

  const subTabs: { id: SettingsSubTab; label: () => string }[] = [
    { id: 'accounts', label: () => i18n.t.settings.tabAccounts },
    { id: 'ai', label: () => i18n.t.settings.tabAiWhisper },
    { id: 'brand', label: () => i18n.t.settings.tabBrand },
    { id: 'advanced', label: () => i18n.t.settings.tabAdvanced },
  ];
</script>

<svelte:window onblur={hideVaultReveal} />

<div class="settings view-enter">
  <header class="page-head">
    <div>
      <h1 class="page-title">{i18n.t.settings.title}</h1>
      <p class="page-subtitle">{i18n.t.settings.subtitle}</p>
    </div>
  </header>

  <!-- Focused 4-Tab Sub-Navigation (Replaces Long Single-Column Wall) -->
  <div class="subtab-bar" role="tablist" aria-label={i18n.t.settings.title}>
    {#each subTabs as t}
      <button
        type="button"
        role="tab"
        aria-selected={activeSubTab === t.id}
        class="subtab-btn {activeSubTab === t.id ? 'active' : ''}"
        onclick={() => onSubTabChange(t.id)}
      >
        <span>{t.label()}</span>
        {#if dirtySubTabs.has(t.id)}
          <span
            class="subtab-dirty-dot"
            title={i18n.t.settings.unsavedBadge}
            aria-label={i18n.t.settings.unsavedBadge}
          ></span>
        {:else if t.id === 'ai' && status?.whisper_status?.ready}
          <span class="subtab-dot" aria-hidden="true"></span>
        {/if}
      </button>
    {/each}
  </div>

  <!-- TAB 1: ACCOUNTS & OAUTH -->
  {#if activeSubTab === 'accounts'}
    {#if status}
      <section class="panel">
        <div class="panel-head-row">
          <h2 class="section-title">{i18n.t.settings.connectionsHeading}</h2>
          <span class="tag {readySocialCount > 0 ? 'tag-accent' : 'tag-neutral'} mono">
            {readySocialCount}/{socialCredentials.length} {i18n.t.settings.readySummary}
          </span>
        </div>

        <div class="status-grid">
          {#each socialCredentials as c}
            {@const meta = i18n.localizeServiceMeta(c)}
            {@const lifecycle = tokenLifecycleBadge(c)}
            <article class="cred-box">
              <div class="cred-top">
                <strong class="cred-name">{i18n.platformName(c.platform)}</strong>
                <span
                  class="tag {c.configured && c.has_token
                    ? 'tag-accent'
                    : c.configured || c.has_token
                      ? 'tag-amber'
                      : 'tag-neutral'}"
                >
                  {c.configured && c.has_token
                    ? i18n.t.settings.statusReady
                    : c.has_token && !c.configured
                      ? i18n.t.settings.statusNeedsId
                      : c.configured
                        ? i18n.t.settings.statusNeedsAuth
                        : i18n.t.settings.statusUnconfigured}
                </span>
              </div>
              <div class="cred-mode">{meta.mode}</div>
              <div class="cred-det mono">{meta.details}</div>
              {#if lifecycle || (c.platform === 'threads' && c.has_token)}
                <div class="cred-foot">
                  {#if lifecycle}
                    <span class="tag {lifecycle.cls} mono">{lifecycle.text}</span>
                  {/if}
                  {#if c.platform === 'threads' && c.has_token}
                    <button
                      type="button"
                      class="btn btn-sm"
                      onclick={() => void handleRefreshThreads()}
                      disabled={refreshingThreads}
                    >
                      <Icon name="refresh" size={12} />
                      <span>
                        {refreshingThreads
                          ? i18n.t.settings.refreshingThreadsBtn
                          : i18n.t.settings.refreshThreadsBtn}
                      </span>
                    </button>
                  {/if}
                </div>
              {/if}
            </article>
          {/each}
        </div>
      </section>
    {/if}

    <section class="panel">
      <div class="panel-head-row">
        <div>
          <h2 class="section-title">{i18n.t.settings.oauthHeading}</h2>
          <p class="sub-note">{i18n.t.settings.oauthDesc}</p>
        </div>
      </div>

      <div class="oauth-grid">
        <div class="oauth-card">
          <h3 class="oauth-card-title">{i18n.t.settings.oauthLocalTitle}</h3>
          <p class="sub-note">{i18n.t.settings.oauthLocalDesc}</p>

          <details class="inline-creds">
            <summary class="inline-creds-summary">
              {i18n.t.settings.inlineCredsToggle}
              <span class="mono summary-count">
                ({countSavedSecrets(['YOUTUBE_CLIENT_ID', 'YOUTUBE_CLIENT_SECRET'])}/2 {i18n.t.settings.credsSavedCountUnit})
              </span>
            </summary>
            <div class="inline-creds-body">
              {#each ['YOUTUBE_CLIENT_ID', 'YOUTUBE_CLIENT_SECRET'] as sk}
                <CredentialInputRow
                  id={`sec-${sk}`}
                  secretKeyId={sk}
                  label={sk}
                  labelMono={true}
                  value={inlineSecrets[sk] ?? ''}
                  placeholder={i18n.t.settings.secretPlaceholder}
                  saved={isSecretSaved(sk)}
                  savedHint={savedSecretHints[sk] ?? null}
                  saving={savingSecretKey === sk}
                  onInput={(v) => (inlineSecrets = { ...inlineSecrets, [sk]: v })}
                  onSave={() => void saveNamedSecret(sk, inlineSecrets[sk] ?? '')}
                />
              {/each}
            </div>
          </details>

          <div class="oauth-btn-row">
            <button
              type="button"
              class="btn {hasPlatformToken('youtube') ? '' : 'btn-primary'}"
              onclick={() => void startLocalhostOAuth('youtube')}
              disabled={oauthLocalBusy !== null}
            >
              <Icon name={hasPlatformToken('youtube') ? 'check' : 'external'} size={14} />
              <span>
                {oauthLocalBusy === 'youtube'
                  ? i18n.t.settings.oauthWaitingBrowser
                  : hasPlatformToken('youtube')
                    ? i18n.t.settings.oauthYoutubeReconnectBtn
                    : i18n.t.settings.oauthYoutubeBtn}
              </span>
            </button>
          </div>

          {#if oauthLocalBusy}
            <div class="oauth-wait-row">
              <span class="tag tag-amber">{i18n.t.settings.oauthWaitingBrowser}</span>
              <button type="button" class="btn btn-sm btn-danger" onclick={cancelLocalhostOAuth}>
                <Icon name="close" size={13} />
                <span>{i18n.t.settings.oauthCancelBtn}</span>
              </button>
            </div>
          {/if}

          <div class="uri-hints">
            <span class="field-label">{i18n.t.settings.oauthRedirectHintsLabel}</span>
            <div class="uri-chip-row">
              <code class="mono uri-code">{YT_REDIRECT_URI}</code>
              <button
                type="button"
                class="btn btn-sm"
                aria-label={`Copy ${YT_REDIRECT_URI}`}
                title={YT_REDIRECT_URI}
                onclick={() => void copyRedirectUri(YT_REDIRECT_URI)}
              >
                <Icon name={copiedUri === YT_REDIRECT_URI ? 'check' : 'copy'} size={12} />
              </button>
            </div>
          </div>
        </div>

        <div class="oauth-card">
          <h3 class="oauth-card-title">{i18n.t.settings.oauthManualTitle}</h3>
          <p class="sub-note">{i18n.t.settings.oauthManualDesc}</p>

          <details class="inline-creds">
            <summary class="inline-creds-summary">
              {i18n.t.settings.inlineCredsToggle}
              <span class="mono summary-count">
                ({countSavedSecrets(['META_APP_ID', 'META_APP_SECRET', 'THREADS_APP_ID', 'THREADS_APP_SECRET', 'TIKTOK_CLIENT_KEY', 'TIKTOK_CLIENT_SECRET'])}/6 {i18n.t.settings.credsSavedCountUnit})
              </span>
            </summary>
            <div class="inline-creds-body">
              {#each ['META_APP_ID', 'META_APP_SECRET', 'THREADS_APP_ID', 'THREADS_APP_SECRET', 'TIKTOK_CLIENT_KEY', 'TIKTOK_CLIENT_SECRET'] as sk}
                <CredentialInputRow
                  id={`sec-${sk}`}
                  secretKeyId={sk}
                  label={sk}
                  labelMono={true}
                  value={inlineSecrets[sk] ?? ''}
                  placeholder={i18n.t.settings.secretPlaceholder}
                  saved={isSecretSaved(sk)}
                  savedHint={savedSecretHints[sk] ?? null}
                  saving={savingSecretKey === sk}
                  onInput={(v) => (inlineSecrets = { ...inlineSecrets, [sk]: v })}
                  onSave={() => void saveNamedSecret(sk, inlineSecrets[sk] ?? '')}
                />
              {/each}
            </div>
          </details>

          <div>
            <label class="field-label" for="oauth-https-uri">
              {i18n.t.settings.oauthHttpsUriLabel}
            </label>
            <input
              id="oauth-https-uri"
              class="input mono"
              value={httpsRedirectUri}
              oninput={(e) => setHttpsRedirectUri(e.currentTarget.value)}
              placeholder={i18n.t.settings.oauthHttpsUriPlaceholder}
            />
          </div>

          <div class="oauth-btn-row">
            <button
              type="button"
              class="btn {hasPlatformToken('instagram') || hasPlatformToken('facebook') ? '' : 'btn-primary'}"
              onclick={() => void startManualOAuth('meta')}
              disabled={manualBusy}
            >
              <Icon
                name={hasPlatformToken('instagram') || hasPlatformToken('facebook') ? 'check' : 'external'}
                size={14}
              />
              <span>
                {hasPlatformToken('instagram') || hasPlatformToken('facebook')
                  ? i18n.t.settings.oauthMetaReconnectBtn
                  : i18n.t.settings.oauthMetaBtn}
              </span>
            </button>
            <button
              type="button"
              class="btn"
              onclick={() => void startManualOAuth('threads')}
              disabled={manualBusy}
            >
              <Icon name={hasPlatformToken('threads') ? 'check' : 'external'} size={14} />
              <span>
                {hasPlatformToken('threads')
                  ? i18n.t.settings.oauthStartThreadsReconnectBtn
                  : i18n.t.settings.oauthStartThreadsBtn}
              </span>
            </button>
            <button
              type="button"
              class="btn"
              onclick={() => void startManualOAuth('tiktok')}
              disabled={manualBusy}
            >
              <Icon name={hasPlatformToken('tiktok') ? 'check' : 'external'} size={14} />
              <span>
                {hasPlatformToken('tiktok')
                  ? i18n.t.settings.oauthStartTiktokReconnectBtn
                  : i18n.t.settings.oauthStartTiktokBtn}
              </span>
            </button>
          </div>

          {#if (hasPlatformToken('instagram') || hasPlatformToken('facebook')) && (!draft?.meta_page_id?.trim() || !draft?.meta_ig_user_id?.trim())}
            <div class="meta-missing-id-box" role="status">
              <div class="meta-missing-id-text">
                <strong>{i18n.t.settings.metaMissingIdsTitle}</strong>
                <span>{i18n.t.settings.metaMissingIdsDesc}</span>
              </div>
              <button
                type="button"
                class="btn btn-sm"
                disabled={discoveringMetaIds}
                onclick={() => void handleDiscoverMetaIds()}
              >
                <Icon name="refresh" size={13} />
                <span>
                  {discoveringMetaIds
                    ? i18n.t.settings.metaDetectingIdsBtn
                    : i18n.t.settings.metaDetectIdsBtn}
                </span>
              </button>
            </div>
          {/if}

          {#if manualSession}
            <div class="manual-step2">
              <div class="manual-step2-head">
                <span class="tag tag-amber">
                  {manualSession.provider === 'meta'
                    ? 'Meta (IG & FB)'
                    : manualSession.provider === 'tiktok'
                      ? 'TikTok'
                      : 'Threads'}
                </span>
                <button
                  type="button"
                  class="btn btn-sm btn-ghost"
                  onclick={() => void openExternalUrl(manualSession!.auth_url)}
                >
                  <Icon name="external" size={12} />
                  <span>{i18n.t.settings.oauthReopenBrowser}</span>
                </button>
              </div>
              <label class="field-label" for="oauth-manual-code">
                {i18n.t.settings.oauthStep2Label}
              </label>
              <input
                id="oauth-manual-code"
                class="input mono"
                autocomplete="off"
                autocapitalize="off"
                autocorrect="off"
                spellcheck={false}
                bind:value={manualCodeInput}
                placeholder={i18n.t.settings.oauthStep2Placeholder}
              />
              <div class="oauth-btn-row">
                <button
                  type="button"
                  class="btn btn-amber"
                  onclick={() => void completeManualOAuth()}
                  disabled={manualBusy || !manualCodeInput.trim()}
                >
                  <Icon name="check" size={14} />
                  <span>{i18n.t.settings.oauthCompleteBtn}</span>
                </button>
                <button
                  type="button"
                  class="btn btn-ghost"
                  onclick={() => {
                    manualSession = null;
                    manualCodeInput = '';
                    if (isTauriRuntime()) void api.oauthCancelManual();
                  }}
                  disabled={manualBusy}
                >
                  {i18n.t.settings.oauthCancelBtn}
                </button>
              </div>
            </div>
          {/if}
        </div>
      </div>
    </section>

    {#if draft}
      <section class="panel">
        <div class="panel-head-row">
          <h2 class="section-title">{i18n.t.settings.publishDefaultsHeading}</h2>
        </div>
        <div class="form">
          <div class="grid-2">
            <div>
              <label class="field-label" for="cfg-cat">{i18n.t.settings.ytCatLabel}</label>
              <select
                id="cfg-cat"
                class="select"
                value={ytCatCustomMode ? '__custom__' : draft.youtube_default_category_id}
                onchange={(e) => {
                  if (!draft) return;
                  const val = e.currentTarget.value;
                  if (val === '__custom__') {
                    ytCatCustomMode = true;
                  } else {
                    ytCatCustomMode = false;
                    draft.youtube_default_category_id = val;
                  }
                }}
              >
                {#each ytCategories as cat}
                  <option value={cat.id}>
                    {i18n.locale === 'id' ? cat.idLabel : cat.enLabel}
                  </option>
                {/each}
                <option value="__custom__">{i18n.t.settings.ytCatCustomOpt}</option>
              </select>
              {#if ytCatCustomMode}
                <div class="custom-cat-wrap">
                  <label class="field-label" for="cfg-cat-custom">
                    {i18n.t.settings.ytCatCustomLabel}
                  </label>
                  <input
                    id="cfg-cat-custom"
                    class="input mono"
                    inputmode="numeric"
                    bind:value={draft.youtube_default_category_id}
                    placeholder={i18n.t.settings.ytCatCustomPlaceholder}
                  />
                </div>
              {/if}
            </div>
            <div>
              <label class="field-label" for="cfg-ttm">{i18n.t.settings.tiktokModeLabel}</label>
              <select id="cfg-ttm" class="select" bind:value={draft.tiktok_post_mode}>
                <option value="UPLOAD">{i18n.t.settings.tiktokModeUpload}</option>
                <option value="DIRECT_POST">{i18n.t.settings.tiktokModeDirect}</option>
              </select>
            </div>
          </div>
          <label class="studio-check">
            <input type="checkbox" bind:checked={draft.youtube_audit_locked_private} />
            <span>{i18n.t.settings.ytPreAuditLabel}</span>
          </label>
          <label class="studio-check">
            <input type="checkbox" bind:checked={draft.youtube_advanced_features_enabled} />
            <span>{i18n.t.settings.ytAdvancedFeaturesLabel}</span>
          </label>
          <div class="grid-2">
            <div>
              <label class="field-label" for="cfg-trend-region">
                {i18n.t.settings.trendRegionLabel}
              </label>
              <select
                id="cfg-trend-region"
                class="select"
                bind:value={draft.trend_default_region}
              >
                <option value="ID">Indonesia (ID)</option>
                <option value="US">United States (US)</option>
                <option value="SG">Singapore (SG)</option>
                <option value="MY">Malaysia (MY)</option>
                <option value="JP">Japan (JP)</option>
                <option value="KR">South Korea (KR)</option>
                <option value="GB">United Kingdom (GB)</option>
                <option value="AU">Australia (AU)</option>
                <option value="IN">India (IN)</option>
              </select>
            </div>
          </div>
        </div>
      </section>
    {/if}

  <!-- TAB 2: AI & WHISPER (SEPARATED CLEANLY) -->
  {:else if activeSubTab === 'ai' && draft}
    <div class="two-col-even">
      <!-- Card A: Text AI & SEO Assistant -->
      <section class="panel">
        <div class="panel-head-row">
          <div>
            <h2 class="section-title">{i18n.t.settings.aiCardTitle}</h2>
            <p class="sub-note">{i18n.t.settings.aiCardDesc}</p>
          </div>
          <span class="tag {activeLlmReady ? 'tag-accent' : 'tag-neutral'}">
            {activeLlmReady
              ? i18n.t.settings.statusReady
              : i18n.t.settings.statusUnconfigured}
          </span>
        </div>

        <div class="form">
          <div>
            <label class="field-label" for="cfg-llm">{i18n.t.settings.llmProviderLabel}</label>
            <select
              id="cfg-llm"
              class="select"
              bind:value={draft.llm_provider}
              onchange={() => {
                fetchedLlmModels = [];
                llmPickerRef?.closeList();
                aiTestOk = null;
              }}
            >
              <option value="gemini">Google Gemini</option>
              <option value="openai">OpenAI</option>
              <option value="openai_compatible">{i18n.t.settings.llmProviderCustomOpt}</option>
              <option value="anthropic">Anthropic Claude</option>
            </select>
          </div>

          {#if draft.llm_provider === 'openai_compatible'}
            <div class="preset-block">
              <span class="field-label">{i18n.t.settings.aiPresetsLabel}</span>
              <div class="preset-chips">
                {#each llmPresets as p}
                  <button
                    type="button"
                    class="chip-btn {draft.llm_base_url === p.baseUrl ? 'active' : ''}"
                    onclick={() => {
                      if (!draft) return;
                      draft.llm_base_url = p.baseUrl;
                      draft.llm_model = p.model;
                      fetchedLlmModels = [];
                    }}
                  >
                    {p.label()}
                  </button>
                {/each}
              </div>
            </div>

            <div>
              <label class="field-label" for="cfg-llm-base">{i18n.t.settings.llmBaseUrlLabel}</label>
              <input
                id="cfg-llm-base"
                class="input mono"
                autocomplete="off"
                spellcheck={false}
                bind:value={draft.llm_base_url}
                placeholder={i18n.t.settings.llmBaseUrlPlaceholder}
              />
            </div>
          {/if}

          <CredentialInputRow
            id="inline-llm-key"
            secretKeyId={activeLlmRevealKey}
            label={`${activeLlmBaseLabel} (${activeLlmSecretKey})`}
            value={inlineSecrets[activeLlmSecretKey] ?? ''}
            placeholder={i18n.t.settings.aiKeyPlaceholder}
            saved={isActiveLlmKeySaved}
            savedHint={activeLlmKeyHint}
            rejectUrl={true}
            optionalLocal={llmIsLocal}
            saving={savingSecretKey === activeLlmSecretKey}
            saveVariant="amber"
            hint={i18n.t.settings.aiProviderKeyHint}
            onRevealSaved={() => revealSavedSecret(activeLlmRevealKey)}
            onInput={(v) => (inlineSecrets = { ...inlineSecrets, [activeLlmSecretKey]: v })}
            onSave={() =>
              void saveNamedSecret(activeLlmSecretKey, inlineSecrets[activeLlmSecretKey] ?? '')}
          />

          <ModelPickerField
            bind:this={llmPickerRef}
            id="cfg-llm-model"
            label={i18n.t.settings.llmModelLabel}
            value={draft.llm_model}
            placeholder={i18n.t.settings.modelFilterPlaceholder}
            hint={i18n.t.settings.modelPickerHint}
            suggestions={llmModelSuggestions}
            fetchedCount={fetchedLlmModels.length}
            fetching={fetchingLlmModels}
            fetchLabel={i18n.t.settings.fetchModelsBtn}
            onValueChange={(val) => {
              if (draft) draft.llm_model = val;
            }}
            onFetch={() => void handleFetchLlmModels()}
          />

          <div class="ai-test-row">
            <button
              type="button"
              class="btn btn-primary btn-sm"
              onclick={() => void handleTestAi()}
              disabled={testingAi}
            >
              <Icon name="pulse" size={13} />
              <span>{testingAi ? i18n.t.settings.testingAiBtn : i18n.t.settings.testAiBtn}</span>
            </button>
            {#if aiTestOk}
              <span class="tag tag-accent">
                <Icon name="check" size={12} />
                <span>{aiTestOk}</span>
              </span>
            {/if}
          </div>
        </div>
      </section>

      <!-- Card B: Whisper Audio-to-SRT (Offline 1-Click or Independent Online API) -->
      <section class="panel">
        <div class="panel-head-row">
          <div>
            <h2 class="section-title">{i18n.t.settings.whisperCardTitle}</h2>
            <p class="sub-note">{i18n.t.settings.whisperCardDesc}</p>
          </div>
          <span class="tag {status?.whisper_status?.ready ? 'tag-accent' : 'tag-amber'}">
            {status?.whisper_status?.ready
              ? i18n.t.settings.whisperReadyBadge
              : i18n.t.settings.whisperNotReadyBadge}
          </span>
        </div>

        <div class="form">
          <div class="mode-switch" role="group" aria-label={i18n.t.settings.whisperCardTitle}>
            <button
              type="button"
              class="mode-opt {whisperViewMode === 'offline' ? 'active' : ''}"
              aria-pressed={whisperViewMode === 'offline'}
              onclick={() => {
                whisperViewMode = 'offline';
              }}
            >
              <span>{i18n.t.settings.whisperModeOffline}</span>
              {#if activeWhisperMode === 'offline'}
                <span class="mode-active-pill">{i18n.t.settings.whisperActiveBadge}</span>
              {/if}
            </button>
            <button
              type="button"
              class="mode-opt {whisperViewMode === 'online' ? 'active' : ''}"
              aria-pressed={whisperViewMode === 'online'}
              onclick={() => {
                whisperViewMode = 'online';
              }}
            >
              <span>{i18n.t.settings.whisperModeOnline}</span>
              {#if activeWhisperMode === 'online'}
                <span class="mode-active-pill">{i18n.t.settings.whisperActiveBadge}</span>
              {/if}
            </button>
          </div>

          {#if whisperViewMode !== activeWhisperMode}
            <div class="whisper-mode-hint" role="status">
              <span>
                {whisperViewMode === 'online'
                  ? i18n.t.settings.whisperInactiveOnlineNote
                  : i18n.t.settings.whisperInactiveOfflineNote}
              </span>
              <button
                type="button"
                class="btn btn-sm"
                onclick={() => {
                  if (!draft) return;
                  draft.whisper_mode = whisperViewMode;
                  const savedMode =
                    lastSyncedConfig?.whisper_mode === 'online' ? 'online' : 'offline';
                  whisperModeManuallyChosen = whisperViewMode !== savedMode;
                }}
              >
                {whisperViewMode === 'online'
                  ? i18n.t.settings.whisperUseOnlineBtn
                  : i18n.t.settings.whisperUseOfflineBtn}
              </button>
            </div>
          {/if}

          {#if whisperViewMode !== 'online'}
            <p class="sub-note">{i18n.t.settings.whisperOfflineNote}</p>

            <div>
              <label class="field-label" for="cfg-whisper-offline">
                {i18n.t.settings.whisperOfflineModelLabel}
              </label>
              <select
                id="cfg-whisper-offline"
                class="select"
                bind:value={draft.whisper_offline_model}
              >
                {#each status?.whisper_status?.models ?? [] as m}
                  <option value={m.id}>
                    {i18n.localizeWhisperModelLabel(m.id, m.label)}{m.installed
                      ? ` (${i18n.t.settings.whisperInstalledBadge})`
                      : ''}
                  </option>
                {/each}
              </select>
            </div>

            {#if downloadingWhisper && whisperProgress}
              <div class="dl-progress-box" role="status" aria-live="polite">
                <div class="label-row">
                  <span class="mono dl-stage">
                    {i18n.t.settings.whisperDownloadingBtn} ({whisperProgress.stage})
                  </span>
                  <span class="mono dl-stage">
                    {whisperProgress.percent}%
                    {#if whisperProgress.total_mb > 0}
                      ({whisperProgress.downloaded_mb.toFixed(1)}/{whisperProgress.total_mb.toFixed(0)} MB)
                    {/if}
                  </span>
                </div>
                <div class="dl-track">
                  <div class="dl-fill" style={`width: ${whisperProgress.percent}%;`}></div>
                </div>
              </div>
            {/if}

            <div class="oauth-btn-row">
              {#if selectedOfflineReady}
                <button type="button" class="btn btn-sm" disabled>
                  <Icon name="check" size={14} />
                  <span>{i18n.t.settings.whisperModelReadyBtn}</span>
                </button>
              {:else if whisperEngineInstalled && selectedOfflineInstalled && selectedOfflineModelInfo}
                <button
                  type="button"
                  class="btn btn-primary btn-sm"
                  onclick={() => void activateOfflineModel(selectedOfflineModelInfo!.id)}
                  disabled={savingConfig}
                >
                  <Icon name="check" size={14} />
                  <span>{i18n.t.settings.whisperActivateModelBtn}</span>
                </button>
              {:else}
                <button
                  type="button"
                  class="btn btn-primary btn-sm"
                  onclick={() => void handleDownloadWhisperOffline()}
                  disabled={downloadingWhisper}
                >
                  <span>
                    {downloadingWhisper
                      ? i18n.t.settings.whisperDownloadingBtn
                      : `${whisperEngineInstalled ? i18n.t.settings.whisperDownloadModelOnlyBtn : i18n.t.settings.whisperDownloadBtn}${selectedOfflineModelInfo ? ` (~${selectedOfflineModelInfo.size_mb} MB)` : ''}`}
                  </span>
                </button>
              {/if}
            </div>

            {#if (status?.whisper_status?.models ?? []).some((m) => m.installed)}
              <div class="installed-models">
                {#each (status?.whisper_status?.models ?? []).filter((m) => m.installed) as im}
                  {@const isActiveModel =
                    status?.whisper_status?.mode === 'offline' &&
                    status?.whisper_status?.active_model_id === im.id}
                  <div class="installed-row">
                    <div>
                      <strong class="mono installed-name">{im.id}</strong>
                      <span class="tag {isActiveModel ? 'tag-accent' : 'tag-neutral'}">
                        {isActiveModel
                          ? i18n.t.settings.whisperActiveBadge
                          : i18n.t.settings.whisperInstalledBadge} (~{im.size_mb} MB)
                      </span>
                    </div>
                    <div class="installed-actions">
                      {#if !isActiveModel}
                        <button
                          type="button"
                          class="btn btn-sm"
                          disabled={savingConfig}
                          onclick={() => void activateOfflineModel(im.id)}
                        >
                          {i18n.t.settings.whisperUseBtn}
                        </button>
                      {/if}
                      <button
                        type="button"
                        class="btn btn-sm {confirmDeleteWhisperModel === im.id ? 'btn-danger' : 'btn-ghost'}"
                        disabled={deletingWhisperModel === im.id}
                        onclick={() => void handleDeleteWhisperModel(im.id)}
                      >
                        {confirmDeleteWhisperModel === im.id
                          ? i18n.t.settings.whisperConfirmDeleteBtn
                          : i18n.t.settings.whisperDeleteModelBtn}
                      </button>
                    </div>
                  </div>
                {/each}
              </div>
            {/if}
          {:else}
            <div class="preset-block">
              <span class="field-label">{i18n.t.settings.whisperOnlinePresetsLabel}</span>
              <div class="preset-chips">
                {#each whisperOnlinePresets as wp}
                  <button
                    type="button"
                    class="chip-btn {draft.whisper_base_url === wp.baseUrl ? 'active' : ''}"
                    onclick={() => {
                      if (!draft) return;
                      draft.whisper_base_url = wp.baseUrl;
                      draft.whisper_model = wp.model;
                      syncAutoWhisperMode();
                    }}
                  >
                    {wp.label()}
                  </button>
                {/each}
              </div>
            </div>

            <div>
              <label class="field-label" for="cfg-whisper-base">
                {i18n.t.settings.whisperBaseUrlLabel}
              </label>
              <input
                id="cfg-whisper-base"
                class="input mono"
                bind:value={draft.whisper_base_url}
                oninput={syncAutoWhisperMode}
                placeholder={i18n.t.settings.whisperBaseUrlPlaceholder}
              />
            </div>

            <CredentialInputRow
              id="inline-whisper-key"
              secretKeyId="WHISPER_API_KEY"
              label={i18n.t.settings.whisperKeyLabel}
              value={inlineSecrets['WHISPER_API_KEY'] ?? ''}
              placeholder={i18n.t.settings.whisperKeyPlaceholder}
              saved={isSecretSaved('WHISPER_API_KEY')}
              savedHint={savedSecretHints['WHISPER_API_KEY'] ?? null}
              rejectUrl={true}
              saving={savingSecretKey === 'WHISPER_API_KEY'}
              saveVariant="amber"
              hint={i18n.t.settings.whisperKeyFallbackNote}
              onRevealSaved={() => revealSavedSecret('WHISPER_API_KEY')}
              onInput={(v) => (inlineSecrets = { ...inlineSecrets, WHISPER_API_KEY: v })}
              onSave={() =>
                void saveNamedSecret('WHISPER_API_KEY', inlineSecrets['WHISPER_API_KEY'] ?? '')}
            />

            <ModelPickerField
              bind:this={whisperPickerRef}
              id="cfg-whisper-model"
              label={i18n.t.settings.whisperModelLabel}
              value={draft.whisper_model ?? ''}
              placeholder={i18n.t.settings.whisperModelPlaceholder}
              suggestions={whisperModelSuggestions}
              fetchedCount={fetchedWhisperModels.length}
              fetching={fetchingWhisperModels}
              fetchLabel={i18n.t.settings.whisperFetchModelsBtn}
              onValueChange={(val) => {
                if (draft) {
                  draft.whisper_model = val;
                  syncAutoWhisperMode();
                }
              }}
              onFetch={() => void handleFetchWhisperModels()}
            />
          {/if}
        </div>
      </section>

      <!-- Card C: Local AI Vision ONNX Auto-Track & Auto-Whisper Defaults -->
      <section class="panel">
        <div class="panel-head-row">
          <div>
            <h2 class="section-title">{i18n.t.settings.visionCardTitle}</h2>
            <p class="sub-note">{i18n.t.settings.visionCardDesc}</p>
          </div>
          <span class="tag {activeVisionReady ? 'tag-accent' : 'tag-amber'}">
            {activeVisionReady
              ? i18n.t.studio.visionReadyBadge
              : i18n.t.studio.visionFallbackBadge}
          </span>
        </div>

        <div class="form">
          <div class="form-row">
            <div>
              <label class="field-label" for="cfg-vision-subject">
                {i18n.t.settings.visionDefaultSubjectLabel}
              </label>
              <select
                id="cfg-vision-subject"
                class="select"
                bind:value={draft.vision_subject_mode}
              >
                <option value="auto">{i18n.t.studio.visionSubjectAuto}</option>
                <option value="human_animal">{i18n.t.studio.visionSubjectHumanAnimal}</option>
                <option value="anime_character">{i18n.t.studio.visionSubjectAnime}</option>
              </select>
            </div>
            <div>
              <label class="field-label" for="cfg-vision-tier">
                {i18n.t.settings.visionDefaultTierLabel}
              </label>
              <select
                id="cfg-vision-tier"
                class="select"
                bind:value={draft.vision_model_tier}
              >
                <option value="light">{i18n.t.studio.visionTierLight}</option>
                <option value="medium">{i18n.t.studio.visionTierMedium}</option>
                <option value="heavy">{i18n.t.studio.visionTierHeavy}</option>
              </select>
            </div>
          </div>

          <label class="check-row" for="cfg-auto-whisper">
            <input
              id="cfg-auto-whisper"
              type="checkbox"
              bind:checked={draft.auto_whisper_on_import}
            />
            <span>{i18n.t.settings.autoWhisperDefaultLabel}</span>
          </label>
          <p class="sub-note">{i18n.t.settings.autoWhisperDefaultHint}</p>

          {#if downloadingVision && visionProgress}
            <div class="dl-progress-box" role="status" aria-live="polite">
              <div class="label-row">
                <span class="mono dl-stage">
                  {i18n.t.studio.visionDownloadingBtn} ({visionProgress.model_id})
                </span>
                <span class="mono dl-stage">
                  {visionProgress.percent}%
                  {#if visionProgress.total_mb > 0}
                    ({visionProgress.downloaded_mb.toFixed(1)}/{visionProgress.total_mb.toFixed(0)} MB)
                  {/if}
                </span>
              </div>
              <div class="dl-track">
                <div class="dl-fill" style={`width: ${visionProgress.percent}%;`}></div>
              </div>
            </div>
          {/if}

          <div class="oauth-btn-row">
            {#if activeVisionReady}
              <button type="button" class="btn btn-sm" disabled>
                <Icon name="check" size={14} />
                <span>{i18n.t.settings.visionPackReadyBtn}</span>
              </button>
            {:else}
              <button
                type="button"
                class="btn btn-primary btn-sm"
                onclick={() => void handleDownloadVisionPack()}
                disabled={downloadingVision}
              >
                <span>
                  {downloadingVision
                    ? i18n.t.studio.visionDownloadingBtn
                    : `${i18n.t.settings.visionDownloadPackBtn} (~${Math.max(1, Math.round(activeVisionMissingMb))} MB)`}
                </span>
              </button>
            {/if}
          </div>

          {#if (visionStatus?.models ?? []).some((m) => m.installed)}
            <div class="installed-models">
              <span class="field-label">{i18n.t.settings.visionModelsHeading}</span>
              {#each (visionStatus?.models ?? []).filter((m) => m.installed) as vm}
                {@const isInPack = requiredVisionIds.includes(vm.id)}
                <div class="installed-row">
                  <div>
                    <strong class="mono installed-name">{vm.id}</strong>
                    <span class="tag {isInPack ? 'tag-accent' : 'tag-neutral'}">
                      {vm.label} (~{vm.size_mb} MB)
                    </span>
                  </div>
                  <div class="installed-actions">
                    <button
                      type="button"
                      class="btn btn-sm {confirmDeleteVisionModel === vm.id ? 'btn-danger' : 'btn-ghost'}"
                      disabled={deletingVisionModel === vm.id}
                      onclick={() => void handleDeleteVisionModel(vm.id)}
                    >
                      {confirmDeleteVisionModel === vm.id
                        ? i18n.t.studio.visionConfirmDeleteBtn
                        : i18n.t.studio.visionDeleteModelBtn}
                    </button>
                  </div>
                </div>
              {/each}
            </div>
          {/if}
        </div>
      </section>
    </div>

  <!-- TAB 3: BRAND & CHANNEL -->
  {:else if activeSubTab === 'brand' && draft}
    <section class="panel">
      <div class="panel-head-row">
        <div>
          <h2 class="section-title">{i18n.t.settings.brandHeading}</h2>
          <p class="sub-note">{i18n.t.settings.brandDesc}</p>
        </div>
      </div>

      <div class="form">
        <div class="grid-2">
          <div>
            <label class="field-label" for="cfg-def-lang">{i18n.t.settings.contentLangLabel}</label>
            <select id="cfg-def-lang" class="select" bind:value={draft.default_language}>
              {#each contentLanguages as lang}
                <option value={lang.code}>{lang.label}</option>
              {/each}
            </select>
          </div>
          <div>
            <label class="field-label" for="cfg-tz">{i18n.t.settings.timezoneLabel}</label>
            <div class="input-with-btn">
              <select id="cfg-tz" class="select mono" bind:value={draft.timezone}>
                <optgroup label={i18n.t.settings.tzGroupIndonesia}>
                  {#each indonesiaTimezones as tz}
                    <option value={tz.id}>{tz.label}</option>
                  {/each}
                </optgroup>
                {#if draft.timezone && !indonesiaTzIds.has(draft.timezone) && !allWorldTimezones.includes(draft.timezone)}
                  <option value={draft.timezone}>{draft.timezone}</option>
                {/if}
                <optgroup label={i18n.t.settings.tzGroupAll}>
                  {#each allWorldTimezones as tz}
                    <option value={tz}>{tz}</option>
                  {/each}
                </optgroup>
              </select>
              <button type="button" class="btn btn-sm" onclick={detectSystemTimezone}>
                <Icon name="clock" size={12} />
                <span>{i18n.t.settings.tzDetectBtn}</span>
              </button>
            </div>
          </div>
        </div>

        <div>
          <label class="field-label" for="cfg-brand-footer">
            {i18n.t.settings.brandFooterLabel}
          </label>
          <textarea
            id="cfg-brand-footer"
            class="textarea"
            rows="4"
            bind:value={draft.brand_youtube_footer}
            placeholder={i18n.t.settings.brandFooterPlaceholder}
          ></textarea>
        </div>

        <div class="grid-2">
          <div>
            <label class="field-label" for="cfg-brand-tags">
              {i18n.t.settings.brandTagsLabel}
            </label>
            <input
              id="cfg-brand-tags"
              class="input"
              bind:value={draft.brand_default_tags}
              placeholder={i18n.t.settings.brandTagsPlaceholder}
            />
          </div>
          <div>
            <label class="field-label" for="cfg-brand-cta">
              {i18n.t.settings.brandCtaLabel}
            </label>
            <input
              id="cfg-brand-cta"
              class="input"
              bind:value={draft.brand_short_cta}
              placeholder={i18n.t.settings.brandCtaPlaceholder}
            />
          </div>
        </div>

        <div>
          <label class="field-label" for="cfg-brand-tone">
            {i18n.t.settings.brandAiToneLabel}
          </label>
          <textarea
            id="cfg-brand-tone"
            class="textarea"
            rows="3"
            bind:value={draft.brand_ai_instructions}
            placeholder={i18n.t.settings.brandAiTonePlaceholder}
          ></textarea>
        </div>
      </div>
    </section>

  <!-- TAB 4: ADVANCED & AUTOMATION -->
  {:else if activeSubTab === 'advanced' && draft}
    <div class="two-col">
      <div class="adv-col">
        <section class="panel">
          <div class="panel-head-row">
            <div>
              <h2 class="section-title">{i18n.t.settings.appearanceHeading}</h2>
              <p class="sub-note">{i18n.t.settings.appearanceDesc}</p>
            </div>
          </div>
          <div class="grid-2">
            <div>
              <label class="field-label" for="ui-lang-select">{i18n.t.settings.uiLangLabel}</label>
              <select
                id="ui-lang-select"
                class="select"
                value={i18n.locale}
                onchange={(e) => void onChangeLanguage(e.currentTarget.value as Locale)}
              >
                <option value="id">Bahasa Indonesia (ID)</option>
                <option value="en">English (EN)</option>
              </select>
            </div>
            <div>
              <label class="field-label" for="ui-theme-select">{i18n.t.settings.uiThemeLabel}</label>
              <select
                id="ui-theme-select"
                class="select"
                value={theme.mode}
                onchange={(e) => theme.set(e.currentTarget.value as ThemeMode)}
              >
                <option value="dark">{i18n.t.settings.themeDarkOpt}</option>
                <option value="light">{i18n.t.settings.themeLightOpt}</option>
              </select>
            </div>
          </div>
        </section>

        <section class="panel">
          <div class="panel-head-row">
            <div>
              <h2 class="section-title">{i18n.t.settings.ffmpegHeading}</h2>
              <p class="sub-note">
                {status?.ffmpeg_version
                  ? i18n.t.settings.ffmpegAutoDetectedDesc
                  : i18n.t.settings.ffmpegMissingDesc}
              </p>
            </div>
            <span class="tag {status?.ffmpeg_version ? 'tag-accent' : 'tag-amber'}">
              {status?.ffmpeg_version
                ? i18n.t.settings.ffmpegAutoBadge
                : i18n.t.settings.ffmpegMissingBadge}
            </span>
          </div>
          {#if status?.ffmpeg_version}
            <p class="ffmpeg-ver-line mono">{status.ffmpeg_version}</p>
          {/if}
          <div class="form mt-12">
            <div>
              <label class="field-label" for="cfg-ff">{i18n.t.settings.ffmpegPathLabel}</label>
              <div class="input-with-btn">
                <input id="cfg-ff" class="input mono" bind:value={draft.ffmpeg_bin} />
                <button type="button" class="btn btn-sm" onclick={() => void browseBinary('ffmpeg_bin')}>
                  {i18n.t.settings.pickExeBtn}
                </button>
              </div>
            </div>
            <div>
              <label class="field-label" for="cfg-fp">{i18n.t.settings.ffprobePathLabel}</label>
              <div class="input-with-btn">
                <input id="cfg-fp" class="input mono" bind:value={draft.ffprobe_bin} />
                <button type="button" class="btn btn-sm" onclick={() => void browseBinary('ffprobe_bin')}>
                  {i18n.t.settings.pickExeBtn}
                </button>
              </div>
            </div>
          </div>
        </section>

        <section class="panel">
          <div class="panel-head-row">
            <div>
              <h2 class="section-title">{i18n.t.settings.platformIdsHeading}</h2>
              <p class="sub-note">{i18n.t.settings.platformIdsDesc}</p>
            </div>
            {#if hasPlatformToken('instagram') || hasPlatformToken('facebook')}
              <button
                type="button"
                class="btn btn-sm"
                disabled={discoveringMetaIds}
                onclick={() => void handleDiscoverMetaIds()}
              >
                <Icon name="refresh" size={13} />
                <span>
                  {discoveringMetaIds
                    ? i18n.t.settings.metaDetectingIdsBtn
                    : i18n.t.settings.metaDetectIdsBtn}
                </span>
              </button>
            {/if}
          </div>
          <div class="form mt-12">
            <div class="grid-2">
              <div>
                <label class="field-label" for="cfg-ig">{i18n.t.settings.igUserIdLabel}</label>
                <input id="cfg-ig" class="input mono" bind:value={draft.meta_ig_user_id} />
              </div>
              <div>
                <label class="field-label" for="cfg-fb">{i18n.t.settings.fbPageIdLabel}</label>
                <input id="cfg-fb" class="input mono" bind:value={draft.meta_page_id} />
              </div>
            </div>
            <div class="grid-2">
              <div>
                <label class="field-label" for="cfg-th">{i18n.t.settings.threadsUserIdLabel}</label>
                <input id="cfg-th" class="input mono" bind:value={draft.threads_user_id} />
              </div>
              <div>
                <label class="field-label" for="cfg-tt-open">{i18n.t.settings.tiktokOpenIdLabel}</label>
                <input id="cfg-tt-open" class="input mono" bind:value={draft.tiktok_open_id} />
              </div>
            </div>
          </div>
        </section>
      </div>

      <div class="adv-col">
        <section class="panel">
          <h2 class="section-title">{i18n.t.settings.r2Heading}</h2>
          <p class="sub-note">{i18n.t.settings.r2Desc}</p>
          <div class="form mt-12">
            <div class="grid-2 r2-meta-grid">
              <div>
                <label class="field-label" for="cfg-r2acc">{i18n.t.settings.r2AccountLabel}</label>
                <input id="cfg-r2acc" class="input mono" bind:value={draft.r2_account_id} />
              </div>
              <div>
                <label class="field-label" for="cfg-r2b">{i18n.t.settings.r2BucketLabel}</label>
                <input id="cfg-r2b" class="input mono" bind:value={draft.r2_bucket} />
              </div>
            </div>
            <div class="r2-security-note">
              <Icon name="shield" size={14} />
              <span>{i18n.t.settings.r2PrivateModeNote}</span>
            </div>

            <details class="inline-creds">
              <summary class="inline-creds-summary">
                {i18n.t.settings.r2CredsToggle}
                <span class="mono summary-count">
                  ({countSavedSecrets(['R2_ACCESS_KEY_ID', 'R2_SECRET_ACCESS_KEY', 'KANALCAST_QUEUE_KEY'])}/3 {i18n.t.settings.credsSavedCountUnit})
                </span>
              </summary>
              <div class="inline-creds-body">
                {#each ['R2_ACCESS_KEY_ID', 'R2_SECRET_ACCESS_KEY', 'KANALCAST_QUEUE_KEY'] as sk}
                  <CredentialInputRow
                    id={`sec-${sk}`}
                    secretKeyId={sk}
                    label={sk}
                    labelMono={true}
                    value={inlineSecrets[sk] ?? ''}
                    placeholder={i18n.t.settings.secretPlaceholder}
                    saved={isSecretSaved(sk)}
                    savedHint={savedSecretHints[sk] ?? null}
                    saving={savingSecretKey === sk}
                    extraActionLabel={sk === 'KANALCAST_QUEUE_KEY'
                      ? i18n.t.settings.generateQueueKeyBtn
                      : undefined}
                    onExtraAction={sk === 'KANALCAST_QUEUE_KEY' ? generateRandomQueueKey : undefined}
                    revealSeq={sk === 'KANALCAST_QUEUE_KEY' ? queueKeyRevealSeq : 0}
                    onInput={(v) => (inlineSecrets = { ...inlineSecrets, [sk]: v })}
                    onSave={() => void saveNamedSecret(sk, inlineSecrets[sk] ?? '')}
                  />
                {/each}
              </div>
            </details>
          </div>
        </section>

        <section class="panel">
        <h2 class="section-title">{i18n.t.settings.vaultHeading}</h2>
        <p class="sub-note vault-sub">{i18n.t.settings.vaultDesc}</p>

        <div class="form">
          <div>
            <label class="field-label" for="sec-key">{i18n.t.settings.secretNameLabel}</label>
            <select id="sec-key" class="select mono" bind:value={secretKey}>
              {#each secretOptions as k}
                <option value={k}>
                  {k}{isSecretSaved(k) ? ` (${i18n.t.settings.keySavedBadge})` : ''}
                </option>
              {/each}
            </select>
          </div>
          <div>
            <label class="field-label" for="sec-val">{i18n.t.settings.secretValueLabel}</label>
            <div class="input-with-btn">
              <input
                id="sec-val"
                class="input mono"
                type={vaultRevealed ? 'text' : 'password'}
                autocomplete="new-password"
                autocapitalize="off"
                autocorrect="off"
                spellcheck={false}
                value={vaultDisplayValue}
                onfocus={(e) => {
                  if (vaultShowingMask) e.currentTarget.select();
                }}
                oninput={(e) => {
                  const raw = e.currentTarget.value;
                  if (vaultShowingMask || raw.includes('\u2022')) {
                    clearVaultAutoHideTimer();
                    vaultRevealedSavedValue = null;
                    secretValue = raw.replace(/\u2022/g, '');
                  } else if (vaultRevealed && vaultRevealedSavedValue !== null) {
                    if (raw === vaultRevealedSavedValue) return;
                    clearVaultAutoHideTimer();
                    vaultRevealedSavedValue = null;
                    secretValue = raw;
                  } else {
                    secretValue = raw;
                  }
                }}
                placeholder={i18n.t.settings.secretPlaceholder}
              />
              <button
                type="button"
                class="btn btn-sm"
                disabled={vaultRevealing || (!(vaultKeySaved && vaultCanRevealSaved) && !secretValue.trim())}
                title={vaultRevealed
                  ? i18n.t.settings.hideSecretAria
                  : secretValue.trim() || (vaultKeySaved && vaultCanRevealSaved)
                    ? i18n.t.settings.showSecretAria
                    : i18n.t.settings.secretVaultLockedTooltip}
                aria-label={vaultRevealed
                  ? i18n.t.settings.hideSecretAria
                  : i18n.t.settings.showSecretAria}
                onclick={() => void toggleVaultReveal()}
              >
                <Icon name={vaultRevealed ? 'eye-off' : 'eye'} size={14} />
              </button>
            </div>
          </div>
          <button
            type="button"
            class="btn btn-amber"
            onclick={() => void saveNamedSecret(secretKey, secretValue)}
            disabled={savingSecretKey !== null || !secretValue.trim()}
          >
            <Icon name="key" size={14} />
            <span>
              {savingSecretKey === secretKey
                ? i18n.t.settings.savingBtn
                : i18n.t.settings.saveSecretBtn}
            </span>
          </button>
        </div>

        <details class="gh-box">
          <summary class="gh-summary">{i18n.t.settings.ghCollapseLabel}</summary>
          <div class="gh-inner">
            <div class="gh-head">
              <h3 class="gh-title">{i18n.t.settings.ghHeading}</h3>
              <button type="button" class="btn btn-sm" onclick={copyGhCommands}>
                <Icon name={copiedGh ? 'check' : 'copy'} size={13} />
                <span>{copiedGh ? i18n.t.settings.copiedBtn : i18n.t.settings.copyCommandsBtn}</span>
              </button>
            </div>
            <p class="sub-note">{i18n.t.settings.ghDesc}</p>
            <pre class="code mono">{ghCommands}</pre>
          </div>
        </details>
      </section>
      </div>
    </div>
  {/if}

  <!-- Sticky Save Bar (Visible Only When Unsaved Config Edits Exist) -->
  {#if hasUnsavedChanges}
    <div class="sticky-save-bar" role="region" aria-label={i18n.t.settings.unsavedBadge}>
      <div class="sticky-save-left">
        <span class="tag tag-amber">{i18n.t.settings.unsavedBadge}</span>
        {#if dirtyTabsLabel}
          <span class="sticky-save-text">
            {i18n.t.settings.unsavedBarPrefix} <strong>{dirtyTabsLabel}</strong>
          </span>
        {/if}
      </div>
      <div class="sticky-save-actions">
        <button type="button" class="btn btn-sm btn-ghost" onclick={discardDraft} disabled={savingConfig}>
          {i18n.t.settings.discardBtn}
        </button>
        <button
          type="button"
          class="btn btn-primary btn-sm"
          onclick={() => void saveConfig()}
          disabled={savingConfig}
        >
          <Icon name="check" size={14} />
          <span>{savingConfig ? i18n.t.settings.savingBtn : i18n.t.settings.saveConfigBtn}</span>
        </button>
      </div>
    </div>
  {/if}

  <!-- Floating Non-Blocking Toast (Lifted Above Sticky Save Bar When Active) -->
  {#if msg}
    <FloatingToast
      kind={msg.kind}
      text={msg.text}
      aboveStickyBar={hasUnsavedChanges}
      onDismiss={() => (msg = null)}
    />
  {/if}
</div>

<style>
  .settings {
    display: flex;
    flex-direction: column;
    gap: 16px;
    padding-bottom: 96px;
  }

  .subtab-bar {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 6px;
    padding: 5px;
    background: var(--bg-surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
  }

  .subtab-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 7px;
    min-height: 40px;
    padding: 8px 12px;
    border: 1px solid transparent;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--text-secondary);
    font-size: 13px;
    font-weight: 600;
    transition: background-color 140ms ease, color 140ms ease, border-color 140ms ease;
  }

  .subtab-btn:hover {
    background: var(--bg-hover);
    color: var(--text);
  }

  .subtab-btn.active {
    background: var(--accent);
    color: var(--accent-ink);
    font-weight: 700;
  }

  .subtab-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: currentColor;
    opacity: 0.75;
  }

  .subtab-dirty-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--amber);
    flex-shrink: 0;
  }

  .subtab-btn.active .subtab-dirty-dot {
    background: var(--accent-ink);
  }

  .mode-active-pill {
    font-size: 10.5px;
    font-weight: 700;
    padding: 1px 6px;
    border-radius: 999px;
    background: rgba(0, 0, 0, 0.16);
    margin-left: 6px;
  }

  .mode-opt:not(.active) .mode-active-pill {
    background: var(--accent-soft);
    color: var(--accent);
  }

  .whisper-mode-hint {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
    padding: 9px 12px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border);
    background: var(--bg-inset);
    color: var(--text-secondary);
    font-size: 12px;
    line-height: 1.45;
  }

  .whisper-mode-hint > span {
    flex: 1 1 200px;
  }

  .panel-head-row {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    flex-wrap: wrap;
    gap: 10px 14px;
    margin-bottom: 14px;
  }

  .panel-head-row > div {
    flex: 1 1 200px;
    min-width: 0;
  }

  .sub-note {
    margin: 4px 0 0 0;
    color: var(--text-muted);
    font-size: 12.5px;
    line-height: 1.45;
  }

  .mt-12 {
    margin-top: 12px;
  }

  .vault-sub {
    margin-bottom: 14px;
  }

  .status-grid {
    display: grid;
    grid-template-columns: repeat(5, minmax(0, 1fr));
    gap: 10px;
  }

  .cred-box {
    padding: 12px 13px;
    background: var(--bg-inset);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .cred-top {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .cred-name {
    font-size: 13px;
    font-weight: 700;
  }

  .cred-mode {
    font-size: 12px;
    color: var(--text-secondary);
  }

  .cred-det {
    font-size: 11px;
    color: var(--text-muted);
    word-break: break-word;
  }

  .cred-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 4px;
    padding-top: 6px;
    border-top: 1px solid var(--border);
  }

  .two-col {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 16px;
    align-items: start;
  }

  .two-col-even {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 16px;
    align-items: stretch;
  }

  .two-col-even > .panel {
    display: flex;
    flex-direction: column;
  }

  .two-col-even > .panel .form {
    flex: 1;
  }

  .input-with-btn .select {
    flex: 1;
    min-width: 0;
  }

  .adv-col {
    display: flex;
    flex-direction: column;
    gap: 14px;
    min-width: 0;
  }

  .oauth-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 14px;
  }

  .oauth-card {
    padding: 15px 16px;
    background: var(--bg-inset);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    display: flex;
    flex-direction: column;
    gap: 11px;
  }

  .oauth-card-title {
    margin: 0;
    font-size: 14px;
    font-weight: 700;
  }

  .inline-creds {
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--bg-surface);
    padding: 8px 11px;
  }

  .inline-creds-summary {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--accent);
    user-select: none;
  }

  .summary-count {
    margin-left: 6px;
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-muted);
  }

  .inline-creds-body {
    margin-top: 10px;
    display: flex;
    flex-direction: column;
    gap: 9px;
  }

  .custom-cat-wrap {
    margin-top: 8px;
  }

  .preset-block {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .preset-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .chip-btn {
    min-height: 32px;
    padding: 4px 10px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border);
    background: var(--bg-inset);
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 600;
    transition: border-color 140ms ease, background-color 140ms ease, color 140ms ease;
  }

  .chip-btn:hover {
    border-color: var(--accent);
    color: var(--text);
  }

  .chip-btn.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent);
  }

  .mode-switch {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 4px;
    padding: 4px;
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    border: 1px solid var(--border);
  }

  .mode-opt {
    min-height: 36px;
    padding: 6px 10px;
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    font-size: 12.5px;
    font-weight: 600;
  }

  .mode-opt:hover {
    color: var(--text);
  }

  .mode-opt.active {
    background: var(--accent);
    color: var(--accent-ink);
    font-weight: 700;
  }

  .dl-stage {
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .installed-models {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding-top: 8px;
    border-top: 1px solid var(--border);
  }

  .installed-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
    padding: 7px 10px;
    border-radius: var(--radius-sm);
    background: var(--bg-inset);
    border: 1px solid var(--border);
  }

  .installed-row > div {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .installed-name {
    font-size: 12px;
  }

  .installed-actions {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .ai-test-row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
    justify-content: flex-start;
  }

  .oauth-btn-row {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .oauth-wait-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
    padding-top: 4px;
  }

  .uri-hints {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding-top: 8px;
    border-top: 1px solid var(--border);
  }

  .uri-chip-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 5px 8px;
    background: var(--bg-surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
  }

  .uri-code {
    font-size: 11.5px;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .manual-step2 {
    padding-top: 10px;
    border-top: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    gap: 9px;
  }

  .manual-step2-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .form {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .gh-box {
    margin-top: 18px;
    padding-top: 14px;
    border-top: 1px solid var(--border);
  }

  .gh-summary {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .gh-inner {
    margin-top: 12px;
  }

  .gh-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }

  .gh-title {
    margin: 0;
    font-size: 14px;
    font-weight: 700;
  }

  .code {
    margin: 10px 0 0 0;
    padding: 12px 14px;
    background: var(--bg-inset);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    font-size: 11.5px;
    line-height: 1.65;
    color: var(--accent);
    overflow-x: auto;
  }

  .sticky-save-bar {
    position: sticky;
    bottom: 12px;
    z-index: 35;
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 10px;
    padding: 11px 16px;
    background: var(--bg-surface);
    border: 1px solid var(--accent-border);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-popover);
  }

  .sticky-save-left {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }

  .sticky-save-text {
    font-size: 13px;
    font-weight: 600;
    color: var(--text);
  }

  .sticky-save-actions {
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }

  .r2-meta-grid {
    align-items: end;
  }

  .r2-security-note {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 10px 12px;
    border-radius: var(--radius-md);
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--text);
    font-size: 12px;
    line-height: 1.5;
  }

  .r2-security-note :global(svg) {
    color: var(--accent);
    flex-shrink: 0;
    margin-top: 2px;
  }

  .meta-missing-id-box {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 10px;
    padding: 10px 12px;
    border-radius: var(--radius-md);
    background: var(--amber-soft);
    border: 1px solid var(--amber-border);
    font-size: 12px;
    line-height: 1.45;
  }

  .meta-missing-id-text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    flex: 1 1 220px;
    color: var(--text);
  }

  .meta-missing-id-text span {
    color: var(--text-secondary);
  }

  .ffmpeg-ver-line {
    margin: 6px 0 0 0;
    font-size: 11.5px;
    color: var(--text-muted);
    word-break: break-word;
  }

  @media (max-width: 1120px) {
    .status-grid {
      grid-template-columns: repeat(auto-fit, minmax(175px, 1fr));
    }
    .two-col,
    .two-col-even,
    .oauth-grid {
      grid-template-columns: minmax(0, 1fr);
    }
  }

  @media (max-width: 640px) {
    .subtab-bar {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
    .subtab-btn,
    .mode-opt,
    .chip-btn {
      min-height: 44px;
    }
  }
</style>
