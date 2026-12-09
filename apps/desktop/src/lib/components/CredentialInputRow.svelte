<script lang="ts">
  import { onDestroy } from 'svelte';
  import { i18n } from '../i18n/index.svelte';
  import Icon from './Icon.svelte';

  const MASKED_SENTINEL = '\u2022'.repeat(24);
  const AUTO_HIDE_MS = 20_000;

  interface Props {
    id: string;
    secretKeyId?: string;
    label: string;
    labelMono?: boolean;
    value: string;
    placeholder: string;
    saved: boolean;
    savedHint?: string | null;
    rejectUrl?: boolean;
    optionalLocal?: boolean;
    saving?: boolean;
    saveVariant?: 'default' | 'amber';
    showInlineSave?: boolean;
    extraActionLabel?: string;
    onExtraAction?: () => void;
    onInput: (val: string) => void;
    onSave?: () => void;
    onRevealSaved?: () => Promise<string | null>;
    hint?: string;
    revealSeq?: number;
  }

  let {
    id,
    secretKeyId,
    label,
    labelMono = false,
    value,
    placeholder,
    saved,
    savedHint = null,
    rejectUrl = false,
    optionalLocal = false,
    saving = false,
    saveVariant = 'default',
    showInlineSave = false,
    extraActionLabel,
    onExtraAction,
    onInput,
    onSave,
    onRevealSaved,
    hint,
    revealSeq = 0,
  }: Props = $props();

  let revealed = $state(false);
  let revealing = $state(false);
  let revealedSavedValue = $state<string | null>(null);
  let autoHideTimer: ReturnType<typeof setTimeout> | null = null;
  let mounted = true;

  function clearAutoHideTimer() {
    if (autoHideTimer) {
      clearTimeout(autoHideTimer);
      autoHideTimer = null;
    }
  }

  function hideRevealedSaved() {
    clearAutoHideTimer();
    if (revealedSavedValue !== null) {
      revealedSavedValue = null;
      revealed = false;
    }
  }

  function scheduleAutoHide() {
    clearAutoHideTimer();
    autoHideTimer = setTimeout(() => {
      autoHideTimer = null;
      if (mounted && revealedSavedValue !== null) {
        revealedSavedValue = null;
        revealed = false;
      }
    }, AUTO_HIDE_MS);
  }

  let hasPendingValue = $derived(value.trim().length > 0);
  let pendingLooksLikeUrl = $derived(
    rejectUrl &&
      hasPendingValue &&
      (value.trim().toLowerCase().startsWith('http://') ||
        value.trim().toLowerCase().startsWith('https://')),
  );
  let hasInvalidUrlSaved = $derived(saved && savedHint === 'INVALID_URL' && !hasPendingValue);
  let hasUrlError = $derived(pendingLooksLikeUrl || hasInvalidUrlSaved);
  let maskedPreview = $derived(
    saved && savedHint && savedHint !== 'INVALID_URL' ? savedHint : null,
  );
  let showingSavedMask = $derived(saved && !hasPendingValue && !revealed);
  let displayValue = $derived(
    hasPendingValue
      ? value
      : revealed && revealedSavedValue !== null
        ? revealedSavedValue
        : saved
          ? MASKED_SENTINEL
          : '',
  );

  $effect(() => {
    if (revealSeq > 0) {
      revealed = true;
    }
  });

  // Immediately clear any revealed saved plaintext when switching secret key or clearing saved state.
  $effect(() => {
    void secretKeyId;
    if (!saved) {
      clearAutoHideTimer();
      revealedSavedValue = null;
      if (!hasPendingValue) revealed = false;
    } else if (!hasPendingValue) {
      clearAutoHideTimer();
      revealedSavedValue = null;
      revealed = false;
    }
  });

  onDestroy(() => {
    mounted = false;
    clearAutoHideTimer();
    revealed = false;
    revealedSavedValue = null;
  });

  async function handleToggleReveal() {
    if (revealed) {
      clearAutoHideTimer();
      revealed = false;
      revealedSavedValue = null;
      return;
    }
    if (hasPendingValue) {
      revealed = true;
      return;
    }
    if (saved && onRevealSaved) {
      const requestedKey = secretKeyId;
      revealing = true;
      try {
        const fetched = await onRevealSaved();
        if (!mounted || requestedKey !== secretKeyId || hasPendingValue) {
          return;
        }
        if (fetched !== null && fetched.length > 0) {
          revealedSavedValue = fetched;
          revealed = true;
          scheduleAutoHide();
        }
      } finally {
        if (mounted) revealing = false;
      }
    }
  }

  function handleInputChange(e: Event & { currentTarget: HTMLInputElement }) {
    const raw = e.currentTarget.value;
    if (showingSavedMask || raw.includes('\u2022')) {
      const cleaned = raw.replace(/\u2022/g, '');
      clearAutoHideTimer();
      revealedSavedValue = null;
      if (cleaned === '') {
        e.currentTarget.value = '';
      }
      onInput(cleaned);
      return;
    }
    if (revealed && revealedSavedValue !== null) {
      if (raw === revealedSavedValue) return;
      clearAutoHideTimer();
      revealedSavedValue = null;
      onInput(raw);
      return;
    }
    onInput(raw);
  }
