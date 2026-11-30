<script lang="ts">
  import { i18n } from '../i18n/index.svelte';
  import Icon from './Icon.svelte';

  interface Props {
    id: string;
    label: string;
    labelMono?: boolean;
    value: string;
    placeholder: string;
    saved: boolean;
    optionalLocal?: boolean;
    saving?: boolean;
    saveVariant?: 'default' | 'amber';
    showInlineSave?: boolean;
    extraActionLabel?: string;
    onExtraAction?: () => void;
    onInput: (val: string) => void;
    onSave?: () => void;
    hint?: string;
    revealSeq?: number;
  }

  let {
    id,
    label,
    labelMono = false,
    value,
    placeholder,
    saved,
    optionalLocal = false,
    saving = false,
    saveVariant = 'default',
    showInlineSave = false,
    extraActionLabel,
    onExtraAction,
    onInput,
    onSave,
    hint,
    revealSeq = 0,
  }: Props = $props();

  let revealed = $state(false);
  let hasPendingValue = $derived(value.trim().length > 0);

  $effect(() => {
    if (revealSeq > 0) {
      revealed = true;
    }
  });
</script>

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
        class="tag {hasPendingValue
          ? 'tag-amber'
          : saved
            ? 'tag-accent'
            : optionalLocal
              ? 'tag-neutral'
              : saveVariant === 'amber'
                ? 'tag-amber'
                : 'tag-neutral'}"
      >
        {hasPendingValue
          ? i18n.t.settings.keyPendingSaveBadge
          : saved
            ? i18n.t.settings.keySavedBadge
            : optionalLocal
              ? i18n.t.settings.keyOptionalLocalBadge
              : i18n.t.settings.keyNotSetBadge}
      </span>
    </div>
  </div>

  <div class="input-with-btn">
    <input
      {id}
      class="input mono"
      type={revealed ? 'text' : 'password'}
      {value}
      oninput={(e) => onInput(e.currentTarget.value)}
      placeholder={saved ? i18n.t.settings.secretSavedPlaceholder : placeholder}
    />
    <button
      type="button"
      class="btn btn-sm"
      aria-label={revealed ? i18n.t.settings.hideSecretAria : i18n.t.settings.showSecretAria}
      onclick={() => (revealed = !revealed)}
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

  {#if hint}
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

  .secret-hint {
    margin: 2px 0 0 0;
    font-size: 12px;
    color: var(--text-muted);
    line-height: 1.45;
  }
</style>
