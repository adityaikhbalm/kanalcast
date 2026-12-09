<script lang="ts">
  import { i18n } from '../i18n/index.svelte';
  import type { StudioTarget } from '../types';
  import Icon from './Icon.svelte';

  export type { StudioTarget };

  interface Props {
    targets: readonly StudioTarget[];
    selected: Record<StudioTarget, boolean>;
    staggerSeconds: number;
    renderedClipCount: number;
    disabled: boolean;
    onToggleTarget: (t: StudioTarget, checked: boolean) => void;
    onStaggerChange: (seconds: number) => void;
    onApplyCampaignPreset: () => void;
    onDispatch: () => void;
    onDispatchDrip?: (intervalDays: number, hourLocal: number) => void;
  }

  let {
    targets,
    selected,
    staggerSeconds,
    renderedClipCount,
    disabled,
    onToggleTarget,
    onStaggerChange,
    onApplyCampaignPreset,
    onDispatch,
    onDispatchDrip,
  }: Props = $props();

  const PRESET_SECONDS = [0, 7200, 14400, 21600] as const;
  const MAX_CUSTOM_AMOUNT = 10_000;

  function decomposeSeconds(totalSec: number): { amount: number; unit: 'sec' | 'min' | 'hour' } {
    const safe = Number.isFinite(totalSec) ? Math.max(0, Math.floor(totalSec)) : 0;
    if (safe > 0 && safe % 3600 === 0 && safe / 3600 <= MAX_CUSTOM_AMOUNT) {
      return { amount: safe / 3600, unit: 'hour' };
    }
    if (safe > 0 && safe % 60 === 0 && safe / 60 <= MAX_CUSTOM_AMOUNT) {
      return { amount: safe / 60, unit: 'min' };
    }
    return { amount: Math.min(MAX_CUSTOM_AMOUNT, safe), unit: 'sec' };
  }

  let mode = $state<'platform' | 'drip'>('platform');
  let dripIntervalDays = $state(1);
  let dripHourLocal = $state(19);
  let customMode = $state(false);
  let customAmount = $state(15);
  let customAmountInput = $state('15');
  let customUnit = $state<'sec' | 'min' | 'hour'>('min');
  let lastSyncedSeconds: number | null = null;

  $effect(() => {
    const incoming = staggerSeconds;
    if (incoming === lastSyncedSeconds) return;
    lastSyncedSeconds = incoming;
    const isPreset = PRESET_SECONDS.includes(incoming as (typeof PRESET_SECONDS)[number]);
    if (!isPreset) {
      const dec = decomposeSeconds(incoming);
      customMode = true;
      customAmount = dec.amount;
      customAmountInput = String(dec.amount);
      customUnit = dec.unit;
    }
  });

  let selectValue = $derived(
    customMode || !PRESET_SECONDS.includes(staggerSeconds as (typeof PRESET_SECONDS)[number])
      ? 'custom'
      : String(staggerSeconds),
  );

  function unitMultiplier(u: 'sec' | 'min' | 'hour'): number {
    if (u === 'hour') return 3600;
    if (u === 'min') return 60;
    return 1;
  }

  function applyCustomStagger(
    rawAmount: number,
    unit: 'sec' | 'min' | 'hour',
    syncInput = false,
  ) {
    const safeAmt = Number.isFinite(rawAmount)
      ? Math.min(MAX_CUSTOM_AMOUNT, Math.max(0, Math.floor(rawAmount)))
      : 0;
    customAmount = safeAmt;
    customUnit = unit;
    if (syncInput) {
      customAmountInput = String(safeAmt);
    }
    const nextSeconds = safeAmt * unitMultiplier(unit);
    lastSyncedSeconds = nextSeconds;
    onStaggerChange(nextSeconds);
  }

  function handlePresetSelect(raw: string) {
    if (raw === 'custom') {
      customMode = true;
      applyCustomStagger(customAmount, customUnit, true);
      return;
    }
    customMode = false;
    const nextSeconds = Number(raw) || 0;
    lastSyncedSeconds = nextSeconds;
    onStaggerChange(nextSeconds);
  }

  function handleApplyQuickPreset() {
    customMode = false;
    onApplyCampaignPreset();
  }

  let selectedCount = $derived(targets.filter((t) => selected[t]).length);
  const shortFormTargets: readonly StudioTarget[] = [
    'youtube_shorts',
    'instagram',
    'tiktok',
    'facebook',
  ];
  let selectedShortCount = $derived(shortFormTargets.filter((t) => selected[t]).length);
</script>

