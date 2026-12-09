<script lang="ts">
  import { onDestroy, onMount, untrack } from 'svelte';
  import {
    api,
    buildBrowserPreviewVisionStatus,
    isTauriRuntime,
  } from '../api';
  import FloatingToast from '../components/FloatingToast.svelte';
  import Icon from '../components/Icon.svelte';
  import SettingsAccountsTab from '../components/settings/SettingsAccountsTab.svelte';
  import SettingsAdvancedTab from '../components/settings/SettingsAdvancedTab.svelte';
  import SettingsAiTab from '../components/settings/SettingsAiTab.svelte';
  import SettingsBrandTab from '../components/settings/SettingsBrandTab.svelte';
  import { i18n, type Locale } from '../i18n/index.svelte';
  import { isApiKeySecretName, looksLikeUrl } from '../security';
  import {
    computeDirtyConfigSubTabs,
    computeDirtySubTabs,
    normalizeConfig,
    type SettingsSubTab,
  } from '../settingsConfig';
  import { detectSystemTimezone as detectHostTz } from '../timezones';
  import type {
    AppConfig,
    StorageBreakdown,
    SystemStatus,
    VisionStatus,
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
  let lastSyncedJson = '';
  let inlineSecrets = $state<Record<string, string>>({});
  let savingConfig = $state(false);
  let savingSecretKey = $state<string | null>(null);
  let discoveringMetaIds = $state(false);
  let discoveringThreadsId = $state(false);
  let visionStatus = $state.raw<VisionStatus | null>(null);
  let storageBreakdown = $state.raw<StorageBreakdown | null>(null);
  let msg = $state<{ kind: 'ok' | 'err'; text: string } | null>(null);
  let settingsMounted = true;

  const BACKEND_OWNED_OAUTH_KEYS = new Set<keyof AppConfig>([
    'youtube_token_mode',
    'youtube_token_expires_at',
    'meta_token_expires_at',
    'threads_token_expires_at',
    'tiktok_token_expires_at',
  ]);

  $effect(() => {
    if (status?.config) {
      const normalized = normalizeConfig(status.config);
      const nextJson = JSON.stringify(normalized);
      if (nextJson !== lastSyncedJson) {
        const prevSynced = untrack(() => lastSyncedConfig);
        const curDraft = untrack(() => draft);
        lastSyncedConfig = { ...normalized };
        lastSyncedJson = nextJson;
        if (!curDraft || !prevSynced) {
          draft = normalized;
        } else {
          // Field-level 3-way merge: preserve unsaved user edits while always adopting fresh
          // backend OAuth metadata and auto-detected platform IDs for untouched fields.
          const merged = { ...curDraft } as Record<string, unknown>;
          const prevRec = prevSynced as unknown as Record<string, unknown>;
          const nextRec = normalized as unknown as Record<string, unknown>;
          for (const key of Object.keys(nextRec) as (keyof AppConfig)[]) {
            if (BACKEND_OWNED_OAUTH_KEYS.has(key) || merged[key] === prevRec[key]) {
              merged[key] = nextRec[key];
            }
          }
          draft = merged as unknown as AppConfig;
        }
      }
    }
  });

  onMount(async () => {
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
    inlineSecrets = {};
  });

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

  async function revealSavedSecret(key: string): Promise<string | null> {
    if (!isTauriRuntime()) {
      const hint = savedSecretHints[key];
      return hint && hint !== 'INVALID_URL' ? hint : null;
    }
    try {
      const val = await api.revealSecret(key);
      if (val === null && savedSecretSet.has(key)) {
        msg = { kind: 'err', text: i18n.t.settings.revealEnvOnlyHint };
      }
      return val;
    } catch (e) {
      msg = { kind: 'err', text: String(e) };
      return null;
    }
  }

  function detectSystemTimezone() {
    if (!draft) return;
    const tz = detectHostTz();
    if (tz) {
      draft.timezone = tz;
      msg = { kind: 'ok', text: `${i18n.t.settings.tzDetectedMsg} ${tz}` };
    }
  }

  function handleInlineSecretChange(key: string, value: string) {
    inlineSecrets = { ...inlineSecrets, [key]: value };
  }

  function syncSavedRedirectUri(uri: string) {
    if (lastSyncedConfig) {
      lastSyncedConfig = { ...lastSyncedConfig, oauth_https_redirect_uri: uri };
      lastSyncedJson = JSON.stringify(lastSyncedConfig);
    }
  }

  function discardDraft() {
    if (!status?.config) return;
    const restored = normalizeConfig(status.config);
    draft = restored;
    lastSyncedConfig = { ...restored };
    lastSyncedJson = JSON.stringify(restored);
    inlineSecrets = {};
  }

  function resetAfterBackupRestore() {
    draft = null;
    lastSyncedConfig = null;
    lastSyncedJson = '';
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
      }
      if (secretsToSave.length > 0) {
        for (const [k, val] of secretsToSave) {
          await api.saveSecret(k, val);
          inlineSecrets = { ...inlineSecrets, [k]: '' };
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

  async function saveNamedSecret(key: string, rawValue: string): Promise<boolean> {
    const trimmed = rawValue.trim();
    if (!trimmed) return false;
    if (isApiKeySecretName(key) && looksLikeUrl(trimmed)) {
      msg = { kind: 'err', text: i18n.t.settings.apiKeyUrlBlockedErr };
      return false;
    }
    if (!isTauriRuntime()) {
      msg = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return false;
    }
    savingSecretKey = key;
    msg = null;
    try {
      await api.saveSecret(key, trimmed);
      inlineSecrets = { ...inlineSecrets, [key]: '' };
      await onRefresh();
      msg = { kind: 'ok', text: `${i18n.t.settings.secretSavedPrefix} ${key}` };
      return true;
    } catch (e) {
      msg = { kind: 'err', text: `${i18n.t.settings.secretFailPrefix} ${String(e)}` };
      return false;
    } finally {
      savingSecretKey = null;
    }
  }

  async function deleteNamedSecret(key: string): Promise<boolean> {
    if (!isTauriRuntime()) {
      msg = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return false;
    }
    savingSecretKey = key;
    msg = null;
    try {
      await api.saveSecret(key, '');
      inlineSecrets = { ...inlineSecrets, [key]: '' };
      await onRefresh();
      msg = { kind: 'ok', text: `${i18n.t.settings.secretDeletedPrefix} ${key}` };
      return true;
    } catch (e) {
      msg = { kind: 'err', text: `${i18n.t.settings.secretFailPrefix} ${String(e)}` };
      return false;
    } finally {
      savingSecretKey = null;
    }
  }

  async function flushPendingAccountSecrets(keys: string[]) {
    const toSave = keys
      .map((k) => [k, (inlineSecrets[k] ?? '').trim()] as const)
      .filter(([, v]) => v.length > 0);
    if (toSave.length === 0) return;
    const nextInline = { ...inlineSecrets };
    let savedAny = false;
    try {
      for (const [k, v] of toSave) {
        await api.saveSecret(k, v);
        nextInline[k] = '';
        savedAny = true;
      }
    } finally {
      if (savedAny) {
        inlineSecrets = nextInline;
        await onRefresh();
      }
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

  async function handleDiscoverThreadsId() {
    if (!isTauriRuntime()) {
      msg = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    discoveringThreadsId = true;
    msg = null;
    try {
      const res = await api.discoverThreadsId();
      await onRefresh();
      msg = { kind: 'ok', text: res.message };
    } catch (e) {
      msg = { kind: 'err', text: `${i18n.t.settings.oauthFailPrefix} ${String(e)}` };
    } finally {
      discoveringThreadsId = false;
    }
  }

  const subTabs: { id: SettingsSubTab; label: () => string }[] = [
    { id: 'accounts', label: () => i18n.t.settings.tabAccounts },
    { id: 'ai', label: () => i18n.t.settings.tabAiWhisper },
    { id: 'brand', label: () => i18n.t.settings.tabBrand },
    { id: 'advanced', label: () => i18n.t.settings.tabAdvanced },
  ];
</script>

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
      {discoveringMetaIds}
      {discoveringThreadsId}
      onInlineSecretChange={handleInlineSecretChange}
      onSaveSecret={saveNamedSecret}
      onFlushAccountSecrets={flushPendingAccountSecrets}
      onSyncRedirectUri={syncSavedRedirectUri}
      onDiscoverMetaIds={handleDiscoverMetaIds}
      onDiscoverThreadsId={handleDiscoverThreadsId}
      {onRefresh}
      onToast={(t) => (msg = t)}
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
      {hasUnsavedChanges}
      bind:visionStatus
      onInlineSecretChange={handleInlineSecretChange}
      onSaveSecret={saveNamedSecret}
      onRevealSavedSecret={revealSavedSecret}
      onSaveConfig={saveConfig}
      {onRefresh}
      onToast={(t) => (msg = t)}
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
      {discoveringThreadsId}
      bind:storageBreakdown
      bind:visionStatus
      {onChangeLanguage}
      onDiscoverMetaIds={handleDiscoverMetaIds}
      onDiscoverThreadsId={handleDiscoverThreadsId}
      onInlineSecretChange={handleInlineSecretChange}
      onSaveSecret={saveNamedSecret}
      onDeleteSecret={deleteNamedSecret}
      onRevealSavedSecret={revealSavedSecret}
      onResetAfterRestore={resetAfterBackupRestore}
      {onRefresh}
      onToast={(t) => (msg = t)}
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
