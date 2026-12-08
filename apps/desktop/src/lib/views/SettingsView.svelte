<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import {
    api,
    buildBrowserPreviewVisionStatus,
    isTauriRuntime,
    onFfmpegDownloadProgress,
    onVisionDownloadProgress,
    onWhisperDownloadProgress,
    openExternalUrl,
    pickBackupFile,
    pickExecutable,
    saveBackupFileDialog,
  } from '../api';
  import FloatingToast from '../components/FloatingToast.svelte';
  import Icon from '../components/Icon.svelte';
  import type ModelPickerField from '../components/ModelPickerField.svelte';
  import SettingsAccountsTab from '../components/settings/SettingsAccountsTab.svelte';
  import SettingsAdvancedTab from '../components/settings/SettingsAdvancedTab.svelte';
  import SettingsAiTab from '../components/settings/SettingsAiTab.svelte';
  import SettingsBrandTab from '../components/settings/SettingsBrandTab.svelte';
  import { i18n, type Locale } from '../i18n/index.svelte';
  import { isApiKeySecretName, llmSecretKeyForProvider, looksLikeUrl } from '../security';
  import {
    computeDirtyConfigSubTabs,
    computeDirtySubTabs,
    GH_SECRET_COMMANDS,
    isLocalhostBaseUrl,
    normalizeConfig,
    type SettingsSubTab,
    YT_CATEGORY_ID_SET,
  } from '../settingsConfig';
  import { requiredVisionModelsFor } from '../studioWorkspace';
  import type {
    AppConfig,
    FfmpegDownloadProgress,
    OAuthManualStart,
    StorageBreakdown,
    SystemStatus,
    VisionDownloadProgress,
    VisionStatus,
    WhisperDownloadProgress,
  } from '../types';

  export type { SettingsSubTab };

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

  // Phase 1C: 1-Click FFmpeg Installer, Storage Breakdown, and Backup/Restore state
  let installingFfmpeg = $state(false);
  let ffmpegProgress = $state<FfmpegDownloadProgress | null>(null);
  let unlistenFfmpeg: (() => void) | null = null;
  let storageBreakdown = $state<StorageBreakdown | null>(null);
  let clearingStorageId = $state<string | null>(null);
  let confirmClearStorageId = $state<string | null>(null);
  let backupPassphrase = $state('');
  let backingUp = $state(false);
  let restoringBackup = $state(false);

  // Direct GUI OAuth state
  let oauthLocalBusy = $state<'youtube' | 'meta' | null>(null);
  let httpsRedirectUri = $state('');
  let manualSession = $state<OAuthManualStart | null>(null);
  let manualCodeInput = $state('');
  let manualBusy = $state(false);
  let discoveringMetaIds = $state(false);

  $effect(() => {
    if (status?.config) {
      const normalized = normalizeConfig(status.config);
      const nextJson = JSON.stringify(normalized);
      if (nextJson !== lastSyncedJson) {
        const shouldPreserveDraft = draft !== null && hasUnsavedChanges;
        lastSyncedConfig = { ...normalized };
        lastSyncedJson = nextJson;
        if (!shouldPreserveDraft) {
          draft = normalized;
          whisperViewMode = normalized.whisper_mode === 'online' ? 'online' : 'offline';
          whisperModeManuallyChosen = false;
          ytCatCustomMode = !YT_CATEGORY_ID_SET.has(normalized.youtube_default_category_id.trim());
          httpsRedirectUri = normalized.oauth_https_redirect_uri ?? '';
        }
      }
    }
  });

  onMount(async () => {
    const wUnlisten = await onWhisperDownloadProgress((p) => {
      whisperProgress = p;
    });
    if (!settingsMounted) {
      wUnlisten();
      return;
    }
    unlistenWhisper = wUnlisten;

    const vUnlisten = await onVisionDownloadProgress((p) => {
      visionProgress = p;
    });
    if (!settingsMounted) {
      vUnlisten();
      return;
    }
    unlistenVision = vUnlisten;

    const fUnlisten = await onFfmpegDownloadProgress((p) => {
      ffmpegProgress = p;
    });
    if (!settingsMounted) {
      fUnlisten();
      return;
    }
    unlistenFfmpeg = fUnlisten;

    if (isTauriRuntime()) {
      try {
        const [st, sb] = await Promise.all([api.getVisionStatus(), api.getStorageBreakdown()]);
        if (settingsMounted) {
          visionStatus = st;
          storageBreakdown = sb;
        }
      } catch {
        // Non-fatal if startup status checks fail
      }
    } else {
      visionStatus = buildBrowserPreviewVisionStatus(
        draft?.vision_subject_mode ?? 'auto',
        draft?.vision_model_tier ?? 'light',
      );
      storageBreakdown = {
        total_bytes: 0,
        categories: [
          { id: 'whisper', label: 'Whisper Offline Models', path: '', bytes: 0, file_count: 0, clearable: true },
          { id: 'vision', label: 'Vision ONNX Models', path: '', bytes: 0, file_count: 0, clearable: true },
          { id: 'temp_cache', label: 'Temp Render & Preview Cache', path: '', bytes: 0, file_count: 0, clearable: true },
          { id: 'app_data', label: 'Database, Config & Managed Binaries', path: '', bytes: 0, file_count: 0, clearable: false },
        ],
      };
    }
  });

  onDestroy(() => {
    settingsMounted = false;
    if (oauthLocalBusy !== null && isTauriRuntime()) {
      void api.oauthCancelLocalhost();
    }
    if (manualSession !== null) {
      manualSession = null;
      manualCodeInput = '';
      if (isTauriRuntime()) {
        void api.oauthCancelManual();
      }
    }
    unlistenWhisper?.();
    unlistenVision?.();
    unlistenFfmpeg?.();
    if (vaultAutoHideTimer) {
      clearTimeout(vaultAutoHideTimer);
      vaultAutoHideTimer = null;
    }
    vaultRevealed = false;
    vaultRevealedSavedValue = null;
    secretValue = '';
    backupPassphrase = '';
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

  let pendingSecretEntries = $derived(
    Object.entries(inlineSecrets)
      .map(([k, v]) => [k, v.trim()] as const)
      .filter(([, v]) => v.length > 0),
  );

  let dirtyConfigSubTabs = $derived(computeDirtyConfigSubTabs(draft, lastSyncedConfig));

  let dirtySubTabs = $derived(
    computeDirtySubTabs(
      draft,
      lastSyncedConfig,
      pendingSecretEntries.map(([k]) => k),
    ),
  );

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

  let llmIsLocal = $derived(
    draft !== null &&
      draft.llm_provider === 'openai_compatible' &&
      isLocalhostBaseUrl(draft.llm_base_url ?? ''),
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

  function isSecretSaved(key: string): boolean {
    return savedSecretSet.has(key);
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

  function handleVaultInput(raw: string) {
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
  }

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

  function handleInlineSecretChange(key: string, value: string) {
    inlineSecrets = { ...inlineSecrets, [key]: value };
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
    ytCatCustomMode = !YT_CATEGORY_ID_SET.has(restored.youtube_default_category_id.trim());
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
        for (const [k, val] of secretsToSave) {
          await api.saveSecret(k, val);
          inlineSecrets = { ...inlineSecrets, [k]: '' };
          if (k === secretKey) secretValue = '';
        }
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
    const isLocalWhisper = isLocalhostBaseUrl(draft.whisper_base_url ?? '');
    if (baseChanged && !hasNewWhisperKey && !isLocalWhisper && isSecretSaved('WHISPER_API_KEY')) {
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
      await navigator.clipboard.writeText(GH_SECRET_COMMANDS);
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
      if (lastSyncedConfig) {
        lastSyncedConfig = { ...lastSyncedConfig, oauth_https_redirect_uri: redir };
        lastSyncedJson = JSON.stringify(lastSyncedConfig);
      }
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

  function cancelManualOAuth() {
    manualSession = null;
    manualCodeInput = '';
    if (isTauriRuntime()) void api.oauthCancelManual();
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

  async function handleInstallFfmpeg() {
    if (!isTauriRuntime()) {
      msg = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    installingFfmpeg = true;
    ffmpegProgress = { stage: 'Connecting...', percent: 1, downloaded_mb: 0, total_mb: 114 };
    msg = null;
    try {
      await api.downloadFfmpeg();
      await onRefresh();
      storageBreakdown = await api.getStorageBreakdown();
      msg = { kind: 'ok', text: i18n.t.settings.ffmpegInstallDoneMsg };
    } catch (e) {
      msg = { kind: 'err', text: String(e) };
    } finally {
      installingFfmpeg = false;
      ffmpegProgress = null;
    }
  }

  async function handleClearStorageCategory(categoryId: string) {
    if (confirmClearStorageId !== categoryId) {
      confirmClearStorageId = categoryId;
      return;
    }
    confirmClearStorageId = null;
    if (!isTauriRuntime()) {
      msg = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    clearingStorageId = categoryId;
    msg = null;
    try {
      storageBreakdown = await api.clearStorageCategory(categoryId);
      if (categoryId === 'vision') {
        visionStatus = await api.getVisionStatus();
      }
      await onRefresh();
      msg = { kind: 'ok', text: i18n.t.settings.storageClearedMsg };
    } catch (e) {
      msg = { kind: 'err', text: String(e) };
    } finally {
      clearingStorageId = null;
    }
  }

  async function handleExportBackup() {
    if (!isTauriRuntime()) {
      msg = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const dest = await saveBackupFileDialog();
    if (!dest) return;
    backingUp = true;
    msg = null;
    try {
      await api.exportWorkspaceBackup(dest, backupPassphrase.trim() || null);
      msg = { kind: 'ok', text: `${i18n.t.settings.backupExportOk} ${dest}` };
    } catch (e) {
      msg = { kind: 'err', text: String(e) };
    } finally {
      backingUp = false;
      backupPassphrase = '';
    }
  }

  async function handleImportBackup() {
    if (!isTauriRuntime()) {
      msg = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const src = await pickBackupFile();
    if (!src) return;
    restoringBackup = true;
    msg = null;
    try {
      await api.importWorkspaceBackup(src, backupPassphrase.trim() || null);
      draft = null;
      lastSyncedConfig = null;
      lastSyncedJson = '';
      inlineSecrets = {};
      await onRefresh();
      msg = { kind: 'ok', text: i18n.t.settings.backupImportOk };
    } catch (e) {
      msg = { kind: 'err', text: String(e) };
    } finally {
      restoringBackup = false;
      backupPassphrase = '';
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

  {#if activeSubTab === 'accounts'}
    <SettingsAccountsTab
      {status}
      bind:draft
      {inlineSecrets}
      {savedSecretSet}
      {savedSecretHints}
      {savingSecretKey}
      {refreshingThreads}
      {oauthLocalBusy}
      {httpsRedirectUri}
      bind:manualSession
      bind:manualCodeInput
      {manualBusy}
      {discoveringMetaIds}
      {copiedUri}
      bind:ytCatCustomMode
      onInlineSecretChange={handleInlineSecretChange}
      onSaveSecret={saveNamedSecret}
      onSetHttpsRedirectUri={setHttpsRedirectUri}
      onStartLocalhostOAuth={startLocalhostOAuth}
      onCancelLocalhostOAuth={cancelLocalhostOAuth}
      onStartManualOAuth={startManualOAuth}
      onCompleteManualOAuth={completeManualOAuth}
      onCancelManualOAuth={cancelManualOAuth}
      onRefreshThreads={handleRefreshThreads}
      onDiscoverMetaIds={handleDiscoverMetaIds}
      onCopyRedirectUri={copyRedirectUri}
      onOpenExternalUrl={openExternalUrl}
    />
  {:else if activeSubTab === 'ai' && draft}
    <SettingsAiTab
      {status}
      bind:draft
      {lastSyncedConfig}
      {inlineSecrets}
      {savedSecretSet}
      {savedSecretHints}
      {savingSecretKey}
      {savingConfig}
      bind:whisperViewMode
      bind:whisperModeManuallyChosen
      bind:fetchedLlmModels
      {fetchingLlmModels}
      {fetchedWhisperModels}
      {fetchingWhisperModels}
      {testingAi}
      bind:aiTestOk
      bind:llmPickerRef
      bind:whisperPickerRef
      {downloadingWhisper}
      {deletingWhisperModel}
      {confirmDeleteWhisperModel}
      {whisperProgress}
      {visionStatus}
      {downloadingVision}
      {deletingVisionModel}
      {confirmDeleteVisionModel}
      {visionProgress}
      onInlineSecretChange={handleInlineSecretChange}
      onSaveSecret={saveNamedSecret}
      onRevealSavedSecret={revealSavedSecret}
      onFetchLlmModels={handleFetchLlmModels}
      onTestAi={handleTestAi}
      onSyncAutoWhisperMode={syncAutoWhisperMode}
      onDownloadWhisperOffline={handleDownloadWhisperOffline}
      onActivateOfflineModel={activateOfflineModel}
      onDeleteWhisperModel={handleDeleteWhisperModel}
      onFetchWhisperModels={handleFetchWhisperModels}
      onDownloadVisionPack={handleDownloadVisionPack}
      onDeleteVisionModel={handleDeleteVisionModel}
    />
  {:else if activeSubTab === 'brand' && draft}
    <SettingsBrandTab bind:draft onDetectTimezone={detectSystemTimezone} />
  {:else if activeSubTab === 'advanced' && draft}
    <SettingsAdvancedTab
      {status}
      bind:draft
      {inlineSecrets}
      {savedSecretSet}
      {savedSecretHints}
      {savingSecretKey}
      {discoveringMetaIds}
      {queueKeyRevealSeq}
      bind:secretKey
      {secretValue}
      {vaultRevealed}
      {vaultRevealing}
      {vaultShowingMask}
      {vaultDisplayValue}
      {vaultKeySaved}
      {vaultCanRevealSaved}
      {copiedGh}
      {installingFfmpeg}
      {ffmpegProgress}
      {storageBreakdown}
      {clearingStorageId}
      {confirmClearStorageId}
      bind:backupPassphrase
      {backingUp}
      {restoringBackup}
      {onChangeLanguage}
      onBrowseBinary={browseBinary}
      onInstallFfmpeg={handleInstallFfmpeg}
      onClearStorageCategory={handleClearStorageCategory}
      onExportBackup={handleExportBackup}
      onImportBackup={handleImportBackup}
      onDiscoverMetaIds={handleDiscoverMetaIds}
      onInlineSecretChange={handleInlineSecretChange}
      onSaveSecret={saveNamedSecret}
      onGenerateRandomQueueKey={generateRandomQueueKey}
      onVaultInput={handleVaultInput}
      onToggleVaultReveal={toggleVaultReveal}
      onCopyGhCommands={copyGhCommands}
    />
  {/if}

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

  @media (max-width: 640px) {
    .subtab-bar {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
    .subtab-btn {
      min-height: 44px;
    }
  }
</style>