<div class="batch-drawer">
  <div class="batch-head">
    <strong class="batch-title">{i18n.t.studio.batchHeading}</strong>
    <div class="batch-mode-row">
      <button
        type="button"
        class="btn btn-sm {mode === 'platform' ? 'btn-primary' : ''}"
        onclick={() => (mode = 'platform')}
      >
        {i18n.t.studio.dripModePlatform}
      </button>
      {#if onDispatchDrip}
        <button
          type="button"
          class="btn btn-sm {mode === 'drip' ? 'btn-primary' : ''}"
          onclick={() => (mode = 'drip')}
        >
          {i18n.t.studio.dripModeClips} ({renderedClipCount})
        </button>
      {/if}
    </div>
  </div>

  {#if mode === 'platform'}
    <div class="batch-subhead">
      <button type="button" class="btn btn-sm" onclick={handleApplyQuickPreset}>
        {i18n.t.studio.batchCampaignPresetBtn}
      </button>
      <p class="preset-hint">{i18n.t.studio.batchCampaignPresetHint}</p>
    </div>
    <div class="batch-checks">
      {#each targets as bt}
        <label class="studio-check batch-check-item">
          <input
            type="checkbox"
            checked={selected[bt]}
            onchange={(e) => onToggleTarget(bt, e.currentTarget.checked)}
          />
          <span>{i18n.t.platformShort[bt]}</span>
        </label>
      {/each}
    </div>
    <div class="batch-foot">
      <div class="batch-stagger">
        <label class="field-label" for="batch-stagger">{i18n.t.studio.batchStaggerLabel}</label>
        <select
          id="batch-stagger"
          class="select"
          value={selectValue}
          onchange={(e) => handlePresetSelect(e.currentTarget.value)}
        >
          <option value="0">{i18n.t.studio.batchStagger0}</option>
          <option value="7200">{i18n.t.studio.batchStagger2}</option>
          <option value="14400">{i18n.t.studio.batchStagger4}</option>
          <option value="21600">{i18n.t.studio.batchStagger6}</option>
          <option value="custom">{i18n.t.studio.batchStaggerCustom}</option>
        </select>

        {#if selectValue === 'custom'}
          <div class="custom-stagger-row">
            <input
              type="number"
              class="input mono custom-stagger-num"
              min="0"
              max="10000"
              step="1"
              aria-label={i18n.t.studio.batchStaggerValueAria}
              value={customAmountInput}
              oninput={(e) => {
                customAmountInput = e.currentTarget.value;
                if (customAmountInput.trim() === '') {
                  applyCustomStagger(0, customUnit, false);
                  return;
                }
                applyCustomStagger(Number(customAmountInput), customUnit, false);
              }}
              onchange={(e) => {
                applyCustomStagger(Number(e.currentTarget.value), customUnit, true);
              }}
              onblur={(e) => {
                applyCustomStagger(Number(e.currentTarget.value), customUnit, true);
              }}
            />
            <select
              class="select custom-stagger-unit"
              aria-label={i18n.t.studio.batchStaggerUnitAria}
              value={customUnit}
              onchange={(e) =>
                applyCustomStagger(
                  customAmount,
                  e.currentTarget.value as 'sec' | 'min' | 'hour',
                  true,
                )}
            >
              <option value="sec">{i18n.t.studio.batchUnitSec}</option>
              <option value="min">{i18n.t.studio.batchUnitMin}</option>
              <option value="hour">{i18n.t.studio.batchUnitHour}</option>
            </select>
          </div>
        {/if}
      </div>
      <button
        type="button"
        class="btn btn-primary"
        onclick={onDispatch}
        disabled={selectedCount === 0 || disabled}
      >
        <Icon name="send" size={14} />
        <span>{i18n.t.studio.batchRunBtn} ({selectedCount})</span>
      </button>
    </div>
  {:else}
    <p class="drip-hint">{i18n.t.studio.dripClipsHint}</p>
    <div class="batch-checks">
      {#each shortFormTargets as bt}
        <label class="studio-check batch-check-item">
          <input
            type="checkbox"
            checked={selected[bt]}
            onchange={(e) => onToggleTarget(bt, e.currentTarget.checked)}
          />
          <span>{i18n.t.platformShort[bt]}</span>
        </label>
      {/each}
    </div>
    <div class="batch-foot">
      <div class="drip-controls">
        <div>
          <label class="field-label" for="drip-days">{i18n.t.studio.dripIntervalLabel}</label>
          <select id="drip-days" class="select" bind:value={dripIntervalDays}>
            <option value={1}>{i18n.t.studio.dripEvery1d}</option>
            <option value={2}>{i18n.t.studio.dripEvery2d}</option>
            <option value={3}>{i18n.t.studio.dripEvery3d}</option>
          </select>
        </div>
        <div>
          <label class="field-label" for="drip-hour">{i18n.t.studio.dripHourLabel}</label>
          <select id="drip-hour" class="select mono" bind:value={dripHourLocal}>
            {#each [9, 12, 15, 18, 19, 20, 21] as hr}
              <option value={hr}>{String(hr).padStart(2, '0')}:00</option>
            {/each}
          </select>
        </div>
      </div>
      <button
        type="button"
        class="btn btn-primary"
        onclick={() => onDispatchDrip?.(dripIntervalDays, dripHourLocal)}
        disabled={renderedClipCount < 2 || selectedShortCount === 0 || disabled}
      >
        <Icon name="calendar" size={14} />
        <span>
          {i18n.t.studio.dripRunBtn} ({renderedClipCount} x {selectedShortCount})
        </span>
      </button>
    </div>
  {/if}
</div>

<style>
  .batch-drawer {
    padding: 13px 14px;
    border: 1px solid var(--accent-border);
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .batch-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
  }

  .batch-mode-row {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .batch-subhead {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 5px;
  }

  .preset-hint {
    margin: 0;
    font-size: 11.5px;
    color: var(--text-muted);
    line-height: 1.45;
  }

  .custom-stagger-row {
    margin-top: 8px;
    display: grid;
    grid-template-columns: minmax(76px, 0.75fr) minmax(108px, 1fr);
    gap: 6px;
  }

  .custom-stagger-num,
  .custom-stagger-unit {
    min-height: 36px;
    padding-top: 6px;
    padding-bottom: 6px;
  }

  .batch-title {
    font-size: 13px;
    font-weight: 700;
  }

  .drip-hint {
    margin: 0;
    font-size: 12px;
    color: var(--text-muted);
    line-height: 1.45;
  }

  .batch-checks {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 14px;
  }

  .batch-check-item {
    min-height: 30px;
  }

  .batch-foot {
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 10px;
  }

  .batch-stagger {
    flex: 1 1 200px;
    min-width: 170px;
  }

  .drip-controls {
    display: grid;
    grid-template-columns: repeat(2, minmax(120px, 1fr));
    gap: 8px;
    flex: 1 1 250px;
  }
</style>
