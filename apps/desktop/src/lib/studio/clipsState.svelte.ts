import { formatDuration } from '../api';
import {
  createStudioHistory,
  pushStudioHistory,
  redoStudioHistory,
  undoStudioHistory,
  type StudioEditSnapshot,
  type StudioHistoryStack,
} from '../studioHistory';
import {
  applyPresetToFramingState,
  createManualClipPreset,
  createManualMontagePlan,
  mutateMontageSegments,
  removeClipPreset,
  removeMontagePlan,
  syncMontagePlanSegments,
  updateClipPreset,
  updateMontagePlanMeta,
} from '../studioReducer';
import {
  DEFAULT_CLIPS_PERSISTED_STATE,
  type StudioClipsPersistedFields,
} from '../studioSnapshot';
import type {
  ClipPreset,
  ClipResult,
  ExcludedMontageHint,
  ExcludedRange,
  FaceTrackKeyframe,
  MontagePlan,
  MontageSegment,
  VerticalCropMode,
  VisionDownloadProgress,
  VisionStatus,
} from '../types';
import { computeMontageDurationSec, requiredVisionModelsFor } from '../studioWorkspace';
import type { StudioProState } from './proState.svelte';

/**
 * Component-scoped Svelte 5 runes slice owning clip range, vertical framing,
 * face-track/vision state, montage builder state, rendered clip bin, and undo/redo history.
 */
export class StudioClipsState {
  clipStart = $state<number>(DEFAULT_CLIPS_PERSISTED_STATE.clipStart);
  clipEnd = $state<number>(DEFAULT_CLIPS_PERSISTED_STATE.clipEnd);
  clipCropMode = $state<VerticalCropMode>(DEFAULT_CLIPS_PERSISTED_STATE.clipCropMode);
  clipPanX = $state<number>(DEFAULT_CLIPS_PERSISTED_STATE.clipPanX);
  autoTrackFace = $state<boolean>(DEFAULT_CLIPS_PERSISTED_STATE.autoTrackFace);
  trackEngineUsed = $state<string | null>(null);
  trackingBusy = $state<boolean>(false);
  manualFocusCount = $state<number>(0);

  clipBuilderMode = $state<'standalone' | 'montage'>('standalone');
  selectedPresetId = $state<string | null>(null);
  selectedMontageId = $state<string | null>(null);
  montageTransition = $state<'cut' | 'crossfade'>('cut');
  // Monotonic counter incremented whenever montageSegments are mutated/reordered/undone
  // so inline scene editors reset stale drafts deterministically.
  montageRevision = $state<number>(0);

  visionSubjectMode = $state<string>('auto');
  visionModelTier = $state<string>('light');
  downloadingVision = $state<boolean>(false);

  trackKeyframes = $state.raw<FaceTrackKeyframe[]>([]);
  visionStatus = $state.raw<VisionStatus | null>(null);
  visionProgress = $state.raw<VisionDownloadProgress | null>(null);
  montagePlans = $state.raw<MontagePlan[]>([]);
  montageSegments = $state.raw<MontageSegment[]>([]);
  dismissedClipRanges = $state.raw<ExcludedRange[]>([]);
  dismissedMontages = $state.raw<ExcludedMontageHint[]>([]);
  renderedClip = $state.raw<ClipResult | null>(null);
  renderedClips = $state.raw<ClipResult[]>([]);
  historyStack = $state.raw<StudioHistoryStack>(createStudioHistory());

  clipRangeVersion = 0;

  readonly canUndo = $derived(this.historyStack.past.length > 0);
  readonly canRedo = $derived(this.historyStack.future.length > 0);
  readonly montageTotalSec = $derived(
    computeMontageDurationSec(this.montageSegments, this.montageTransition),
  );
  readonly requiredVisionIds = $derived(
    requiredVisionModelsFor(this.visionSubjectMode, this.visionModelTier),
  );
  readonly activeVisionMissingMb = $derived.by(() => {
    const models = this.visionStatus?.models ?? [];
    return this.requiredVisionIds.reduce((sum, id) => {
      const m = models.find((item) => item.id === id);
      return sum + (m && !m.installed ? m.size_mb : 0);
    }, 0);
  });

