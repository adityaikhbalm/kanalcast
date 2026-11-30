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
    disabled: boolean;
    onToggleTarget: (t: StudioTarget, checked: boolean) => void;
    onStaggerChange: (hours: number) => void;
    onApplyCampaignPreset: () => void;
    onDispatch: () => void;
  }

  let {
    targets,
    selected,
    staggerHours,
    disabled,
    onToggleTarget,
    onStaggerChange,
    onApplyCampaignPreset,
    onDispatch,
  }: Props = $props();

  let selectedCount = $derived(targets.filter((t) => selected[t]).length);
</script>

<div class="batch-drawer">
  <div class="batch-head">
    <strong class="batch-title">{i18n.t.studio.batchHeading}</strong>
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

  .batch-title {
    font-size: 13px;
    font-weight: 700;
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
</style>