</script>

<svelte:window onblur={hideRevealedSaved} />

<div class="secret-row">
  <div class="label-row">
    <label class="field-label {labelMono ? 'mono' : ''}" for={id}>{label}</label>
    <div class="label-actions">
      {#if extraActionLabel && onExtraAction}
        <button type="button" class="btn btn-sm" onclick={onExtraAction}>
          {extraActionLabel}
        </button>
      {/if}
      <span
        class="tag {hasUrlError
          ? 'tag-danger'
          : hasPendingValue
            ? 'tag-amber'
            : saved
              ? 'tag-accent'
              : optionalLocal
                ? 'tag-neutral'
                : saveVariant === 'amber'
                  ? 'tag-amber'
                  : 'tag-neutral'} {maskedPreview && !hasPendingValue ? 'mono' : ''}"
      >
        {hasUrlError
          ? i18n.t.settings.keyInvalidUrlBadge
          : hasPendingValue
            ? i18n.t.settings.keyPendingSaveBadge
            : saved
              ? maskedPreview
                ? `${i18n.t.settings.keySavedBadge} · ${maskedPreview}`
                : i18n.t.settings.keySavedBadge
              : optionalLocal
                ? i18n.t.settings.keyOptionalLocalBadge
                : i18n.t.settings.keyNotSetBadge}
      </span>
    </div>
  </div>

  <div class="input-with-btn">
    <input
      {id}
      class="input mono {hasUrlError ? 'input-danger' : ''} {showingSavedMask ? 'input-saved-mask' : ''}"
      type={revealed ? 'text' : 'password'}
      autocomplete="new-password"
      autocapitalize="off"
      autocorrect="off"
      spellcheck={false}
      value={displayValue}
      onfocus={(e) => {
        if (showingSavedMask) e.currentTarget.select();
      }}
      oninput={handleInputChange}
      onkeydown={(e) => {
        if (e.key === 'Enter' && showInlineSave && onSave && hasPendingValue && !saving) {
          e.preventDefault();
          onSave();
        }
      }}
      placeholder={hasInvalidUrlSaved
        ? i18n.t.settings.keyInvalidUrlPlaceholder
        : saved
          ? maskedPreview
            ? `${i18n.t.settings.keySavedBadge} (${maskedPreview}) - ${i18n.t.settings.secretReplaceHint}`
            : i18n.t.settings.secretSavedPlaceholder
          : placeholder}
    />
    <button
      type="button"
      class="btn btn-sm"
      disabled={revealing || (!hasPendingValue && !(saved && onRevealSaved))}
      title={revealed
        ? i18n.t.settings.hideSecretAria
        : hasPendingValue || (saved && onRevealSaved)
          ? i18n.t.settings.showSecretAria
          : i18n.t.settings.secretVaultLockedTooltip}
      aria-label={revealed ? i18n.t.settings.hideSecretAria : i18n.t.settings.showSecretAria}
      onclick={() => void handleToggleReveal()}
    >
      <Icon name={revealed ? 'eye-off' : 'eye'} size={14} />
    </button>
    {#if showInlineSave && onSave}
      <button
        type="button"
        class="btn btn-sm {saveVariant === 'amber' ? 'btn-amber' : ''}"
        disabled={saving || !hasPendingValue}
        onclick={onSave}
      >
        {#if saveVariant === 'amber'}
          <Icon name="key" size={13} />
        {/if}
        <span>{i18n.t.settings.saveKeyInlineBtn}</span>
      </button>
    {/if}
  </div>

  {#if pendingLooksLikeUrl}
    <p class="secret-hint secret-hint-danger">{i18n.t.settings.apiKeyUrlBlockedErr}</p>
  {:else if hasInvalidUrlSaved}
    <p class="secret-hint secret-hint-danger">{i18n.t.settings.keyInvalidUrlHint}</p>
  {:else if hint}
    <p class="secret-hint">{hint}</p>
  {/if}
</div>

<style>
  .secret-row {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .label-actions {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .input-danger {
    border-color: var(--danger);
  }

  .input-saved-mask {
    letter-spacing: 0.08em;
    color: var(--text-secondary);
  }

  .secret-hint {
    margin: 2px 0 0 0;
    font-size: 12px;
    color: var(--text-muted);
    line-height: 1.45;
  }

  .secret-hint-danger {
    color: var(--danger);
    font-weight: 500;
  }
</style>
