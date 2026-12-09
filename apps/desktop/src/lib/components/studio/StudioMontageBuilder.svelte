<script lang="ts">
  import { formatDuration } from '../../api';
  import { i18n } from '../../i18n/index.svelte';
  import type { StudioSession } from '../../studio/studioSession.svelte';
  import type { MontagePlan, MontageSegment } from '../../types';
  import Icon from '../Icon.svelte';

  interface Props {
    studio: StudioSession;
  }

  let { studio }: Props = $props();

  let editingPlanId = $state<string | null>(null);
  let planDraftLabel = $state('');
  let planDraftReason = $state('');

  let editingSceneIdx = $state<number | null>(null);
  let sceneDraftRole = $state('');
  let sceneDraftNote = $state('');
  let sceneDraftStart = $state(0);
  let sceneDraftEnd = $state(10);
  let sceneRangeError = $state<string | null>(null);

  // Reset inline drafts whenever project, selected montage plan, or segment revision changes
  // (covers reorder, undo/redo, delete, and montage switch so edits never clobber the wrong scene).
  $effect(() => {
    void studio.project?.id;
    void studio.clips.selectedMontageId;
    void studio.clips.montageRevision;
    editingSceneIdx = null;
    sceneRangeError = null;
  });

  $effect(() => {
    void studio.project?.id;
    const plans = studio.clips.montagePlans;
    if (editingPlanId !== null && !plans.some((p) => p.id === editingPlanId)) {
      editingPlanId = null;
    }
  });

  function startEditPlan(plan: MontagePlan) {
    editingPlanId = plan.id;
    planDraftLabel = plan.label;
    planDraftReason = plan.reason;
  }

  function saveEditPlan(id: string) {
    studio.updateMontagePlan(id, {
      label: planDraftLabel,
      reason: planDraftReason,
    });
    editingPlanId = null;
  }

  function startEditScene(idx: number, seg: MontageSegment) {
    editingSceneIdx = idx;
    sceneDraftRole = seg.role;
    sceneDraftNote = seg.note;
    sceneDraftStart = seg.start_sec;
    sceneDraftEnd = seg.end_sec;
    sceneRangeError = null;
  }

  function saveEditScene(idx: number) {
    if (
      !Number.isFinite(sceneDraftStart) ||
      !Number.isFinite(sceneDraftEnd) ||
      sceneDraftStart < 0 ||
      sceneDraftEnd <= sceneDraftStart + 0.5
    ) {
      sceneRangeError = i18n.t.studio.errClipRangeMin;
      return;
    }
    sceneRangeError = null;
    studio.updateMontageSegment(idx, {
      role: sceneDraftRole.trim(),
      note: sceneDraftNote.trim(),
      start_sec: sceneDraftStart,
      end_sec: sceneDraftEnd,
    });
    editingSceneIdx = null;
  }
</script>

