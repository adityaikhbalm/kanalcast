<script lang="ts">
  import { i18n } from '../i18n/index.svelte';
  import Icon from './Icon.svelte';

  export type StudioTarget =
    | 'youtube'
    | 'youtube_shorts'
    | 'instagram'
    | 'tiktok'
    | 'facebook'
    | 'threads';

  interface Props {
    targets: readonly StudioTarget[];
    selected: Record<StudioTarget, boolean>;
    staggerHours: number;
    renderedClipCount: number;
    disabled: boolean;
    onToggleTarget: (t: StudioTarget, checked: boolean) => void;
    onStaggerChange: (hours: number) => void;
    onApplyCampaignPreset: () => void;
    onDispatch: () => void;
    onDispatchDrip?: (intervalDays: number, hourLocal: number) => void;
  }

  let {
    targets,
    selected,
    staggerHours,
    renderedClipCount,
    disabled,
    onToggleTarget,
    onStaggerChange,
    onApplyCampaignPreset,
    onDispatch,
    onDispatchDrip,
  }: Props = $props();

  let mode = $state<'platform' | 'drip'>('platform');
  let dripIntervalDays = $state(1);
  let dripHourLocal = $state(19);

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
      <button type="button" class="btn btn-sm" onclick={onApplyCampaignPreset}>
        {i18n.t.studio.batchCampaignPresetBtn}
      </button>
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
          value={staggerHours}
          onchange={(e) => onStaggerChange(Number(e.currentTarget.value) || 0)}
        >
          <option value={0}>{i18n.t.studio.batchStagger0}</option>
          <option value={2}>{i18n.t.studio.batchStagger2}</option>
          <option value={4}>{i18n.t.studio.batchStagger4}</option>
          <option value={6}>{i18n.t.studio.batchStagger6}</option>
        </select>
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
    justify-content: flex-end;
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