  captureSnapshot(recommendedClips: ClipPreset[]): StudioEditSnapshot {
    return {
      clipStart: this.clipStart,
      clipEnd: this.clipEnd,
      clipCropMode: this.clipCropMode,
      clipPanX: this.clipPanX,
      selectedPresetId: this.selectedPresetId,
      recommendedClips: recommendedClips.map((c) => ({ ...c })),
      montagePlans: this.montagePlans.map((p) => ({
        ...p,
        segments: p.segments.map((s) => ({ ...s })),
      })),
      selectedMontageId: this.selectedMontageId,
      montageSegments: this.montageSegments.map((s) => ({ ...s })),
      montageTransition: this.montageTransition,
    };
  }

  recordHistoryBeforeEdit(recommendedClips: ClipPreset[]) {
    this.historyStack = pushStudioHistory(
      this.historyStack,
      this.captureSnapshot(recommendedClips),
    );
  }

  applyEditSnapshot(
    snap: StudioEditSnapshot,
    setRecommendedClips: (next: ClipPreset[]) => void,
  ) {
    this.clipStart = snap.clipStart;
    this.clipEnd = snap.clipEnd;
    this.clipCropMode = snap.clipCropMode;
    this.clipPanX = snap.clipPanX;
    this.selectedPresetId = snap.selectedPresetId ?? null;
    setRecommendedClips(snap.recommendedClips.map((c) => ({ ...c })));
    this.montagePlans = (snap.montagePlans ?? []).map((p) => ({
      ...p,
      segments: p.segments.map((s) => ({ ...s })),
    }));
    this.selectedMontageId = snap.selectedMontageId ?? null;
    this.montageSegments = snap.montageSegments.map((s) => ({ ...s }));
    this.montageTransition = snap.montageTransition ?? 'cut';
    this.trackKeyframes = [];
    this.manualFocusCount = 0;
    this.montageRevision += 1;
    this.clipRangeVersion += 1;
  }

  undo(
    recommendedClips: ClipPreset[],
    setRecommendedClips: (next: ClipPreset[]) => void,
  ): boolean {
    const res = undoStudioHistory(this.historyStack, this.captureSnapshot(recommendedClips));
    if (!res.restored) return false;
    this.historyStack = res.stack;
    this.applyEditSnapshot(res.restored, setRecommendedClips);
    return true;
  }

  redo(
    recommendedClips: ClipPreset[],
    setRecommendedClips: (next: ClipPreset[]) => void,
  ): boolean {
    const res = redoStudioHistory(this.historyStack, this.captureSnapshot(recommendedClips));
    if (!res.restored) return false;
    this.historyStack = res.stack;
    this.applyEditSnapshot(res.restored, setRecommendedClips);
    return true;
  }

  applyPreset(preset: ClipPreset, maxDur: number, pro: StudioProState) {
    const nextFraming = applyPresetToFramingState(
      {
        selectedPresetId: this.selectedPresetId,
        clipStart: this.clipStart,
        clipEnd: this.clipEnd,
        clipCropMode: this.clipCropMode,
        clipPanX: this.clipPanX,
        autoTrackFace: this.autoTrackFace,
        burnSubtitles: pro.burnSubtitles,
        karaokeSubtitles: pro.karaokeSubtitles,
        subtitleStyle: pro.subtitleStyle,
        hookBannerText: pro.hookBannerText,
      },
      preset,
      maxDur,
    );
    this.selectedPresetId = nextFraming.selectedPresetId;
    this.clipStart = nextFraming.clipStart;
    this.clipEnd = nextFraming.clipEnd;
    this.clipPanX = nextFraming.clipPanX;
    pro.burnSubtitles = nextFraming.burnSubtitles;
    this.autoTrackFace = nextFraming.autoTrackFace;
    this.clipCropMode = nextFraming.clipCropMode;
    pro.karaokeSubtitles = nextFraming.karaokeSubtitles;
    pro.subtitleStyle = nextFraming.subtitleStyle;
    pro.hookBannerText = nextFraming.hookBannerText;
    this.trackKeyframes = [];
    this.manualFocusCount = 0;
    this.clipRangeVersion += 1;
  }

