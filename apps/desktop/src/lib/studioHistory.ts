import type { ClipPreset, MontagePlan, MontageSegment, VerticalCropMode } from './types';

export interface StudioEditSnapshot {
  clipStart: number;
  clipEnd: number;
  clipPanX: number;
  clipCropMode: VerticalCropMode;
  montageSegments: MontageSegment[];
  recommendedClips: ClipPreset[];
  montagePlans?: MontagePlan[];
  selectedMontageId?: string | null;
  selectedPresetId?: string | null;
  montageTransition?: 'cut' | 'crossfade';
}

export interface StudioHistoryStack {
  past: StudioEditSnapshot[];
  future: StudioEditSnapshot[];
  maxEntries: number;
}

export const DEFAULT_HISTORY_MAX = 25;
const MAX_FUTURE_ENTRIES = 15;

export function createStudioHistory(maxEntries = DEFAULT_HISTORY_MAX): StudioHistoryStack {
  return {
    past: [],
    future: [],
    maxEntries: Math.max(2, maxEntries),
  };
}

export function cloneStudioSnapshot(snap: StudioEditSnapshot): StudioEditSnapshot {
  return {
    clipStart: snap.clipStart,
    clipEnd: snap.clipEnd,
    clipPanX: snap.clipPanX,
    clipCropMode: snap.clipCropMode,
    montageSegments: snap.montageSegments.map((s) => ({ ...s })),
    recommendedClips: snap.recommendedClips.map((c) => ({ ...c })),
    montagePlans: (snap.montagePlans ?? []).map((p) => ({
      ...p,
      segments: p.segments.map((s) => ({ ...s })),
    })),
    selectedMontageId: snap.selectedMontageId ?? null,
    selectedPresetId: snap.selectedPresetId ?? null,
    montageTransition: snap.montageTransition ?? 'cut',
  };
}

function segmentsEqual(a: MontageSegment[], b: MontageSegment[]): boolean {
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) {
    const x = a[i];
    const y = b[i];
    if (
      Math.abs(x.start_sec - y.start_sec) > 0.001 ||
      Math.abs(x.end_sec - y.end_sec) > 0.001 ||
      (x.role ?? '') !== (y.role ?? '') ||
      (x.note ?? '') !== (y.note ?? '')
    ) {
      return false;
    }
  }
  return true;
}

function clipsEqual(a: ClipPreset[], b: ClipPreset[]): boolean {
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) {
    const x = a[i];
    const y = b[i];
    if (
      x.id !== y.id ||
      x.label !== y.label ||
      Math.abs(x.start_sec - y.start_sec) > 0.001 ||
      Math.abs(x.end_sec - y.end_sec) > 0.001 ||
      x.crop_mode !== y.crop_mode ||
      Math.abs((x.crop_x_offset ?? 0) - (y.crop_x_offset ?? 0)) > 0.001 ||
      Boolean(x.auto_track_face) !== Boolean(y.auto_track_face) ||
      Boolean(x.burn_subtitles) !== Boolean(y.burn_subtitles) ||
      (x.custom_track_keyframes?.length ?? 0) !== (y.custom_track_keyframes?.length ?? 0)
    ) {
      return false;
    }
  }
  return true;
}

function plansEqual(a: MontagePlan[], b: MontagePlan[]): boolean {
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) {
    if (
      a[i].id !== b[i].id ||
      a[i].label !== b[i].label ||
      !segmentsEqual(a[i].segments, b[i].segments)
    ) {
      return false;
    }
  }
  return true;
}

function snapshotsEqual(a: StudioEditSnapshot, b: StudioEditSnapshot): boolean {
  const aPlans = a.montagePlans ?? [];
  const bPlans = b.montagePlans ?? [];
  if (
    Math.abs(a.clipStart - b.clipStart) > 0.001 ||
    Math.abs(a.clipEnd - b.clipEnd) > 0.001 ||
    Math.abs(a.clipPanX - b.clipPanX) > 0.001 ||
    a.clipCropMode !== b.clipCropMode ||
    a.montageSegments.length !== b.montageSegments.length ||
    a.recommendedClips.length !== b.recommendedClips.length ||
    aPlans.length !== bPlans.length ||
    (a.selectedMontageId ?? null) !== (b.selectedMontageId ?? null) ||
    (a.selectedPresetId ?? null) !== (b.selectedPresetId ?? null) ||
    (a.montageTransition ?? 'cut') !== (b.montageTransition ?? 'cut')
  ) {
    return false;
  }
  return (
    segmentsEqual(a.montageSegments, b.montageSegments) &&
    clipsEqual(a.recommendedClips, b.recommendedClips) &&
    plansEqual(aPlans, bPlans)
  );
}

/**
 * Records the state *before* an edit onto the undo stack and clears redo history.
 * Identical consecutive snapshots are ignored so redundant clicks do not waste slots.
 */
export function pushStudioHistory(
  stack: StudioHistoryStack,
  before: StudioEditSnapshot,
): StudioHistoryStack {
  const cloned = cloneStudioSnapshot(before);
  const last = stack.past[stack.past.length - 1];
  if (last && snapshotsEqual(last, cloned)) {
    return stack;
  }
  const nextPast = [...stack.past, cloned];
  if (nextPast.length > stack.maxEntries) {
    nextPast.splice(0, nextPast.length - stack.maxEntries);
  }
  return {
    ...stack,
    past: nextPast,
    future: [],
  };
}

export function undoStudioHistory(
  stack: StudioHistoryStack,
  current: StudioEditSnapshot,
): { stack: StudioHistoryStack; restored: StudioEditSnapshot | null } {
  if (stack.past.length === 0) {
    return { stack, restored: null };
  }
  const prev = stack.past[stack.past.length - 1];
  const nextPast = stack.past.slice(0, -1);
  const futureCap = Math.min(stack.maxEntries, MAX_FUTURE_ENTRIES);
  const nextFuture = [cloneStudioSnapshot(current), ...stack.future].slice(0, futureCap);
  return {
    stack: { ...stack, past: nextPast, future: nextFuture },
    restored: cloneStudioSnapshot(prev),
  };
}

export function redoStudioHistory(
  stack: StudioHistoryStack,
  current: StudioEditSnapshot,
): { stack: StudioHistoryStack; restored: StudioEditSnapshot | null } {
  if (stack.future.length === 0) {
    return { stack, restored: null };
  }
  const [next, ...restFuture] = stack.future;
  const nextPast = [...stack.past, cloneStudioSnapshot(current)].slice(-stack.maxEntries);
  return {
    stack: { ...stack, past: nextPast, future: restFuture },
    restored: cloneStudioSnapshot(next),
  };
}
