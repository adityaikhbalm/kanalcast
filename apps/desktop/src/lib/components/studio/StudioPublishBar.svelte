<script lang="ts">
  import { i18n } from '../../i18n/index.svelte';
  import { STUDIO_TARGETS } from '../../studio/composerState.svelte';
  import type { StudioSession } from '../../studio/studioSession.svelte';
  import Icon from '../Icon.svelte';
  import StudioBatchDrawer from '../StudioBatchDrawer.svelte';

  interface Props {
    studio: StudioSession;
  }

  let { studio }: Props = $props();
  let batchOpen = $state(false);
</script>

<div class="publish-bar">
  <div class="sched-field">
    <label class="field-label" for="sched-time">{i18n.t.studio.scheduleTimeLabel}</label>
    <input
      id="sched-time"
      class="input mono"
      type="datetime-local"
      bind:value={studio.composer.scheduleLocal}
      oninput={() => {
        studio.composer.activeSchedPreset = null;
        studio.composer.appliedSlotNotice = null;
      }}
    />
    <div class="sched-presets">
      <button
        type="button"
        class="sched-chip {studio.composer.activeSchedPreset === 'plus2h' ? 'active' : ''}"
        aria-pressed={studio.composer.activeSchedPreset === 'plus2h'}
        onclick={() => studio.composer.applyQuickSchedule('plus2h')}
      >
        {i18n.t.studio.quickPlus2h}
      </button>
      <button
        type="button"
        class="sched-chip {studio.composer.activeSchedPreset === 'tomorrow19' ? 'active' : ''}"
        aria-pressed={studio.composer.activeSchedPreset === 'tomorrow19'}
        onclick={() => studio.composer.applyQuickSchedule('tomorrow19')}
      >
        {i18n.t.studio.quickTomorrow19}
      </button>
      <button
        type="button"
        class="sched-chip {studio.composer.activeSchedPreset === 'weekend19' ? 'active' : ''}"
        aria-pressed={studio.composer.activeSchedPreset === 'weekend19'}
        onclick={() => studio.composer.applyQuickSchedule('weekend19')}
      >
        {i18n.t.studio.quickWeekend19}
      </button>
    </div>
  </div>
  <div class="pub-btns">
    <button
      type="button"
      class="btn"
      aria-expanded={batchOpen}
      onclick={() => (batchOpen = !batchOpen)}
    >
      <span>{i18n.t.studio.batchToggleBtn}</span>
    </button>
    <button
      type="button"
      class="btn btn-amber"
      onclick={() => void studio.dispatchPublish(false)}
      disabled={!studio.canPublish || Boolean(studio.busyMessage)}
    >
      <Icon name="clock" size={14} />
      <span>{i18n.t.studio.scheduleBtn}</span>
    </button>
    <button
      type="button"
      class="btn btn-primary"
      onclick={() => void studio.dispatchPublish(true)}
      disabled={!studio.canPublish || Boolean(studio.busyMessage)}
    >
      <Icon name="send" size={14} />
      <span>{i18n.t.studio.publishNowBtn}</span>
    </button>
  </div>
</div>

{#if batchOpen}
  <StudioBatchDrawer
    targets={[...STUDIO_TARGETS]}
    selected={studio.composer.batchTargets}
    staggerSeconds={studio.composer.batchStaggerSeconds}
    renderedClipCount={studio.clips.renderedClips.length}
    disabled={Boolean(studio.busyMessage)}
    onToggleTarget={(t, checked) => studio.composer.toggleBatchTarget(t, checked)}
    onStaggerChange={(sec) => {
      studio.composer.batchStaggerSeconds = sec;
    }}
    onApplyCampaignPreset={() => studio.composer.applyCampaignPreset()}
    onDispatch={() => studio.dispatchBatch()}
    onDispatchDrip={(intervalDays, hourLocal) =>
      studio.dispatchDripCampaign(intervalDays, hourLocal)}
  />
{/if}

<style>
  .publish-bar {
    padding-top: 14px;
    border-top: 1px solid var(--border);
    display: flex;
    justify-content: space-between;
    align-items: flex-end;
    flex-wrap: wrap;
    gap: 12px;
  }

  .sched-field {
    flex: 1 1 200px;
    min-width: 0;
  }

  .sched-presets {
    margin-top: 6px;
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .sched-chip {
    min-height: 28px;
    padding: 3px 9px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border);
    background: var(--bg-inset);
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 600;
  }

  .sched-chip:hover {
    border-color: var(--accent);
    color: var(--text);
  }

  .sched-chip.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent);
  }

  .pub-btns {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  @media (max-width: 640px) {
    .sched-chip {
      min-height: 44px;
    }
  }
</style>