  selectMontagePlan(plan: MontagePlan) {
    this.selectedMontageId = plan.id;
    this.montageSegments = plan.segments.map((s) => ({ ...s }));
    this.montageTransition = plan.transition === 'crossfade' ? 'crossfade' : 'cut';
    this.montageRevision += 1;
    if (plan.segments.length > 0) {
      this.clipStart = plan.segments[0].start_sec;
      this.clipEnd = plan.segments[0].end_sec;
      this.clipRangeVersion += 1;
    }
  }

  addCurrentRangeToMontage(
    recommendedClips: ClipPreset[],
    customRolePrefix: string,
    newPlanPrefix: string,
  ) {
    if (this.clipEnd <= this.clipStart + 0.5) return;
    this.recordHistoryBeforeEdit(recommendedClips);
    const nextSeg: MontageSegment = {
      start_sec: Math.round(this.clipStart * 10) / 10,
      end_sec: Math.round(this.clipEnd * 10) / 10,
      role: `${customRolePrefix} ${this.montageSegments.length + 1}`,
      note: `${formatDuration(this.clipStart)} - ${formatDuration(this.clipEnd)}`,
    };
    const nextSegs = mutateMontageSegments(this.montageSegments, {
      type: 'add',
      segment: nextSeg,
    });
    this.montageSegments = nextSegs;
    this.montageRevision += 1;
    if (!this.selectedMontageId || !this.montagePlans.some((p) => p.id === this.selectedMontageId)) {
      const res = createManualMontagePlan(
        this.montagePlans,
        `${newPlanPrefix} ${this.montagePlans.length + 1}`,
        nextSegs,
        this.montageTransition,
      );
      this.montagePlans = res.plans;
      this.selectedMontageId = res.created.id;
    } else {
      this.montagePlans = syncMontagePlanSegments(
        this.montagePlans,
        this.selectedMontageId,
        nextSegs,
        this.montageTransition,
      );
    }
  }

  moveMontageSegment(recommendedClips: ClipPreset[], index: number, delta: number) {
    this.recordHistoryBeforeEdit(recommendedClips);
    const nextSegs = mutateMontageSegments(
      this.montageSegments,
      delta < 0 ? { type: 'moveUp', index } : { type: 'moveDown', index },
    );
    this.montageSegments = nextSegs;
    this.montageRevision += 1;
    this.montagePlans = syncMontagePlanSegments(
      this.montagePlans,
      this.selectedMontageId,
      nextSegs,
      this.montageTransition,
    );
  }

  removeMontageSegment(recommendedClips: ClipPreset[], index: number) {
    this.recordHistoryBeforeEdit(recommendedClips);
    const nextSegs = mutateMontageSegments(this.montageSegments, { type: 'remove', index });
    this.montageSegments = nextSegs;
    this.montageRevision += 1;
    this.montagePlans = syncMontagePlanSegments(
      this.montagePlans,
      this.selectedMontageId,
      nextSegs,
      this.montageTransition,
    );
  }

  updateMontageSegment(
    recommendedClips: ClipPreset[],
    index: number,
    patch: Partial<MontageSegment>,
  ) {
    this.recordHistoryBeforeEdit(recommendedClips);
    const nextSegs = mutateMontageSegments(this.montageSegments, {
      type: 'update',
      index,
      patch,
    });
    this.montageSegments = nextSegs;
    this.montageRevision += 1;
    this.montagePlans = syncMontagePlanSegments(
      this.montagePlans,
      this.selectedMontageId,
      nextSegs,
      this.montageTransition,
    );
  }

