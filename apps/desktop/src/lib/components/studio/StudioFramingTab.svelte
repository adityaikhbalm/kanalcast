<script lang="ts">
  import Icon from '../Icon.svelte';
  import { formatDuration } from '../../api';
  import { i18n } from '../../i18n/index.svelte';
  import type {
    AppConfig,
    FaceTrackKeyframe,
    ProjectImport,
    VerticalCropMode,
    VisionDownloadProgress,
    VisionStatus,
  } from '../../types';

  interface Props {
    project: ProjectImport | null;
    clipCropMode: VerticalCropMode;
    clipPanX: number;
    clipStart: number;
    clipEnd: number;
    autoTrackFace: boolean;
    trackKeyframes: FaceTrackKeyframe[];
    trackEngineUsed: string | null;
    trackingBusy: boolean;
    manualFocusCount: number;
    visionStatus: VisionStatus | null;
    visionSubjectMode: string;
    visionModelTier: string;
    activeVisionReady: boolean;
    activeVisionMissingMb: number;
    downloadingVision: boolean;
    visionProgress: VisionDownloadProgress | null;
    manageVisionModels: boolean;
    confirmDeleteVisionModel: string | null;
    deletingVisionModel: string | null;
    onCropChange: (mode: VerticalCropMode, offset: number, recordHistory?: boolean) => void;
    onPanStart?: () => void;
    onRangeChange: (start: number, end: number) => void;
    onScheduleRetrackPreview: () => void;
    onToggleAutoTrack: (enabled: boolean) => void;
    onResetManualFocus: () => void;
    onRunFaceTrackPreview: () => Promise<void> | void;
    onPersistVisionPatch: (patch: Partial<AppConfig>) => void;
    onDownloadVisionPack: () => Promise<void> | void;
    onDeleteVisionModel: (id: string) => Promise<void> | void;
  }

  let {
    project,
    clipCropMode,
    clipPanX,
    clipStart,
    clipEnd,
    autoTrackFace,
    trackKeyframes,
    trackEngineUsed,
    trackingBusy,
    manualFocusCount,
    visionStatus,
    visionSubjectMode,
    visionModelTier,
    activeVisionReady,
    activeVisionMissingMb,
    downloadingVision,
    visionProgress,
    manageVisionModels = $bindable(),
    confirmDeleteVisionModel,
    deletingVisionModel,
    onCropChange,
    onPanStart,
    onRangeChange,
    onScheduleRetrackPreview,
    onToggleAutoTrack,
    onResetManualFocus,
    onRunFaceTrackPreview,
    onPersistVisionPatch,
    onDownloadVisionPack,
    onDeleteVisionModel,
  }: Props = $props();
</script>

