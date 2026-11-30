<script module lang="ts">
  let tzSelectCounter = 0;
</script>

<script lang="ts">
  import { i18n } from '../i18n/index.svelte';
  import {
    detectSystemTimezone,
    getWorldTimezones,
    INDONESIA_TIMEZONES,
    INDONESIA_TZ_IDS,
  } from '../timezones';
  import Icon from './Icon.svelte';

  interface Props {
    timezone: string;
    saving?: boolean;
    compact?: boolean;
    onChange: (nextTz: string) => Promise<void>;
  }

  let { timezone, saving = false, compact = false, onChange }: Props = $props();

  const selectId = `tz-quick-select-${++tzSelectCounter}`;
  const worldTimezones = getWorldTimezones();

  async function handleSelect(e: Event) {
    const next = (e.currentTarget as HTMLSelectElement).value;
    if (next && next !== timezone) {
      await onChange(next);
    }
  }

  async function handleDetect() {
    const detected = detectSystemTimezone();
    if (detected && detected !== timezone) {
      await onChange(detected);
    }
  }
</script>

<div class="tz-quick {compact ? 'compact' : ''}">
  <span class="tz-icon" aria-hidden="true">
    <Icon name="clock" size={14} />
  </span>
  <label class="sr-only" for={selectId}>
    {i18n.t.dashboard.quickTzLabel}
  </label>
  <select
    id={selectId}
    class="tz-select mono"
    value={timezone}
    disabled={saving}
    aria-label={i18n.t.dashboard.quickTzLabel}
    onchange={(e) => void handleSelect(e)}
  >
    <optgroup label={i18n.t.settings.tzGroupIndonesia}>
      {#each INDONESIA_TIMEZONES as tz}
        <option value={tz.id}>{compact ? `${tz.shortTag} · ${tz.id}` : tz.label}</option>
      {/each}
    </optgroup>
    {#if timezone && !INDONESIA_TZ_IDS.has(timezone) && !worldTimezones.includes(timezone)}
      <option value={timezone}>{timezone}</option>
    {/if}
    <optgroup label={i18n.t.settings.tzGroupAll}>
      {#each worldTimezones as tz}
        <option value={tz}>{tz}</option>
      {/each}
    </optgroup>
  </select>
  <button
    type="button"
    class="tz-detect-btn"
    disabled={saving}
    title={i18n.t.dashboard.quickTzDetectTitle}
    aria-label={i18n.t.dashboard.quickTzDetectTitle}
    onclick={() => void handleDetect()}
  >
    <Icon name="target" size={13} />
    {#if !compact}
      <span>{i18n.t.dashboard.quickTzAutoShort}</span>
    {/if}
  </button>
</div>

<style>
  .tz-quick {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 3px 6px 3px 9px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border-strong);
    background: var(--bg-surface);
    min-height: 40px;
    min-width: 0;
    max-width: 100%;
    transition: border-color 140ms ease;
  }

  .tz-quick:hover {
    border-color: var(--accent);
  }

  .tz-quick.compact {
    min-height: 34px;
    padding: 2px 4px 2px 8px;
    background: var(--bg-inset);
    border-color: var(--border);
  }

  .tz-icon {
    color: var(--accent);
    display: inline-flex;
    flex-shrink: 0;
  }

  .tz-select {
    -webkit-appearance: none;
    -moz-appearance: none;
    appearance: none;
    background-color: transparent;
    background-image: url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='11' height='11' viewBox='0 0 12 12' fill='none'%3E%3Cpath d='M2.5 4.25L6 7.75L9.5 4.25' stroke='%238f9bb0' stroke-width='1.6' stroke-linecap='square'/%3E%3C/svg%3E");
    background-repeat: no-repeat;
    background-position: right 4px center;
    border: none;
    color: var(--text);
    font-size: 12px;
    font-weight: 600;
    max-width: 225px;
    min-width: 0;
    padding: 4px 20px 4px 2px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .tz-select::picker-icon {
    display: none;
  }

  .tz-select::-ms-expand {
    display: none;
  }

  .tz-quick.compact .tz-select {
    max-width: 158px;
    font-size: 11.5px;
  }

  .tz-select option,
  .tz-select optgroup {
    background: var(--bg-surface);
    color: var(--text);
  }

  .tz-detect-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    min-height: 28px;
    padding: 4px 8px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border);
    background: var(--bg-inset);
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 600;
    flex-shrink: 0;
    transition: background-color 140ms ease, border-color 140ms ease, color 140ms ease;
  }

  .tz-detect-btn:hover:not(:disabled) {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent);
  }

  @media (max-width: 640px) {
    .tz-quick,
    .tz-quick.compact {
      min-height: 44px;
    }

    .tz-select,
    .tz-quick.compact .tz-select {
      flex: 1 1 auto;
      max-width: 100%;
    }

    .tz-detect-btn {
      min-height: 36px;
      min-width: 36px;
      justify-content: center;
    }
  }
</style>