  setMontageTransition(recommendedClips: ClipPreset[], nextTransition: 'cut' | 'crossfade') {
    this.recordHistoryBeforeEdit(recommendedClips);
    this.montageTransition = nextTransition;
    this.montagePlans = syncMontagePlanSegments(
      this.montagePlans,
      this.selectedMontageId,
      this.montageSegments,
      nextTransition,
    );
  }

  createManualMontage(
    recommendedClips: ClipPreset[],
    customRolePrefix: string,
    newPlanPrefix: string,
  ): MontagePlan {
    this.recordHistoryBeforeEdit(recommendedClips);
    const initialSegs: MontageSegment[] =
      this.clipEnd > this.clipStart + 0.5
        ? [
            {
              start_sec: Math.round(this.clipStart * 10) / 10,
              end_sec: Math.round(this.clipEnd * 10) / 10,
              role: `${customRolePrefix} 1`,
              note: `${formatDuration(this.clipStart)} - ${formatDuration(this.clipEnd)}`,
            },
          ]
        : [];
    const label = `${newPlanPrefix} ${this.montagePlans.length + 1}`;
    const res = createManualMontagePlan(
      this.montagePlans,
      label,
      initialSegs,
      this.montageTransition,
    );
    this.montagePlans = res.plans;
    this.selectMontagePlan(res.created);
    return res.created;
  }

  updateMontagePlan(
    recommendedClips: ClipPreset[],
    id: string,
    patch: { label?: string; reason?: string; transition?: 'cut' | 'crossfade' },
  ) {
    this.recordHistoryBeforeEdit(recommendedClips);
    this.montagePlans = updateMontagePlanMeta(this.montagePlans, id, patch);
  }

  deleteMontagePlan(recommendedClips: ClipPreset[], id: string) {
    const res = removeMontagePlan(this.montagePlans, id, this.selectedMontageId);
    if (!res.removed) return;
    this.recordHistoryBeforeEdit(recommendedClips);
    this.dismissedMontages = [
      ...this.dismissedMontages,
      {
        label: res.removed.label,
        segments: res.removed.segments.map((s) => ({
          start_sec: s.start_sec,
          end_sec: s.end_sec,
          label: s.role,
        })),
      },
    ];
    this.montagePlans = res.plans;
    if (this.selectedMontageId === id) {
      if (res.nextSelected) {
        this.selectMontagePlan(res.nextSelected);
      } else {
        this.selectedMontageId = null;
        this.montageSegments = [];
        this.montageRevision += 1;
      }
    }
  }

  clearAllMontagePlans(recommendedClips: ClipPreset[]) {
    this.recordHistoryBeforeEdit(recommendedClips);
    this.dismissedMontages = [];
    this.montagePlans = [];
    this.selectedMontageId = null;
    this.montageSegments = [];
    this.montageRevision += 1;
  }

  createManualClip(
    recommendedClips: ClipPreset[],
    maxDur: number,
    defaultPrefix: string,
    pro: StudioProState,
  ): { clips: ClipPreset[]; created: ClipPreset } | null {
    const defaultLabel = `${defaultPrefix} ${recommendedClips.length + 1}`;
    const res = createManualClipPreset(
      recommendedClips,
      this.clipStart,
      this.clipEnd,
      maxDur,
      defaultLabel,
    );
    if (!res.created) return null;
    this.recordHistoryBeforeEdit(recommendedClips);
    this.applyPreset(res.created, maxDur, pro);
    return { clips: res.clips, created: res.created };
  }

  updateClip(
    recommendedClips: ClipPreset[],
    id: string,
    patch: {
      label?: string;
      start_sec?: number;
      end_sec?: number;
      hook_banner_text?: string | null;
      reason?: string;
    },
    maxDur: number,
    pro: StudioProState,
  ): ClipPreset[] | null {
    const res = updateClipPreset(recommendedClips, id, patch, maxDur);
    if (!res.updated) return null;
    this.recordHistoryBeforeEdit(recommendedClips);
    if (this.selectedPresetId === id) {
      this.applyPreset(res.updated, maxDur, pro);
    }
    return res.clips;
  }