<div class="framing-tab-stack">
  <div class="framing-grid">
    <div class="framing-mode">
      <label class="field-label" for="crop-mode">{i18n.t.studio.verticalModeLabel}</label>
      <select
        id="crop-mode"
        class="select"
        value={clipCropMode}
        onchange={(e) =>
          onCropChange((e.currentTarget.value as VerticalCropMode) || 'pad_blur', clipPanX)}
      >
        <option value="pad_blur">{i18n.t.studio.modePadBlur}</option>
        <option value="pad_solid">{i18n.t.studio.modePadSolid}</option>
        <option value="crop">{i18n.t.studio.modeCrop}</option>
        <option value="split_top_face">{i18n.t.studio.modeSplitTopFace}</option>
        <option value="split_top_screen">{i18n.t.studio.modeSplitTopScreen}</option>
      </select>
    </div>

    <div class="framing-pan">
      <div class="pan-head">
        <label class="field-label" for="pan-x">{i18n.t.studio.panHorizontal}</label>
        <span class="mono pan-val">
          {autoTrackFace ? 'AUTO' : `${Math.round(clipPanX * 100)}%`}
        </span>
      </div>
      <div class="range-wrap">
        <input
          id="pan-x"
          class="studio-range"
          type="range"
          min="-1"
          max="1"
          step="0.05"
          disabled={clipCropMode !== 'crop' || autoTrackFace}
          value={clipPanX}
          onpointerdown={() => onPanStart?.()}
          onkeydown={() => onPanStart?.()}
          oninput={(e) => onCropChange(clipCropMode, parseFloat(e.currentTarget.value), false)}
        />
      </div>
    </div>

    <div class="range-inputs">
      <div>
        <label class="field-label nowrap" for="start-sec">
          {i18n.t.studio.inSeconds} · <span class="mono">{formatDuration(clipStart)}</span>
        </label>
        <input
          id="start-sec"
          class="input mono"
          type="number"
          min="0"
          max={Math.max(1, project?.probe?.duration_sec ?? 60)}
          step="0.5"
          value={clipStart}
          onchange={(e) => {
            const val = parseFloat(e.currentTarget.value);
            const maxDur = Math.max(1, project?.probe?.duration_sec ?? 60);
            if (Number.isFinite(val) && val >= 0) {
              const clampedStart = Math.min(val, Math.max(0, maxDur - 1));
              const nextEnd =
                clipEnd <= clampedStart + 1
                  ? Math.min(maxDur, clampedStart + 5)
                  : Math.min(maxDur, clipEnd);
              onRangeChange(clampedStart, nextEnd);
            }
          }}
        />
      </div>
      <div>
        <label class="field-label nowrap" for="end-sec">
          {i18n.t.studio.outSeconds} · <span class="mono">{formatDuration(clipEnd)}</span>
        </label>
        <input
          id="end-sec"
          class="input mono"
          type="number"
          min="1"
          max={Math.max(1, project?.probe?.duration_sec ?? 60)}
          step="0.5"
          value={clipEnd}
          onchange={(e) => {
            const val = parseFloat(e.currentTarget.value);
            const maxDur = Math.max(1, project?.probe?.duration_sec ?? 60);
            if (Number.isFinite(val) && val > clipStart + 0.5) {
              onRangeChange(clipStart, Math.min(maxDur, val));
            }
          }}
        />
      </div>
    </div>
  </div>

  <div class="track-bar {autoTrackFace ? 'active' : ''}">
    <div class="track-top-row">
      <div class="track-left">
        <label class="studio-check track-check">
          <input
            type="checkbox"
            checked={autoTrackFace}
            onchange={(e) => onToggleAutoTrack(e.currentTarget.checked)}
          />
          <Icon name="target" size={14} />
          <span><strong>{i18n.t.studio.autoTrackLabel}</strong></span>
        </label>
        <span class="track-hint">
          {autoTrackFace ? i18n.t.studio.autoTrackClickFocusHint : i18n.t.studio.autoTrackHint}
        </span>
      </div>
      <div class="track-right">
        <span class="tag {activeVisionReady ? 'tag-accent' : 'tag-amber'}">
          {activeVisionReady
            ? i18n.t.studio.visionReadyBadge
            : i18n.t.studio.visionFallbackBadge}
        </span>
        {#if trackEngineUsed}
          <span class="tag tag-neutral mono">
            {i18n.t.studio.visionEngineBadgePrefix} {trackEngineUsed}
          </span>
        {/if}
        {#if autoTrackFace}
          {#if manualFocusCount > 0}
            <button type="button" class="btn btn-sm" onclick={onResetManualFocus}>
              {i18n.t.studio.autoTrackResetManualBtn} ({manualFocusCount})
            </button>
          {/if}
          {#if trackKeyframes.length > 0}
            <span class="tag tag-accent mono">{trackKeyframes.length} kf</span>
          {/if}
          <button
            type="button"
            class="btn btn-sm"
            disabled={!project || trackingBusy}
            onclick={() => void onRunFaceTrackPreview()}
          >
            <Icon name="target" size={13} />
            <span>
              {trackingBusy
                ? i18n.t.studio.previewTrackingBtn
                : i18n.t.studio.previewTrackBtn}
            </span>
          </button>
        {/if}
      </div>
    </div>

    <div class="vision-select-grid">
      <div>
        <label class="field-label" for="studio-vision-subject">
          {i18n.t.studio.visionSubjectLabel}
        </label>
        <select
          id="studio-vision-subject"
          class="select"
          value={visionSubjectMode}
          onchange={(e) => {
            onPersistVisionPatch({ vision_subject_mode: e.currentTarget.value });
            onScheduleRetrackPreview();
          }}
        >
          <option value="auto">{i18n.t.studio.visionSubjectAuto}</option>
          <option value="human_animal">{i18n.t.studio.visionSubjectHumanAnimal}</option>
          <option value="anime_character">{i18n.t.studio.visionSubjectAnime}</option>
        </select>
      </div>
      <div>
        <label class="field-label" for="studio-vision-tier">
          {i18n.t.studio.visionTierLabel}
        </label>
        <select
          id="studio-vision-tier"
          class="select"
          value={visionModelTier}
          onchange={(e) => {
            onPersistVisionPatch({ vision_model_tier: e.currentTarget.value });
            onScheduleRetrackPreview();
          }}
        >
          <option value="light">{i18n.t.studio.visionTierLight}</option>
          <option value="medium">{i18n.t.studio.visionTierMedium}</option>
          <option value="heavy">{i18n.t.studio.visionTierHeavy}</option>
        </select>
      </div>
    </div>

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
    {:else}
      <div class="vision-pack-actions">
        {#if !activeVisionReady}
          <button
            type="button"
            class="btn btn-primary btn-sm"
            disabled={downloadingVision}
            onclick={() => void onDownloadVisionPack()}
          >
            {i18n.t.studio.visionDownloadPackBtn} (~{Math.max(1, Math.round(activeVisionMissingMb))} MB)
          </button>
        {/if}
        {#if (visionStatus?.models ?? []).some((m) => m.installed)}
          <button
            type="button"
            class="btn btn-sm btn-ghost"
            onclick={() => (manageVisionModels = !manageVisionModels)}
          >
            {i18n.t.studio.visionManageModelsToggle}
          </button>
        {/if}
      </div>
    {/if}

    {#if manageVisionModels && (visionStatus?.models ?? []).some((m) => m.installed)}
      <div class="installed-models">
        {#each (visionStatus?.models ?? []).filter((m) => m.installed) as vm}
          <div class="installed-row">
            <span class="mono">{vm.id} (~{vm.size_mb} MB)</span>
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
        {/each}
      </div>
    {/if}

    <div class="auto-track-guide">{i18n.t.studio.autoTrackStepGuide}</div>
  </div>
</div>

<style>
  .framing-tab-stack {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .framing-grid {
    display: grid;
    grid-template-columns: 1fr 1.15fr;
    gap: 12px;
    align-items: end;
  }

  .framing-mode {
    grid-column: 1 / -1;
  }

  .pan-head {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    gap: 6px;
    margin-bottom: 6px;
  }

  .pan-head .field-label {
    margin-bottom: 0;
    white-space: nowrap;
  }

  .pan-val {
    font-size: 12px;
    color: var(--text-muted);
  }

  .range-wrap {
    height: 40px;
    display: flex;
    align-items: center;
  }

  .studio-range {
    width: 100%;
    accent-color: var(--accent);
  }

  .range-inputs {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
  }

  .nowrap {
    white-space: nowrap;
  }

  .track-bar {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 10px 12px;
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    border: 1px solid var(--border);
  }

  .track-bar.active {
    border-color: var(--accent-border);
    background: var(--accent-soft);
  }

  .track-top-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 10px;
  }

  .track-left {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .track-check {
    min-height: 28px;
    color: var(--text);
  }

  .track-hint {
    font-size: 11.5px;
    color: var(--text-muted);
    padding-left: 27px;
  }

  .track-right {
    display: inline-flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }

  .vision-select-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px;
  }

  .dl-stage {
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .vision-pack-actions {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }

  .installed-models {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding-top: 6px;
    border-top: 1px dashed var(--border);
  }

  .installed-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    font-size: 12px;
  }

  .auto-track-guide {
    font-size: 11.5px;
    color: var(--text-secondary);
    padding-top: 6px;
    border-top: 1px dashed var(--border);
    line-height: 1.45;
  }

  @media (max-width: 640px) {
    .framing-grid,
    .vision-select-grid {
      grid-template-columns: 1fr;
    }
  }
</style>
