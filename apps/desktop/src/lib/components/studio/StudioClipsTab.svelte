<script lang="ts">
  import Icon from '../Icon.svelte';
  import { formatDuration } from '../../api';
  import { i18n } from '../../i18n/index.svelte';
  import type {
    ClipBuilderMode,
    ClipPreset,
    ClipResult,
    MontagePlan,
    MontageSegment,
    ProjectImport,
    StudioTarget,
  } from '../../types';

  interface Props {
    project: ProjectImport | null;
    clipBuilderMode: ClipBuilderMode;
    clipStart: number;
    clipEnd: number;
    selectedPresetId: string | null;
    busyAction: string | null;
    busyMessage: string | null;
    montagePlans: MontagePlan[];
    selectedMontageId: string | null;
    montageSegments: MontageSegment[];
    montageTransition: 'cut' | 'crossfade';
    montageTotalSec: number;
    renderedClip: ClipResult | null;
    renderedClips: ClipResult[];
    publishMediaOverrides: Partial<Record<StudioTarget, string>>;
    onRunAiAutoClip: (mode?: 'fresh' | 'variation') => Promise<void> | void;
    onCreateManualClip: () => void;
    onUpdatePreset: (
      id: string,
      patch: {
        label?: string;
        start_sec?: number;
        end_sec?: number;
        hook_banner_text?: string | null;
      },
    ) => void;
    onDeletePreset: (id: string) => void;
    onClearPresets: () => void;
    onRenderAllRecommended: () => Promise<void> | void;
    onSelectPreset: (c: ClipPreset, autoPlay: boolean) => Promise<void> | void;
    onRenderPreset: (c: ClipPreset) => Promise<void> | void;
    onRunAiMontages: (mode?: 'fresh' | 'variation') => Promise<void> | void;
    onCreateManualMontage: () => void;
    onUpdateMontagePlan: (id: string, patch: { label?: string; reason?: string }) => void;
    onDeleteMontagePlan: (id: string) => void;
    onClearMontages: () => void;
    onAddCurrentRangeToMontage: () => void;
    onSelectMontagePlan: (plan: MontagePlan) => void;
    onPreviewMontageSegment: (startSec: number, endSec: number) => void;
    onMoveMontageSegment: (idx: number, delta: number) => void;
    onUpdateMontageSegment: (idx: number, patch: Partial<MontageSegment>) => void;
    onRemoveMontageSegment: (idx: number) => void;
    onMontageTransitionChange: (transition: 'cut' | 'crossfade') => void;
    onPreviewMontagePlayback: () => Promise<void> | void;
    onRenderHighlightMontage: () => Promise<void> | void;
    onOpenRenderedFolder: (path: string) => Promise<void> | void;
    onOpenRenderedClipInPreview: (clip: ClipResult) => Promise<void> | void;
    onUseClipForShortPlatforms: (clip: ClipResult) => void;
  }

  let {
    project,
    clipBuilderMode = $bindable(),
    clipStart,
    clipEnd,
    selectedPresetId,
    busyAction,
    busyMessage,
    montagePlans,
    selectedMontageId,
    montageSegments,
    montageTransition = $bindable(),
    montageTotalSec,
    renderedClip,
    renderedClips,
    publishMediaOverrides,
    onRunAiAutoClip,
    onCreateManualClip,
    onUpdatePreset,
    onDeletePreset,
    onClearPresets,
    onRenderAllRecommended,
    onSelectPreset,
    onRenderPreset,
    onRunAiMontages,
    onCreateManualMontage,
    onUpdateMontagePlan,
    onDeleteMontagePlan,
    onClearMontages,
    onAddCurrentRangeToMontage,
    onSelectMontagePlan,
    onPreviewMontageSegment,
    onMoveMontageSegment,
    onUpdateMontageSegment,
    onRemoveMontageSegment,
    onMontageTransitionChange,
    onPreviewMontagePlayback,
    onRenderHighlightMontage,
    onOpenRenderedFolder,
    onOpenRenderedClipInPreview,
    onUseClipForShortPlatforms,
  }: Props = $props();

  let editingClipId = $state<string | null>(null);
  let clipDraftLabel = $state('');
  let clipDraftStart = $state(0);
  let clipDraftEnd = $state(30);
  let clipDraftHook = $state('');
  let clipRangeError = $state<string | null>(null);

  let editingPlanId = $state<string | null>(null);
  let planDraftLabel = $state('');
  let planDraftReason = $state('');

  let editingSceneIdx = $state<number | null>(null);
  let sceneDraftRole = $state('');
  let sceneDraftNote = $state('');
  let sceneDraftStart = $state(0);
  let sceneDraftEnd = $state(10);
  let sceneRangeError = $state<string | null>(null);

  $effect(() => {
    void project?.id;
    editingClipId = null;
    editingPlanId = null;
    editingSceneIdx = null;
    clipRangeError = null;
    sceneRangeError = null;
  });

  $effect(() => {
    if (editingSceneIdx !== null && editingSceneIdx >= montageSegments.length) {
      editingSceneIdx = null;
      sceneRangeError = null;
    }
  });

  function startEditClip(c: ClipPreset) {
    editingClipId = c.id;
    clipDraftLabel = c.label;
    clipDraftStart = c.start_sec;
    clipDraftEnd = c.end_sec;
    clipDraftHook = c.hook_banner_text ?? '';
    clipRangeError = null;
  }

  function saveEditClip(id: string) {
    if (
      !Number.isFinite(clipDraftStart) ||
      !Number.isFinite(clipDraftEnd) ||
      clipDraftStart < 0 ||
      clipDraftEnd <= clipDraftStart + 0.5
    ) {
      clipRangeError =
        i18n.locale === 'en'
          ? 'End time must be at least 0.5s after start time.'
          : 'Waktu akhir harus minimal 0.5 detik setelah waktu mulai.';
      return;
    }
    clipRangeError = null;
    onUpdatePreset(id, {
      label: clipDraftLabel,
      start_sec: clipDraftStart,
      end_sec: clipDraftEnd,
      hook_banner_text: clipDraftHook,
    });
    editingClipId = null;
  }

  function startEditPlan(plan: MontagePlan) {
    editingPlanId = plan.id;
    planDraftLabel = plan.label;
    planDraftReason = plan.reason;
  }

  function saveEditPlan(id: string) {
    onUpdateMontagePlan(id, {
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
      sceneRangeError =
        i18n.locale === 'en'
          ? 'End time must be at least 0.5s after start time.'
          : 'Waktu akhir harus minimal 0.5 detik setelah waktu mulai.';
      return;
    }
    sceneRangeError = null;
    onUpdateMontageSegment(idx, {
      role: sceneDraftRole.trim(),
      note: sceneDraftNote.trim(),
      start_sec: sceneDraftStart,
      end_sec: sceneDraftEnd,
    });
    editingSceneIdx = null;
  }
</script>

<div class="mode-switch" role="tablist" aria-label={i18n.t.studio.presetsHeading}>
  <button
    type="button"
    role="tab"
    aria-selected={clipBuilderMode === 'standalone'}
    class="mode-opt {clipBuilderMode === 'standalone' ? 'active' : ''}"
    onclick={() => (clipBuilderMode = 'standalone')}
  >
    {i18n.t.studio.clipModeStandalone}
  </button>
  <button
    type="button"
    role="tab"
    aria-selected={clipBuilderMode === 'montage'}
    class="mode-opt {clipBuilderMode === 'montage' ? 'active' : ''}"
    onclick={() => (clipBuilderMode = 'montage')}
  >
    {i18n.t.studio.clipModeMontage}
    {#if montageSegments.length > 0}
      <span class="tag tag-neutral mono">{montageSegments.length}</span>
    {/if}
  </button>
</div>

{#if clipBuilderMode === 'standalone'}
  <div class="presets embedded-section">
    <div class="presets-head">
      <span class="field-label presets-label">{i18n.t.studio.presetsHeading}</span>
      <div class="head-btn-row">
        {#if !project || project.recommended_clips.length === 0}
          <button
            type="button"
            class="btn btn-sm"
            onclick={() => void onRunAiAutoClip('fresh')}
            disabled={!project || Boolean(busyMessage)}
          >
            <Icon name="pulse" size={13} />
            <span>
              {busyAction === 'ai_clips'
                ? i18n.t.studio.aiAutoClippingBtn
                : i18n.t.studio.aiAutoClipBtn}
            </span>
          </button>
        {:else}
          <button
            type="button"
            class="btn btn-sm"
            onclick={() => void onRunAiAutoClip('variation')}
            disabled={Boolean(busyMessage)}
          >
            <Icon name="pulse" size={13} />
            <span>
              {busyAction === 'ai_clips_more'
                ? i18n.t.studio.aiClipsMoreBusyBtn
                : i18n.t.studio.aiClipsMoreBtn}
            </span>
          </button>
          <button
            type="button"
            class="btn btn-sm"
            onclick={() => void onRunAiAutoClip('fresh')}
            disabled={Boolean(busyMessage)}
          >
            <Icon name="refresh" size={13} />
            <span>
              {busyAction === 'ai_clips'
                ? i18n.t.studio.aiAutoClippingBtn
                : i18n.t.studio.aiClipsRegenerateBtn}
            </span>
          </button>
          <button
            type="button"
            class="btn btn-sm btn-ghost"
            onclick={onClearPresets}
            disabled={Boolean(busyMessage)}
          >
            <Icon name="close" size={12} />
            <span>{i18n.t.studio.aiClipsClearAllBtn}</span>
          </button>
          {#if project.recommended_clips.length > 1}
            <button
              type="button"
              class="btn btn-sm"
              onclick={() => void onRenderAllRecommended()}
              disabled={Boolean(busyMessage)}
            >
              <Icon name="scissors" size={13} />
              <span>{i18n.t.studio.renderAllClipsBtn} ({project.recommended_clips.length})</span>
            </button>
          {/if}
        {/if}
        <button
          type="button"
          class="btn btn-sm"
          onclick={onCreateManualClip}
          disabled={!project || clipEnd <= clipStart + 0.5 || Boolean(busyMessage)}
        >
          <Icon name="plus" size={13} />
          <span>{i18n.t.studio.createManualClipBtn}</span>
        </button>
      </div>
    </div>

    {#if project && project.recommended_clips.length > 0}
      <div class="preset-list">
        {#each project.recommended_clips as c (c.id)}
          {@const isPresetActive = selectedPresetId === c.id}
          <div class="preset-card {isPresetActive ? 'active' : ''} {editingClipId === c.id ? 'editing' : ''}">
            {#if editingClipId === c.id}
              <div class="inline-editor">
                <div class="inline-editor-grid">
                  <label class="inline-field">
                    <span class="field-label">{i18n.t.studio.clipEditTitleLabel}</span>
                    <input type="text" class="input" bind:value={clipDraftLabel} />
                  </label>
                  <label class="inline-field">
                    <span class="field-label">{i18n.t.studio.clipEditHookLabel}</span>
                    <input type="text" class="input" bind:value={clipDraftHook} />
                  </label>
                </div>
                <div class="inline-editor-row">
                  <label class="inline-field-sm">
                    <span class="field-label">{i18n.t.studio.montageSceneStartLabel}</span>
                    <input type="number" class="input mono" step="0.5" min="0" bind:value={clipDraftStart} />
                  </label>
                  <label class="inline-field-sm">
                    <span class="field-label">{i18n.t.studio.montageSceneEndLabel}</span>
                    <input type="number" class="input mono" step="0.5" min="1" bind:value={clipDraftEnd} />
                  </label>
                  <button
                    type="button"
                    class="btn btn-sm btn-ghost"
                    disabled={clipEnd <= clipStart + 0.5}
                    onclick={() => {
                      clipDraftStart = Math.round(clipStart * 10) / 10;
                      clipDraftEnd = Math.round(clipEnd * 10) / 10;
                    }}
                  >
                    {i18n.t.studio.clipEditUsePlayerRangeBtn}
                  </button>
                </div>
                {#if clipRangeError}
                  <p class="inline-error" role="alert">{clipRangeError}</p>
                {/if}
                <div class="inline-editor-actions">
                  <button type="button" class="btn btn-primary btn-sm" onclick={() => saveEditClip(c.id)}>
                    <Icon name="check" size={12} />
                    <span>{i18n.t.studio.clipEditSaveBtn}</span>
                  </button>
                  <button
                    type="button"
                    class="btn btn-sm btn-ghost"
                    onclick={() => {
                      editingClipId = null;
                      clipRangeError = null;
                    }}
                  >
                    {i18n.t.studio.clipEditCancelBtn}
                  </button>
                </div>
              </div>
            {:else}
              <button
                type="button"
                class="preset-main"
                onclick={() => void onSelectPreset(c, true)}
              >
                <div class="preset-top">
                  <Icon name="play" size={12} />
                  <strong>{c.label}</strong>
                  {#if c.score != null}
                    <span class="tag tag-accent mono preset-score">{c.score}/100</span>
                  {/if}
                </div>
                <div class="preset-sub">
                  <span class="mono preset-time">
                    {formatDuration(c.start_sec)} - {formatDuration(c.end_sec)}
                  </span>
                  {#if c.reason}
                    <span class="preset-reason">{c.reason}</span>
                  {/if}
                </div>
              </button>
              <div class="preset-actions">
                <button
                  type="button"
                  class="btn btn-sm preset-render-btn"
                  disabled={!project || Boolean(busyMessage)}
                  onclick={() => void onRenderPreset(c)}
                >
                  <Icon name="scissors" size={12} />
                  <span>{i18n.t.studio.renderThisClipBtn}</span>
                </button>
                <button
                  type="button"
                  class="btn btn-sm btn-ghost preset-edit-btn"
                  aria-label={i18n.t.studio.editClipAria}
                  title={i18n.t.studio.editClipAria}
                  disabled={Boolean(busyMessage)}
                  onclick={() => startEditClip(c)}
                >
                  <Icon name="edit" size={12} />
                </button>
                <button
                  type="button"
                  class="btn btn-sm btn-ghost preset-delete-btn"
                  aria-label={i18n.t.studio.deleteClipAria}
                  title={i18n.t.studio.deleteClipAria}
                  disabled={Boolean(busyMessage)}
                  onclick={() => onDeletePreset(c.id)}
                >
                  <Icon name="close" size={12} />
                </button>
              </div>
            {/if}
          </div>
        {/each}
      </div>
    {:else}
      <p class="deck-empty-hint">{i18n.t.studio.noRecommendedClipsEmpty}</p>
    {/if}
  </div>
{:else}
  <div class="montage-builder embedded-section">
    <div class="presets-head">
      <span class="field-label presets-label">{i18n.t.studio.montageHeading}</span>
      <div class="head-btn-row">
        {#if montagePlans.length === 0}
          <button
            type="button"
            class="btn btn-sm"
            onclick={() => void onRunAiMontages('fresh')}
            disabled={Boolean(busyMessage)}
          >
            <Icon name="pulse" size={13} />
            <span>
              {busyAction === 'ai_montage'
                ? i18n.t.studio.montageAiBusyBtn
                : i18n.t.studio.montageAiBtn}
            </span>
          </button>
          <button
            type="button"
            class="btn btn-sm"
            onclick={onCreateManualMontage}
            disabled={!project || Boolean(busyMessage)}
          >
            <Icon name="plus" size={13} />
            <span>{i18n.t.studio.montageNewPlanBtn}</span>
          </button>
          <button
            type="button"
            class="btn btn-sm"
            onclick={onAddCurrentRangeToMontage}
            disabled={clipEnd <= clipStart + 0.5 || Boolean(busyMessage)}
          >
            {i18n.t.studio.montageAddFromRangeBtn}
          </button>
          {#if montageSegments.length > 0}
            <button
              type="button"
              class="btn btn-sm btn-ghost"
              onclick={onClearMontages}
              disabled={Boolean(busyMessage)}
            >
              <Icon name="close" size={12} />
              <span>{i18n.t.studio.montageClearAllBtn}</span>
            </button>
          {/if}
        {:else}
          <button
            type="button"
            class="btn btn-sm"
            onclick={() => void onRunAiMontages('variation')}
            disabled={Boolean(busyMessage)}
          >
            <Icon name="pulse" size={13} />
            <span>
              {busyAction === 'ai_montage_more'
                ? i18n.t.studio.montageMoreBusyBtn
                : i18n.t.studio.montageMoreBtn}
            </span>
          </button>
          <button
            type="button"
            class="btn btn-sm"
            onclick={() => void onRunAiMontages('fresh')}
            disabled={Boolean(busyMessage)}
          >
            <Icon name="refresh" size={13} />
            <span>
              {busyAction === 'ai_montage'
                ? i18n.t.studio.montageAiBusyBtn
                : i18n.t.studio.montageRegenerateBtn}
            </span>
          </button>
          <button
            type="button"
            class="btn btn-sm"
            onclick={onCreateManualMontage}
            disabled={!project || Boolean(busyMessage)}
          >
            <Icon name="plus" size={13} />
            <span>{i18n.t.studio.montageNewPlanBtn}</span>
          </button>
          <button
            type="button"
            class="btn btn-sm btn-ghost"
            onclick={onClearMontages}
            disabled={Boolean(busyMessage)}
          >
            <Icon name="close" size={12} />
            <span>{i18n.t.studio.montageClearAllBtn}</span>
          </button>
          <button
            type="button"
            class="btn btn-sm"
            onclick={onAddCurrentRangeToMontage}
            disabled={clipEnd <= clipStart + 0.5 || Boolean(busyMessage)}
          >
            {i18n.t.studio.montageAddFromRangeBtn}
          </button>
        {/if}
      </div>
    </div>

    {#if montagePlans.length > 0}
      <div class="preset-list">
        {#each montagePlans as plan (plan.id)}
          {@const isPlanActive = selectedMontageId === plan.id}
          <div class="preset-card {isPlanActive ? 'active' : ''} {editingPlanId === plan.id ? 'editing' : ''}">
            {#if editingPlanId === plan.id}
              <div class="inline-editor">
                <div class="inline-editor-grid">
                  <label class="inline-field">
                    <span class="field-label">{i18n.t.studio.montageEditPlanTitleLabel}</span>
                    <input type="text" class="input" bind:value={planDraftLabel} />
                  </label>
                  <label class="inline-field">
                    <span class="field-label">{i18n.t.studio.montageEditPlanReasonLabel}</span>
                    <input type="text" class="input" bind:value={planDraftReason} />
                  </label>
                </div>
                <div class="inline-editor-actions">
                  <button type="button" class="btn btn-primary btn-sm" onclick={() => saveEditPlan(plan.id)}>
                    <Icon name="check" size={12} />
                    <span>{i18n.t.studio.clipEditSaveBtn}</span>
                  </button>
                  <button type="button" class="btn btn-sm btn-ghost" onclick={() => (editingPlanId = null)}>
                    {i18n.t.studio.clipEditCancelBtn}
                  </button>
                </div>
              </div>
            {:else}
              <button
                type="button"
                class="preset-main"
                onclick={() => onSelectMontagePlan(plan)}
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
                  disabled={Boolean(busyMessage)}
                  onclick={() => startEditPlan(plan)}
                >
                  <Icon name="edit" size={12} />
                </button>
                <button
                  type="button"
                  class="btn btn-sm btn-ghost preset-delete-btn"
                  aria-label={i18n.t.studio.montageDeletePlanAria}
                  title={i18n.t.studio.montageDeletePlanAria}
                  disabled={Boolean(busyMessage)}
                  onclick={() => onDeleteMontagePlan(plan.id)}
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
            class="stage-mode-btn {montageTransition === 'cut' ? 'active' : ''}"
            onclick={() => onMontageTransitionChange('cut')}
          >
            {i18n.t.studio.montageTransitionCut}
          </button>
          <button
            type="button"
            class="stage-mode-btn {montageTransition === 'crossfade' ? 'active' : ''}"
            onclick={() => onMontageTransitionChange('crossfade')}
          >
            {i18n.t.studio.montageTransitionCrossfade}
          </button>
        </div>
      </div>
      <div class="montage-summary-tags">
        <span class="tag {montageTotalSec <= 90 ? 'tag-accent' : 'tag-amber'} mono">
          {i18n.t.studio.montageTotalDuration}: {montageTotalSec.toFixed(1)}s
        </span>
      </div>
    </div>

    {#if montageSegments.length > 0}
      <div class="montage-scene-list">
        {#each montageSegments as seg, idx}
          <div class="montage-scene-row {editingSceneIdx === idx ? 'editing' : ''}">
            {#if editingSceneIdx === idx}
              <div class="inline-editor">
                <div class="inline-editor-grid">
                  <label class="inline-field">
                    <span class="field-label">{i18n.t.studio.montageSceneRoleLabel}</span>
                    <input type="text" class="input" bind:value={sceneDraftRole} />
                  </label>
                  <label class="inline-field">
                    <span class="field-label">{i18n.t.studio.montageSceneNoteLabel}</span>
                    <input type="text" class="input" bind:value={sceneDraftNote} />
                  </label>
                </div>
                <div class="inline-editor-row">
                  <label class="inline-field-sm">
                    <span class="field-label">{i18n.t.studio.montageSceneStartLabel}</span>
                    <input type="number" class="input mono" step="0.5" min="0" bind:value={sceneDraftStart} />
                  </label>
                  <label class="inline-field-sm">
                    <span class="field-label">{i18n.t.studio.montageSceneEndLabel}</span>
                    <input type="number" class="input mono" step="0.5" min="1" bind:value={sceneDraftEnd} />
                  </label>
                  <button
                    type="button"
                    class="btn btn-sm btn-ghost"
                    disabled={clipEnd <= clipStart + 0.5}
                    onclick={() => {
                      sceneDraftStart = Math.round(clipStart * 10) / 10;
                      sceneDraftEnd = Math.round(clipEnd * 10) / 10;
                    }}
                  >
                    {i18n.t.studio.clipEditUsePlayerRangeBtn}
                  </button>
                </div>
                {#if sceneRangeError}
                  <p class="inline-error" role="alert">{sceneRangeError}</p>
                {/if}
                <div class="inline-editor-actions">
                  <button type="button" class="btn btn-primary btn-sm" onclick={() => saveEditScene(idx)}>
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
                onclick={() => onPreviewMontageSegment(seg.start_sec, seg.end_sec)}
              >
                <span class="tag tag-accent mono">#{idx + 1} · {seg.role || i18n.t.studio.montageCustomRole}</span>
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
                  disabled={idx === 0}
                  aria-label={i18n.t.studio.montageMoveUpAria}
                  onclick={() => onMoveMontageSegment(idx, -1)}
                >
                  ^
                </button>
                <button
                  type="button"
                  class="btn btn-sm btn-ghost"
                  disabled={idx === montageSegments.length - 1}
                  aria-label={i18n.t.studio.montageMoveDownAria}
                  onclick={() => onMoveMontageSegment(idx, 1)}
                >
                  v
                </button>
                <button
                  type="button"
                  class="btn btn-sm btn-ghost preset-edit-btn"
                  aria-label={i18n.t.studio.montageEditSceneAria}
                  title={i18n.t.studio.montageEditSceneAria}
                  onclick={() => startEditScene(idx, seg)}
                >
                  <Icon name="edit" size={12} />
                </button>
                <button
                  type="button"
                  class="btn btn-sm btn-ghost"
                  aria-label={i18n.t.studio.montageRemoveAria}
                  onclick={() => onRemoveMontageSegment(idx)}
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
        disabled={montageSegments.length === 0 || Boolean(busyMessage)}
        onclick={() => void onPreviewMontagePlayback()}
      >
        <Icon name="play" size={13} />
        <span>{i18n.t.studio.montagePreviewBtn}</span>
      </button>
      <button
        type="button"
        class="btn btn-amber btn-sm"
        disabled={montageSegments.length < 2 || !project || Boolean(busyMessage)}
        onclick={() => void onRenderHighlightMontage()}
      >
        <Icon name="scissors" size={13} />
        <span>{i18n.t.studio.montageRenderBtn}</span>
      </button>
    </div>
  </div>
{/if}

<div class="clip-bin">
  <div class="presets-head">
    <span class="field-label presets-label">
      {i18n.t.studio.clipBinHeading} ({renderedClips.length})
    </span>
    {#if renderedClip}
      <button
        type="button"
        class="btn btn-sm"
        onclick={() => renderedClip && void onOpenRenderedFolder(renderedClip.output_path)}
      >
        <Icon name="folder" size={13} />
        <span>{i18n.t.studio.openExportFolderBtn}</span>
      </button>
    {/if}
  </div>

  {#if renderedClips.length > 0}
    <div class="bin-list">
      {#each renderedClips as clip (clip.output_path)}
        {@const isActive = renderedClip?.output_path === clip.output_path}
        {@const shortName = clip.output_path.split(/[\\/]/).pop() ?? clip.output_path}
        {@const isAssignedShort =
          publishMediaOverrides.youtube_shorts === clip.output_path ||
          publishMediaOverrides.instagram === clip.output_path ||
          publishMediaOverrides.tiktok === clip.output_path}
        <div class="bin-card {isActive ? 'active' : ''}">
          <button
            type="button"
            class="bin-main"
            onclick={() => void onOpenRenderedClipInPreview(clip)}
          >
            <div class="bin-name-row">
              <Icon name="play" size={12} />
              <span class="bin-name mono">{shortName}</span>
            </div>
            <div class="bin-meta mono">
              <span>{clip.width}x{clip.height} · {clip.duration_sec.toFixed(1)}s</span>
              {#if clip.face_tracked}
                <span class="tag tag-accent">Auto-Track</span>
              {/if}
              {#if clip.karaoke_burned}
                <span class="tag tag-neutral">Karaoke</span>
              {/if}
            </div>
          </button>
          <button
            type="button"
            class="btn btn-sm {isAssignedShort ? 'btn-primary' : ''}"
            onclick={() => onUseClipForShortPlatforms(clip)}
          >
            <Icon name="send" size={12} />
            <span>{i18n.t.studio.useForPublishShortBtn}</span>
          </button>
        </div>
      {/each}
    </div>
  {:else}
    <p class="deck-empty-hint">{i18n.t.studio.noRenderedClipsEmpty}</p>
  {/if}
</div>

<style>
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
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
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

  .presets {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .embedded-section {
    margin-top: 0;
    padding-top: 0;
    border-top: none;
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

  .head-btn-row {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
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

  .preset-sub {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    width: 100%;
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

  .preset-render-btn {
    flex-shrink: 0;
  }

  .preset-actions {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }

  .preset-delete-btn {
    min-width: 30px;
    padding: 4px 6px;
    color: var(--text-muted);
  }

  .preset-edit-btn {
    min-width: 30px;
    padding: 4px 6px;
    color: var(--text-muted);
  }

  .preset-edit-btn:hover:not(:disabled) {
    color: var(--accent);
  }

  .preset-delete-btn:hover:not(:disabled) {
    color: var(--danger, #e11d48);
  }

  .preset-card.editing,
  .montage-scene-row.editing {
    flex-direction: column;
    align-items: stretch;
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

  .montage-builder {
    display: flex;
    flex-direction: column;
    gap: 10px;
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

  .stage-mode-switch {
    display: inline-flex;
    padding: 3px;
    gap: 4px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border);
    background: var(--bg-inset);
  }

  .stage-mode-btn {
    min-height: 32px;
    padding: 4px 10px;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    font-size: 12px;
    font-weight: 600;
    transition: background-color 140ms ease, color 140ms ease;
  }

  .stage-mode-btn:hover {
    color: var(--text);
  }

  .stage-mode-btn.active {
    background: var(--accent);
    color: var(--accent-ink);
    font-weight: 700;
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

  .clip-bin {
    margin-top: 6px;
    padding-top: 12px;
    border-top: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .bin-list {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
    gap: 8px;
  }

  .bin-card {
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    gap: 8px;
    padding: 8px 10px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border);
    background: var(--bg-inset);
    transition: border-color 140ms ease, background-color 140ms ease;
  }

  .bin-card:hover {
    border-color: var(--border-strong);
  }

  .bin-card.active {
    border-color: var(--accent);
    background: var(--accent-soft);
  }

  .bin-main {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 5px;
    padding: 0;
    border: none;
    background: transparent;
    text-align: left;
    color: var(--text);
    min-width: 0;
    width: 100%;
  }

  .bin-name-row {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    max-width: 100%;
    color: var(--text);
  }

  .bin-name {
    font-size: 11.5px;
    font-weight: 700;
    color: var(--text);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 100%;
  }

  .bin-meta {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 5px;
    font-size: 10.5px;
    color: var(--text-muted);
  }

  .inline-error {
    margin: 0;
    font-size: 11.5px;
    color: var(--danger);
    font-weight: 600;
  }

  @media (max-width: 640px) {
    .stage-mode-btn {
      min-height: 44px;
    }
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