  deleteClip(
    recommendedClips: ClipPreset[],
    id: string,
    maxDur: number,
    pro: StudioProState,
  ): ClipPreset[] | null {
    const res = removeClipPreset(recommendedClips, id, this.selectedPresetId);
    if (!res.removed) return null;
    this.recordHistoryBeforeEdit(recommendedClips);
    this.dismissedClipRanges = [
      ...this.dismissedClipRanges,
      {
        start_sec: res.removed.start_sec,
        end_sec: res.removed.end_sec,
        label: res.removed.label,
      },
    ];
    if (this.selectedPresetId === id) {
      if (res.nextSelected) {
        this.applyPreset(res.nextSelected, maxDur, pro);
      } else {
        this.selectedPresetId = null;
      }
    }
    return res.clips;
  }

  clearAllClips(recommendedClips: ClipPreset[]) {
    this.recordHistoryBeforeEdit(recommendedClips);
    this.dismissedClipRanges = [];
    this.selectedPresetId = null;
  }

  registerRenderedClip(res: ClipResult) {
    this.renderedClip = res;
    this.renderedClips = [
      res,
      ...this.renderedClips.filter((c) => c.output_path !== res.output_path),
    ];
  }

  toPersistedFields(): StudioClipsPersistedFields {
    return {
      renderedClips: this.renderedClips,
      activeClipPath: this.renderedClip?.output_path ?? null,
      selectedPresetId: this.selectedPresetId,
      clipBuilderMode: this.clipBuilderMode,
      montagePlans: this.montagePlans,
      selectedMontageId: this.selectedMontageId,
      montageSegments: this.montageSegments,
      montageTransition: this.montageTransition,
      clipStart: this.clipStart,
      clipEnd: this.clipEnd,
      clipCropMode: this.clipCropMode,
      clipPanX: this.clipPanX,
      autoTrackFace: this.autoTrackFace,
      trackKeyframes: this.trackKeyframes,
      manualFocusCount: this.manualFocusCount,
    };
  }

  hydrate(fields: StudioClipsPersistedFields) {
    this.renderedClips = fields.renderedClips;
    this.renderedClip =
      fields.renderedClips.find((c) => c.output_path === fields.activeClipPath) ??
      fields.renderedClips[0] ??
      null;
    this.selectedPresetId = fields.selectedPresetId;
    this.clipBuilderMode = fields.clipBuilderMode;
    this.montagePlans = fields.montagePlans;
    this.selectedMontageId = fields.selectedMontageId;
    this.montageSegments = fields.montageSegments;
    this.montageTransition = fields.montageTransition;
    this.montageRevision += 1;
    this.clipStart = fields.clipStart;
    this.clipEnd = fields.clipEnd;
    this.clipCropMode = fields.clipCropMode;
    this.clipPanX = fields.clipPanX;
    this.autoTrackFace = fields.autoTrackFace;
    this.trackKeyframes = fields.trackKeyframes;
    this.trackEngineUsed = null;
    this.manualFocusCount = fields.manualFocusCount;
    this.dismissedClipRanges = [];
    this.dismissedMontages = [];
    this.historyStack = createStudioHistory();
    this.clipRangeVersion += 1;
  }

  reset() {
    this.hydrate(DEFAULT_CLIPS_PERSISTED_STATE);
    this.trackingBusy = false;
    this.downloadingVision = false;
    this.visionProgress = null;
  }

  clearHeavyRefs() {
    this.trackKeyframes = [];
    this.visionStatus = null;
    this.visionProgress = null;
    this.montagePlans = [];
    this.montageSegments = [];
    this.dismissedClipRanges = [];
    this.dismissedMontages = [];
    this.renderedClip = null;
    this.renderedClips = [];
    this.historyStack = createStudioHistory();
  }
}
