<script lang="ts">
  import CredentialInputRow from '../CredentialInputRow.svelte';
  import Icon from '../Icon.svelte';
  import ModelPickerField from '../ModelPickerField.svelte';
  import { i18n } from '../../i18n/index.svelte';
  import { llmSecretKeyForProvider } from '../../security';
  import { DEFAULT_MODELS_BY_PROVIDER, isLocalhostBaseUrl } from '../../settingsConfig';
  import { requiredVisionModelsFor } from '../../studioWorkspace';
  import type {
    AppConfig,
    SystemStatus,
    VisionDownloadProgress,
    VisionStatus,
    WhisperDownloadProgress,
  } from '../../types';

  interface Props {
    status: SystemStatus | null;
    draft: AppConfig;
    lastSyncedConfig: AppConfig | null;
    inlineSecrets: Record<string, string>;
    savedSecretSet: Set<string>;
    savedSecretHints: Record<string, string>;
    savingSecretKey: string | null;
    savingConfig: boolean;
    whisperViewMode: 'offline' | 'online';
    whisperModeManuallyChosen: boolean;
    fetchedLlmModels: string[];
    fetchingLlmModels: boolean;
    fetchedWhisperModels: string[];
    fetchingWhisperModels: boolean;
    testingAi: boolean;
    aiTestOk: string | null;
    llmPickerRef: ModelPickerField | null;
    whisperPickerRef: ModelPickerField | null;
    downloadingWhisper: boolean;
    deletingWhisperModel: string | null;
    confirmDeleteWhisperModel: string | null;
    whisperProgress: WhisperDownloadProgress | null;
    visionStatus: VisionStatus | null;
    downloadingVision: boolean;
    deletingVisionModel: string | null;
    confirmDeleteVisionModel: string | null;
    visionProgress: VisionDownloadProgress | null;
    onInlineSecretChange: (key: string, value: string) => void;
    onSaveSecret: (key: string, value: string) => Promise<void> | void;
    onRevealSavedSecret: (key: string) => Promise<string | null>;
    onFetchLlmModels: () => Promise<void> | void;
    onTestAi: () => Promise<void> | void;
    onSyncAutoWhisperMode: () => void;
    onDownloadWhisperOffline: () => Promise<void> | void;
    onActivateOfflineModel: (modelId: string) => Promise<void> | void;
    onDeleteWhisperModel: (modelId: string) => Promise<void> | void;
    onFetchWhisperModels: () => Promise<void> | void;
    onDownloadVisionPack: () => Promise<void> | void;
    onDeleteVisionModel: (modelId: string) => Promise<void> | void;
  }

  let {
    status,
    draft = $bindable(),
    lastSyncedConfig,
    inlineSecrets,
    savedSecretSet,
    savedSecretHints,
    savingSecretKey,
    savingConfig,
    whisperViewMode = $bindable(),
    whisperModeManuallyChosen = $bindable(),
    fetchedLlmModels = $bindable(),
    fetchingLlmModels,
    fetchedWhisperModels,
    fetchingWhisperModels,
    testingAi,
    aiTestOk = $bindable(),
    llmPickerRef = $bindable(),
    whisperPickerRef = $bindable(),
    downloadingWhisper,
    deletingWhisperModel,
    confirmDeleteWhisperModel,
    whisperProgress,
    visionStatus,
    downloadingVision,
    deletingVisionModel,
    confirmDeleteVisionModel,
    visionProgress,
    onInlineSecretChange,
    onSaveSecret,
    onRevealSavedSecret,
    onFetchLlmModels,
    onTestAi,
    onSyncAutoWhisperMode,
    onDownloadWhisperOffline,
    onActivateOfflineModel,
    onDeleteWhisperModel,
    onFetchWhisperModels,
    onDownloadVisionPack,
    onDeleteVisionModel,
  }: Props = $props();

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

  function isSecretSaved(key: string): boolean {
    return savedSecretSet.has(key);
  }

  let activeWhisperMode = $derived<'offline' | 'online'>(
    draft.whisper_mode === 'online' ? 'online' : 'offline',
  );

  let activeLlmSecretKey = $derived(llmSecretKeyForProvider(draft.llm_provider));

  let activeLlmUsesLegacyFallback = $derived(
    !savedSecretSet.has(activeLlmSecretKey) &&
      Boolean(lastSyncedConfig) &&
      draft.llm_provider.trim().toLowerCase() ===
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

  let llmIsLocal = $derived(
    draft.llm_provider === 'openai_compatible' && isLocalhostBaseUrl(draft.llm_base_url ?? ''),
  );

  let activeLlmReady = $derived(
    llmIsLocal || (isActiveLlmKeySaved && activeLlmKeyHint !== 'INVALID_URL'),
  );

  let llmModelSuggestions = $derived.by(() => {
    const base =
      fetchedLlmModels.length > 0
        ? fetchedLlmModels
        : (DEFAULT_MODELS_BY_PROVIDER[draft.llm_provider ?? 'gemini'] ?? []);
    const q = (draft.llm_model ?? '').trim().toLowerCase();
    if (!q || base.includes(draft.llm_model ?? '')) {
      return base;
    }
    const filtered = base.filter((m) => m.toLowerCase().includes(q));
    return filtered.length > 0 ? filtered : base;
  });

  let selectedOfflineModelInfo = $derived.by(() => {
    const models = status?.whisper_status?.models ?? [];
    const target = draft.whisper_offline_model ?? 'large-v3-turbo-q5_0';
    return models.find((m) => m.id === target) ?? models[0] ?? null;
  });

  let whisperEngineInstalled = $derived(Boolean(status?.whisper_status?.engine_installed));
  let selectedOfflineInstalled = $derived(Boolean(selectedOfflineModelInfo?.installed));
  let selectedOfflineIsActive = $derived(
    status?.whisper_status?.mode === 'offline' &&
      status?.whisper_status?.active_model_id ===
        (draft.whisper_offline_model ?? 'large-v3-turbo-q5_0'),
  );
  let selectedOfflineReady = $derived(
    whisperEngineInstalled && selectedOfflineInstalled && selectedOfflineIsActive,
  );

  let whisperModelSuggestions = $derived.by(() => {
    const base =
      fetchedWhisperModels.length > 0
        ? fetchedWhisperModels
        : ['whisper-large-v3-turbo', 'whisper-large-v3', 'whisper-1', 'gpt-4o-mini-transcribe'];
    const q = (draft.whisper_model ?? '').trim().toLowerCase();
    if (!q || base.includes(draft.whisper_model ?? '')) return base;
    const filtered = base.filter((m) => m.toLowerCase().includes(q));
    return filtered.length > 0 ? filtered : base;
  });

  let activeVisionMode = $derived(draft.vision_subject_mode || 'auto');
  let activeVisionTier = $derived(draft.vision_model_tier || 'light');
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
</script>

<div class="two-col-even">
  <!-- Card A: Text AI & SEO Assistant -->
  <section class="panel">
    <div class="panel-head-row">
      <div>
        <h2 class="section-title">{i18n.t.settings.aiCardTitle}</h2>
        <p class="sub-note">{i18n.t.settings.aiCardDesc}</p>
      </div>
      <span class="tag {activeLlmReady ? 'tag-accent' : 'tag-neutral'}">
        {activeLlmReady ? i18n.t.settings.statusReady : i18n.t.settings.statusUnconfigured}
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
        onRevealSaved={() => onRevealSavedSecret(activeLlmRevealKey)}
        onInput={(v) => onInlineSecretChange(activeLlmSecretKey, v)}
        onSave={() => void onSaveSecret(activeLlmSecretKey, inlineSecrets[activeLlmSecretKey] ?? '')}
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
          draft.llm_model = val;
        }}
        onFetch={() => void onFetchLlmModels()}
      />

      <div class="ai-test-row">
        <button
          type="button"
          class="btn btn-primary btn-sm"
          onclick={() => void onTestAi()}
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
              onclick={() => void onActivateOfflineModel(selectedOfflineModelInfo!.id)}
              disabled={savingConfig}
            >
              <Icon name="check" size={14} />
              <span>{i18n.t.settings.whisperActivateModelBtn}</span>
            </button>
          {:else}
            <button
              type="button"
              class="btn btn-primary btn-sm"
              onclick={() => void onDownloadWhisperOffline()}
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
                      onclick={() => void onActivateOfflineModel(im.id)}
                    >
                      {i18n.t.settings.whisperUseBtn}
                    </button>
                  {/if}
                  <button
                    type="button"
                    class="btn btn-sm {confirmDeleteWhisperModel === im.id ? 'btn-danger' : 'btn-ghost'}"
                    disabled={deletingWhisperModel === im.id}
                    onclick={() => void onDeleteWhisperModel(im.id)}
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
                  draft.whisper_base_url = wp.baseUrl;
                  draft.whisper_model = wp.model;
                  onSyncAutoWhisperMode();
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
            oninput={onSyncAutoWhisperMode}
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
          onRevealSaved={() => onRevealSavedSecret('WHISPER_API_KEY')}
          onInput={(v) => onInlineSecretChange('WHISPER_API_KEY', v)}
          onSave={() => void onSaveSecret('WHISPER_API_KEY', inlineSecrets['WHISPER_API_KEY'] ?? '')}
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
            draft.whisper_model = val;
            onSyncAutoWhisperMode();
          }}
          onFetch={() => void onFetchWhisperModels()}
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
            onclick={() => void onDownloadVisionPack()}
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
                  onclick={() => void onDeleteVisionModel(vm.id)}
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

<style>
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

  .form {
    display: flex;
    flex-direction: column;
    gap: 12px;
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

  .ai-test-row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
    justify-content: flex-start;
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

  .dl-stage {
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .oauth-btn-row {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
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

  @media (max-width: 1120px) {
    .two-col-even {
      grid-template-columns: minmax(0, 1fr);
    }
  }

  @media (max-width: 640px) {
    .mode-opt,
    .chip-btn {
      min-height: 44px;
    }
  }
</style>