<div class="montage-builder">
  <div class="presets-head">
    <span class="field-label presets-label">{i18n.t.studio.montageHeading}</span>
    <div class="head-btn-row">
      {#if studio.clips.montagePlans.length === 0}
        <button
          type="button"
          class="btn btn-sm"
          onclick={() => void studio.runAiHighlightMontages('fresh')}
          disabled={Boolean(studio.busyMessage)}
        >
          <Icon name="pulse" size={13} />
          <span>
            {studio.busyAction === 'ai_montage'
              ? i18n.t.studio.montageAiBusyBtn
              : i18n.t.studio.montageAiBtn}
          </span>
        </button>
        <button
          type="button"
          class="btn btn-sm"
          onclick={() => studio.createManualMontage()}
          disabled={!studio.project || Boolean(studio.busyMessage)}
        >
          <Icon name="plus" size={13} />
          <span>{i18n.t.studio.montageNewPlanBtn}</span>
        </button>
        <button
          type="button"
          class="btn btn-sm"
          onclick={() => studio.addCurrentRangeToMontage()}
          disabled={!studio.project || studio.clips.clipEnd <= studio.clips.clipStart + 0.5 || Boolean(studio.busyMessage)}
        >
          {i18n.t.studio.montageAddFromRangeBtn}
        </button>
        {#if studio.clips.montageSegments.length > 0}
          <button
            type="button"
            class="btn btn-sm btn-ghost"
            onclick={() => studio.clearAllMontagePlans()}
            disabled={Boolean(studio.busyMessage)}
          >
            <Icon name="close" size={12} />
            <span>{i18n.t.studio.montageClearAllBtn}</span>
          </button>
        {/if}
      {:else}
        <button
          type="button"
          class="btn btn-sm"
          onclick={() => void studio.runAiHighlightMontages('variation')}
          disabled={Boolean(studio.busyMessage)}
        >
          <Icon name="pulse" size={13} />
          <span>
            {studio.busyAction === 'ai_montage_more'
              ? i18n.t.studio.montageMoreBusyBtn
              : i18n.t.studio.montageMoreBtn}
          </span>
        </button>
        <button
          type="button"
          class="btn btn-sm"
          onclick={() => void studio.runAiHighlightMontages('fresh')}
          disabled={Boolean(studio.busyMessage)}
        >
          <Icon name="refresh" size={13} />
          <span>
            {studio.busyAction === 'ai_montage'
              ? i18n.t.studio.montageAiBusyBtn
              : i18n.t.studio.montageRegenerateBtn}
          </span>
        </button>
        <button
          type="button"
          class="btn btn-sm"
          onclick={() => studio.createManualMontage()}
          disabled={!studio.project || Boolean(studio.busyMessage)}
        >
          <Icon name="plus" size={13} />
          <span>{i18n.t.studio.montageNewPlanBtn}</span>
        </button>
        <button
          type="button"
          class="btn btn-sm btn-ghost"
          onclick={() => studio.clearAllMontagePlans()}
          disabled={Boolean(studio.busyMessage)}
        >
          <Icon name="close" size={12} />
          <span>{i18n.t.studio.montageClearAllBtn}</span>
        </button>
        <button
          type="button"
          class="btn btn-sm"
          onclick={() => studio.addCurrentRangeToMontage()}
          disabled={!studio.project || studio.clips.clipEnd <= studio.clips.clipStart + 0.5 || Boolean(studio.busyMessage)}
        >
          {i18n.t.studio.montageAddFromRangeBtn}
        </button>
      {/if}
    </div>
  </div>

  {#if studio.clips.montagePlans.length > 0}
    <div class="preset-list">
      {#each studio.clips.montagePlans as plan (plan.id)}
        {@const isPlanActive = studio.clips.selectedMontageId === plan.id}
        <div
          class="preset-card {isPlanActive ? 'active' : ''} {editingPlanId === plan.id ? 'editing' : ''}"
        >
          {#if editingPlanId === plan.id}
            <div class="inline-editor">
              <div class="inline-editor-grid">
                <label class="inline-field">
                  <span class="field-label">{i18n.t.studio.montageEditPlanTitleLabel}</span>
                  <input type="text" class="input input-sm" bind:value={planDraftLabel} />
                </label>
                <label class="inline-field">
                  <span class="field-label">{i18n.t.studio.montageEditPlanReasonLabel}</span>
                  <input type="text" class="input input-sm" bind:value={planDraftReason} />
                </label>
              </div>
              <div class="inline-editor-actions">
                <button
                  type="button"
                  class="btn btn-primary btn-sm"
                  onclick={() => saveEditPlan(plan.id)}
                >
                  <Icon name="check" size={12} />
                  <span>{i18n.t.studio.clipEditSaveBtn}</span>
                </button>
                <button
                  type="button"
                  class="btn btn-sm btn-ghost"
                  onclick={() => (editingPlanId = null)}
                >
                  {i18n.t.studio.clipEditCancelBtn}
                </button>
              </div>
            </div>
          {:else}
            <button
              type="button"
              class="preset-main"
              onclick={() => studio.clips.selectMontagePlan(plan)}
            >
              <div class="preset-top">
                <strong>{plan.label}</strong>
                {#if plan.score != null}
                  <span class="tag tag-accent mono preset-score">{plan.score}/100</span>
                {/if}
                <span class="tag tag-neutral mono">
                  {plan.segments.length} {i18n.t.studio.montageSceneCountUnit}
                </span>
              </div>
              {#if plan.reason}
                <span class="preset-reason">{plan.reason}</span>
              {/if}
            </button>
            <div class="preset-actions">
              <button
                type="button"
                class="btn btn-sm btn-ghost preset-edit-btn"
                aria-label={i18n.t.studio.montageEditPlanAria}
                title={i18n.t.studio.montageEditPlanAria}
                disabled={Boolean(studio.busyMessage)}
                onclick={() => startEditPlan(plan)}
              >
                <Icon name="edit" size={12} />
              </button>
              <button
                type="button"
                class="btn btn-sm btn-ghost preset-delete-btn"
                aria-label={i18n.t.studio.montageDeletePlanAria}
                title={i18n.t.studio.montageDeletePlanAria}
                disabled={Boolean(studio.busyMessage)}
                onclick={() => studio.deleteMontagePlan(plan.id)}
              >
                <Icon name="close" size={12} />
              </button>
            </div>
          {/if}
        </div>
      {/each}
    </div>
  {/if}

  <div class="montage-toolbar">
    <div class="montage-transition-group">
      <span class="field-label nowrap">{i18n.t.studio.montageTransitionLabel}</span>
      <div class="stage-mode-switch" role="group" aria-label={i18n.t.studio.montageTransitionLabel}>
        <button
          type="button"
          class="stage-mode-btn {studio.clips.montageTransition === 'cut' ? 'active' : ''}"
          aria-pressed={studio.clips.montageTransition === 'cut'}
          disabled={Boolean(studio.busyMessage)}
          onclick={() => studio.handleMontageTransitionChange('cut')}
        >
          {i18n.t.studio.montageTransitionCut}
        </button>
        <button
          type="button"
          class="stage-mode-btn {studio.clips.montageTransition === 'crossfade' ? 'active' : ''}"
          aria-pressed={studio.clips.montageTransition === 'crossfade'}
          disabled={Boolean(studio.busyMessage)}
          onclick={() => studio.handleMontageTransitionChange('crossfade')}
        >
          {i18n.t.studio.montageTransitionCrossfade}
        </button>
      </div>
    </div>
    <div class="montage-summary-tags">
      <span class="tag {studio.clips.montageTotalSec <= 90 ? 'tag-accent' : 'tag-amber'} mono">
        {i18n.t.studio.montageTotalDuration}: {studio.clips.montageTotalSec.toFixed(1)}s
      </span>
    </div>
  </div>

  {#if studio.clips.montageSegments.length > 0}
    <div class="montage-scene-list">
      {#each studio.clips.montageSegments as seg, idx (`${studio.clips.montageRevision}-${idx}-${seg.start_sec}-${seg.end_sec}`)}
        <div class="montage-scene-row {editingSceneIdx === idx ? 'editing' : ''}">
          {#if editingSceneIdx === idx}
            <div class="inline-editor">
              <div class="inline-editor-grid">
                <label class="inline-field">
                  <span class="field-label">{i18n.t.studio.montageSceneRoleLabel}</span>
                  <input type="text" class="input input-sm" bind:value={sceneDraftRole} />
                </label>
                <label class="inline-field">
                  <span class="field-label">{i18n.t.studio.montageSceneNoteLabel}</span>
                  <input type="text" class="input input-sm" bind:value={sceneDraftNote} />
                </label>
              </div>
              <div class="inline-editor-row">
                <label class="inline-field-sm">
                  <span class="field-label">{i18n.t.studio.montageSceneStartLabel}</span>
                  <input
                    type="number"
                    class="input input-sm mono"
                    step="0.5"
                    min="0"
                    bind:value={sceneDraftStart}
                  />
                </label>
                <label class="inline-field-sm">
                  <span class="field-label">{i18n.t.studio.montageSceneEndLabel}</span>
                  <input
                    type="number"
                    class="input input-sm mono"
                    step="0.5"
                    min="1"
                    bind:value={sceneDraftEnd}
                  />
                </label>
                <button
                  type="button"
                  class="btn btn-sm btn-ghost"
                  disabled={studio.clips.clipEnd <= studio.clips.clipStart + 0.5}
                  onclick={() => {
                    sceneDraftStart = Math.round(studio.clips.clipStart * 10) / 10;
                    sceneDraftEnd = Math.round(studio.clips.clipEnd * 10) / 10;
                  }}
                >
                  {i18n.t.studio.clipEditUsePlayerRangeBtn}
                </button>
              </div>
              {#if sceneRangeError}
                <p class="inline-error" role="alert">{sceneRangeError}</p>
              {/if}
              <div class="inline-editor-actions">
                <button
                  type="button"
                  class="btn btn-primary btn-sm"
                  onclick={() => saveEditScene(idx)}
                >
                  <Icon name="check" size={12} />
                  <span>{i18n.t.studio.clipEditSaveBtn}</span>
                </button>
                <button
                  type="button"
                  class="btn btn-sm btn-ghost"
                  onclick={() => {
                    editingSceneIdx = null;
                    sceneRangeError = null;
                  }}
                >
                  {i18n.t.studio.clipEditCancelBtn}
                </button>
              </div>
            </div>
          {:else}
            <button
              type="button"
              class="montage-scene-main"
              onclick={() => void studio.previewMontageSegment(seg.start_sec, seg.end_sec)}
            >
              <span class="tag tag-accent mono">
                #{idx + 1} · {seg.role || i18n.t.studio.montageCustomRole}
              </span>
              <span class="mono preset-time">
                {formatDuration(seg.start_sec)} - {formatDuration(seg.end_sec)}
              </span>
              {#if seg.note}
                <span class="montage-scene-note">{seg.note}</span>
              {/if}
            </button>
            <div class="montage-scene-actions">
              <button
                type="button"
                class="btn btn-sm btn-ghost"
                disabled={idx === 0 || Boolean(studio.busyMessage)}
                aria-label={i18n.t.studio.montageMoveUpAria}
                title={i18n.t.studio.montageMoveUpAria}
                onclick={() => studio.moveMontageSegment(idx, -1)}
              >
                <Icon name="chevron-up" size={13} />
              </button>
              <button
                type="button"
                class="btn btn-sm btn-ghost"
                disabled={idx === studio.clips.montageSegments.length - 1 || Boolean(studio.busyMessage)}
                aria-label={i18n.t.studio.montageMoveDownAria}
                title={i18n.t.studio.montageMoveDownAria}
                onclick={() => studio.moveMontageSegment(idx, 1)}
              >
                <Icon name="chevron-down" size={13} />
              </button>
              <button
                type="button"
                class="btn btn-sm btn-ghost preset-edit-btn"
                aria-label={i18n.t.studio.montageEditSceneAria}
                title={i18n.t.studio.montageEditSceneAria}
                disabled={Boolean(studio.busyMessage)}
                onclick={() => startEditScene(idx, seg)}
              >
                <Icon name="edit" size={12} />
              </button>
              <button
                type="button"
                class="btn btn-sm btn-ghost preset-delete-btn"
                aria-label={i18n.t.studio.montageRemoveAria}
                title={i18n.t.studio.montageRemoveAria}
                disabled={Boolean(studio.busyMessage)}
                onclick={() => studio.removeMontageSegment(idx)}
              >
                <Icon name="close" size={12} />
              </button>
            </div>
          {/if}
        </div>
      {/each}
    </div>
  {:else}
    <p class="deck-empty-hint">{i18n.t.studio.montageEmptyHint}</p>
  {/if}

  <div class="head-btn-row">
    <button
      type="button"
      class="btn btn-sm"
      disabled={studio.clips.montageSegments.length === 0 || Boolean(studio.busyMessage)}
      onclick={() => void studio.previewMontagePlayback()}
    >
      <Icon name="play" size={13} />
      <span>{i18n.t.studio.montagePreviewBtn}</span>
    </button>
    <button
      type="button"
      class="btn btn-amber btn-sm"
      disabled={studio.clips.montageSegments.length < 2 || !studio.project || Boolean(studio.busyMessage)}
      onclick={() => void studio.renderHighlightMontage()}
    >
      <Icon name="scissors" size={13} />
      <span>{i18n.t.studio.montageRenderBtn}</span>
    </button>
  </div>
</div>

<style>
  .montage-builder {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .presets-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
  }

  .presets-label {
    margin: 0;
  }

  .deck-empty-hint {
    margin: 0;
    font-size: 12.5px;
    color: var(--text-muted);
    line-height: 1.5;
  }

  .preset-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .preset-card {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 6px 8px;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    transition: border-color 140ms ease, background-color 140ms ease;
  }

  .preset-card:hover {
    border-color: var(--border-strong);
    background: var(--bg-elevated);
  }

  .preset-card.active {
    border-color: var(--accent);
    background: var(--accent-soft);
  }

  .preset-card.editing,
  .montage-scene-row.editing {
    flex-direction: column;
    align-items: stretch;
  }

  .preset-main {
    flex: 1 1 auto;
    min-width: 0;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 4px;
    padding: 4px 6px;
    border: none;
    background: transparent;
    color: var(--text);
    text-align: left;
  }

  .preset-top {
    display: inline-flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    font-size: 12.5px;
  }

  .preset-score {
    font-size: 10.5px;
    padding: 1px 6px;
  }

  .preset-time {
    font-size: 11px;
    color: var(--accent);
    font-weight: 600;
  }

  .preset-reason {
    font-size: 11.5px;
    color: var(--text-muted);
    overflow: hidden;
    display: -webkit-box;
    line-clamp: 1;
    -webkit-line-clamp: 1;
    -webkit-box-orient: vertical;
  }

  .preset-actions {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }

  .preset-delete-btn,
  .preset-edit-btn {
    min-width: 30px;
    padding: 4px 6px;
    color: var(--text-muted);
  }

  .preset-edit-btn:hover:not(:disabled) {
    color: var(--accent);
  }

  .preset-delete-btn:hover:not(:disabled) {
    color: var(--danger);
  }

  .inline-editor {
    width: 100%;
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 4px 2px;
  }

  .inline-editor-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px;
  }

  .inline-editor-row {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    gap: 8px;
  }

  .inline-field,
  .inline-field-sm {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }

  .inline-field-sm {
    width: 110px;
  }

  .inline-field .field-label,
  .inline-field-sm .field-label {
    margin: 0;
    font-size: 11px;
  }

  .inline-editor-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .inline-error {
    margin: 0;
    font-size: 11.5px;
    color: var(--danger);
    font-weight: 600;
  }

  .montage-toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
  }

  .montage-transition-group {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }

  .montage-transition-group .field-label {
    margin: 0;
  }

  .nowrap {
    white-space: nowrap;
  }

  .montage-summary-tags {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .montage-scene-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .montage-scene-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 8px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-inset);
  }

  .montage-scene-main {
    flex: 1 1 auto;
    min-width: 0;
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
    padding: 2px 4px;
    border: none;
    background: transparent;
    color: var(--text);
    text-align: left;
  }

  .montage-scene-note {
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .montage-scene-actions {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    flex-shrink: 0;
  }

  @media (max-width: 640px) {
    .preset-card {
      flex-direction: column;
      align-items: stretch;
    }
    .preset-actions {
      justify-content: flex-end;
    }
    .preset-delete-btn,
    .preset-edit-btn {
      min-width: 40px;
      min-height: 40px;
    }
    .inline-editor-grid {
      grid-template-columns: 1fr;
    }
  }
</style>
