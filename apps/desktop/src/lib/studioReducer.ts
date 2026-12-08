import type {
  ClipPreset,
  ExcludedMontageHint,
  ExcludedRange,
  MontagePlan,
  MontageSegment,
  StudioWorkspaceSnapshot,
  VerticalCropMode,
} from './types';

export interface SafeZoneBox {
  leftFrac: number;
  topFrac: number;
  widthFrac: number;
  heightFrac: number;
  showSideDimmers: boolean;
}

export interface StudioFramingState {
  selectedPresetId: string | null;
  clipStart: number;
  clipEnd: number;
  clipCropMode: VerticalCropMode;
  clipPanX: number;
  autoTrackFace: boolean;
  burnSubtitles: boolean;
  karaokeSubtitles: boolean;
  subtitleStyle: string;
  hookBannerText: string;
}

export type MontageAction =
  | { type: 'add'; segment: MontageSegment }
  | { type: 'remove'; index: number }
  | { type: 'moveUp'; index: number }
  | { type: 'moveDown'; index: number }
  | { type: 'update'; index: number; patch: Partial<MontageSegment> }
  | { type: 'replace'; segments: MontageSegment[] }
  | { type: 'clear' };

function roundTenth(value: number): number {
  return Math.round(value * 10) / 10;
}

export function clampClipRange(
  startSec: number,
  endSec: number,
  maxDurationSec: number,
): { startSec: number; endSec: number } {
  const maxD = Number.isFinite(maxDurationSec) ? Math.max(2.0, maxDurationSec) : 30.0;
  const rawStart = Number.isFinite(startSec) ? startSec : 0;
  const clampedStart = roundTenth(Math.max(0, Math.min(Math.max(0, maxD - 1.0), rawStart)));
  const minEnd = Math.min(maxD, clampedStart + 1.0);
  const rawEnd = Number.isFinite(endSec) ? endSec : maxD;
  const clampedEnd = roundTenth(Math.max(minEnd, Math.min(maxD, rawEnd)));
  return {
    startSec: clampedStart,
    endSec: clampedEnd,
  };
}

export function computeSafeZoneBox(
  cropMode: VerticalCropMode,
  cropXOffset: number,
  srcWidth: number,
  srcHeight: number,
): SafeZoneBox {
  const safeW = Math.max(1, Number.isFinite(srcWidth) ? srcWidth : 1920);
  const safeH = Math.max(1, Number.isFinite(srcHeight) ? srcHeight : 1080);
  const aspect = safeW / safeH;
  const targetVertical = 9 / 16;
  const showSideDimmers = cropMode !== 'pad_blur' && cropMode !== 'pad_solid';
  const widthFrac = showSideDimmers
    ? Math.max(0.22, Math.min(1.0, targetVertical / aspect))
    : 1.0;
  const clampedPan = Number.isFinite(cropXOffset)
    ? Math.max(-1.0, Math.min(1.0, cropXOffset))
    : 0.0;
  const unitPan = (clampedPan + 1.0) * 0.5;
  const maxLeft = Math.max(0, 1.0 - widthFrac);
  return {
    leftFrac: unitPan * maxLeft,
    topFrac: 0,
    widthFrac,
    heightFrac: 1,
    showSideDimmers,
  };
}

export function mutateMontageSegments(
  segments: MontageSegment[],
  action: MontageAction,
): MontageSegment[] {
  switch (action.type) {
    case 'add': {
      if (!Number.isFinite(action.segment.start_sec) || !Number.isFinite(action.segment.end_sec)) {
        return segments;
      }
      if (action.segment.end_sec <= action.segment.start_sec + 0.5) {
        return segments;
      }
      return [...segments, { ...action.segment }];
    }
    case 'remove': {
      if (action.index < 0 || action.index >= segments.length) return segments;
      return segments.filter((_, idx) => idx !== action.index);
    }
    case 'moveUp': {
      if (action.index <= 0 || action.index >= segments.length) return segments;
      const next = [...segments];
      const moved = next[action.index];
      next[action.index] = next[action.index - 1];
      next[action.index - 1] = moved;
      return next;
    }
    case 'moveDown': {
      if (action.index < 0 || action.index >= segments.length - 1) return segments;
      const next = [...segments];
      const moved = next[action.index];
      next[action.index] = next[action.index + 1];
      next[action.index + 1] = moved;
      return next;
    }
    case 'update': {
      if (action.index < 0 || action.index >= segments.length) return segments;
      return segments.map((seg, idx) => {
        if (idx !== action.index) return seg;
        const merged = { ...seg, ...action.patch };
        if (
          !Number.isFinite(merged.start_sec) ||
          !Number.isFinite(merged.end_sec) ||
          merged.start_sec < 0 ||
          merged.end_sec <= merged.start_sec + 0.5
        ) {
          return seg;
        }
        return {
          ...merged,
          start_sec: roundTenth(merged.start_sec),
          end_sec: roundTenth(merged.end_sec),
        };
      });
    }
    case 'replace':
      return action.segments.map((s) => ({ ...s }));
    case 'clear':
      return [];
  }
}

export function applyPresetToFramingState(
  current: StudioFramingState,
  preset: ClipPreset,
  maxDurationSec: number,
): StudioFramingState {
  const clampedRange = clampClipRange(preset.start_sec, preset.end_sec, maxDurationSec);
  const autoTrackFace = preset.auto_track_face === true || current.autoTrackFace;
  const clipPanX = Number.isFinite(preset.crop_x_offset)
    ? Math.max(-1.0, Math.min(1.0, preset.crop_x_offset))
    : current.clipPanX;

  return {
    selectedPresetId: preset.id,
    clipStart: clampedRange.startSec,
    clipEnd: clampedRange.endSec,
    clipCropMode: autoTrackFace ? 'crop' : preset.crop_mode,
    clipPanX,
    autoTrackFace,
    burnSubtitles: preset.burn_subtitles,
    karaokeSubtitles: preset.karaoke_subtitles ?? current.karaokeSubtitles,
    subtitleStyle: preset.subtitle_style ?? current.subtitleStyle,
    hookBannerText: preset.hook_banner_text ?? current.hookBannerText,
  };
}

export function buildStudioDirtyFingerprint(
  payload: Omit<StudioWorkspaceSnapshot, 'saved_at'>,
): string {
  return JSON.stringify(payload);
}

/**
 * Computes a compact 64-bit digest (dual 32-bit FNV-1a + length, ~24 chars) from serialized
 * workspace JSON so Studio never retains a 2-10 MB JSON string in V8 heap for dirty checks.
 */
export function hashStudioFingerprint(serialized: string): string {
  let h1 = 0x811c9dc5;
  let h2 = 0x9e3779b9;
  for (let i = 0; i < serialized.length; i++) {
    const ch = serialized.charCodeAt(i);
    h1 ^= ch;
    h1 = Math.imul(h1, 0x01000193);
    h2 ^= ch + ((i & 0xff) << 8);
    h2 = Math.imul(h2, 0x85ebca6b);
  }
  return `${(h1 >>> 0).toString(16).padStart(8, '0')}${(h2 >>> 0).toString(16).padStart(8, '0')}:${serialized.length}`;
}

/** Appends `"saved_at"` to an already serialized workspace payload JSON to avoid double serialization. */
export function appendSavedAtToJson(
  payloadJson: string,
  isoTimestamp = new Date().toISOString(),
): string {
  const trimmed = payloadJson.trimEnd();
  if (trimmed === '{}') {
    return `{"saved_at":${JSON.stringify(isoTimestamp)}}`;
  }
  if (trimmed.endsWith('}')) {
    return `${trimmed.slice(0, -1)},"saved_at":${JSON.stringify(isoTimestamp)}}`;
  }
  return JSON.stringify({ ...JSON.parse(payloadJson), saved_at: isoTimestamp });
}

function clipRangesOverlapHeavily(
  aStart: number,
  aEnd: number,
  bStart: number,
  bEnd: number,
): boolean {
  if (!Number.isFinite(aStart) || !Number.isFinite(aEnd) || !Number.isFinite(bStart) || !Number.isFinite(bEnd)) {
    return false;
  }
  const ovS = Math.max(aStart, bStart);
  const ovE = Math.min(aEnd, bEnd);
  if (ovE <= ovS) return false;
  const ov = ovE - ovS;
  const minLen = Math.max(1.0, Math.min(aEnd - aStart, bEnd - bStart));
  return ov / minLen >= 0.35 || Math.abs(aStart - bStart) < 15.0;
}

function segmentOverlapsExcluded(s: number, e: number, ex: ExcludedRange): boolean {
  if (
    !Number.isFinite(s) ||
    !Number.isFinite(e) ||
    !Number.isFinite(ex.start_sec) ||
    !Number.isFinite(ex.end_sec)
  ) {
    return false;
  }
  const ovS = Math.max(s, ex.start_sec);
  const ovE = Math.min(e, ex.end_sec);
  if (ovE <= ovS) return false;
  const ov = ovE - ovS;
  const minLen = Math.max(0.1, Math.min(e - s, ex.end_sec - ex.start_sec));
  return ov / minLen >= 0.40 || Math.abs(s - ex.start_sec) < 4.0;
}

function montagePlansOverlap(existing: MontagePlan, cand: MontagePlan): boolean {
  const exLabel = existing.label.trim().toLowerCase();
  const candLabel = cand.label.trim().toLowerCase();
  if (exLabel && candLabel && exLabel === candLabel) {
    return true;
  }
  if (existing.segments.length === 0 || cand.segments.length === 0) {
    return false;
  }
  const candDur = cand.segments.reduce(
    (sum, seg) => sum + Math.max(0, seg.end_sec - seg.start_sec),
    0,
  );
  let overlappedSec = 0;
  let matchedSegs = 0;
  for (const seg of cand.segments) {
    const segDur = Math.max(0, seg.end_sec - seg.start_sec);
    let segOv = 0;
    let matched = false;
    for (const exSeg of existing.segments) {
      const ov = Math.max(0, Math.min(seg.end_sec, exSeg.end_sec) - Math.max(seg.start_sec, exSeg.start_sec));
      segOv += ov;
      if (segmentOverlapsExcluded(seg.start_sec, seg.end_sec, exSeg)) {
        matched = true;
      }
    }
    overlappedSec += Math.min(segDur, segOv);
    if (matched) matchedSegs += 1;
  }
  return (candDur > 0 && overlappedSec / candDur >= 0.45) || matchedSegs * 2 >= cand.segments.length;
}

function makeUniqueId(baseId: string, usedIds: Set<string>, fallbackPrefix: string): string {
  const cleanBase = baseId.trim() || fallbackPrefix;
  if (!usedIds.has(cleanBase)) {
    usedIds.add(cleanBase);
    return cleanBase;
  }
  let n = 2;
  while (usedIds.has(`${cleanBase}-${n}`)) {
    n += 1;
  }
  const unique = `${cleanBase}-${n}`;
  usedIds.add(unique);
  return unique;
}

export function buildClipExclusionList(
  current: ClipPreset[],
  dismissed: ExcludedRange[],
): ExcludedRange[] {
  const seen = new Set<string>();
  const out: ExcludedRange[] = [];
  const pushValid = (r: ExcludedRange) => {
    if (!Number.isFinite(r.start_sec) || !Number.isFinite(r.end_sec) || r.end_sec <= r.start_sec) {
      return;
    }
    const key = `${Math.round(r.start_sec * 10)}:${Math.round(r.end_sec * 10)}`;
    if (seen.has(key)) return;
    seen.add(key);
    out.push({
      start_sec: r.start_sec,
      end_sec: r.end_sec,
      ...(r.label?.trim() ? { label: r.label.trim() } : {}),
    });
  };
  for (const clip of current) {
    pushValid({ start_sec: clip.start_sec, end_sec: clip.end_sec, label: clip.label });
  }
  for (const item of dismissed) {
    pushValid(item);
  }
  return out;
}

export function buildMontageExclusionList(
  current: MontagePlan[],
  dismissed: ExcludedMontageHint[],
): ExcludedMontageHint[] {
  const seen = new Set<string>();
  const out: ExcludedMontageHint[] = [];
  const pushValid = (hint: ExcludedMontageHint) => {
    const cleanSegs = hint.segments
      .filter((s) => Number.isFinite(s.start_sec) && Number.isFinite(s.end_sec) && s.end_sec > s.start_sec)
      .map((s) => ({
        start_sec: s.start_sec,
        end_sec: s.end_sec,
        ...(s.label?.trim() ? { label: s.label.trim() } : {}),
      }));
    const label = hint.label.trim();
    if (!label && cleanSegs.length === 0) return;
    const segSig = cleanSegs
      .map((s) => `${Math.round(s.start_sec * 10)}-${Math.round(s.end_sec * 10)}`)
      .join(',');
    const key = `${label.toLowerCase()}|${segSig}`;
    if (seen.has(key)) return;
    seen.add(key);
    out.push({ label, segments: cleanSegs });
  };
  for (const plan of current) {
    pushValid({
      label: plan.label,
      segments: plan.segments.map((s) => ({ start_sec: s.start_sec, end_sec: s.end_sec, label: s.role })),
    });
  }
  for (const item of dismissed) {
    pushValid(item);
  }
  return out;
}

export function mergeVariationClips(
  existing: ClipPreset[],
  incoming: ClipPreset[],
): { merged: ClipPreset[]; added: ClipPreset[] } {
  const merged = existing.map((c) => ({ ...c }));
  const usedIds = new Set(merged.map((c) => c.id));
  const added: ClipPreset[] = [];
  for (const cand of incoming) {
    if (
      !Number.isFinite(cand.start_sec) ||
      !Number.isFinite(cand.end_sec) ||
      cand.end_sec <= cand.start_sec + 1.0
    ) {
      continue;
    }
    if (merged.some((ex) => clipRangesOverlapHeavily(ex.start_sec, ex.end_sec, cand.start_sec, cand.end_sec))) {
      continue;
    }
    const id = makeUniqueId(cand.id, usedIds, 'ai-clip-var');
    const cloned = { ...cand, id };
    merged.push(cloned);
    added.push(cloned);
  }
  return { merged, added };
}

export function removeClipPreset(
  clips: ClipPreset[],
  id: string,
  selectedPresetId: string | null,
): { clips: ClipPreset[]; removed: ClipPreset | null; nextSelected: ClipPreset | null } {
  const idx = clips.findIndex((c) => c.id === id);
  if (idx === -1) {
    return {
      clips,
      removed: null,
      nextSelected: clips.find((c) => c.id === selectedPresetId) ?? null,
    };
  }
  const removed = clips[idx];
  const nextClips = clips.filter((_, i) => i !== idx);
  const nextSelected =
    selectedPresetId === id
      ? (nextClips[Math.min(idx, nextClips.length - 1)] ?? null)
      : (nextClips.find((c) => c.id === selectedPresetId) ?? null);
  return { clips: nextClips, removed, nextSelected };
}

export function mergeVariationMontages(
  existing: MontagePlan[],
  incoming: MontagePlan[],
): { merged: MontagePlan[]; added: MontagePlan[] } {
  const merged = existing.map((p) => ({
    ...p,
    segments: p.segments.map((s) => ({ ...s })),
  }));
  const usedIds = new Set(merged.map((p) => p.id));
  const added: MontagePlan[] = [];
  for (const cand of incoming) {
    if (cand.segments.length < 2) continue;
    if (merged.some((ex) => montagePlansOverlap(ex, cand))) {
      continue;
    }
    const id = makeUniqueId(cand.id, usedIds, 'ai-montage-var');
    const cloned: MontagePlan = {
      ...cand,
      id,
      segments: cand.segments.map((s) => ({ ...s })),
    };
    merged.push(cloned);
    added.push(cloned);
  }
  return { merged, added };
}

export function removeMontagePlan(
  plans: MontagePlan[],
  id: string,
  selectedMontageId: string | null,
): { plans: MontagePlan[]; removed: MontagePlan | null; nextSelected: MontagePlan | null } {
  const idx = plans.findIndex((p) => p.id === id);
  if (idx === -1) {
    return {
      plans,
      removed: null,
      nextSelected: plans.find((p) => p.id === selectedMontageId) ?? null,
    };
  }
  const removed = plans[idx];
  const nextPlans = plans.filter((_, i) => i !== idx);
  const nextSelected =
    selectedMontageId === id
      ? (nextPlans[Math.min(idx, nextPlans.length - 1)] ?? null)
      : (nextPlans.find((p) => p.id === selectedMontageId) ?? null);
  return { plans: nextPlans, removed, nextSelected };
}

export function createManualClipPreset(
  existing: ClipPreset[],
  startSec: number,
  endSec: number,
  maxDurationSec: number,
  defaultLabel: string,
): { clips: ClipPreset[]; created: ClipPreset | null } {
  const range = clampClipRange(startSec, endSec, maxDurationSec);
  if (range.endSec <= range.startSec + 0.5) {
    return { clips: existing, created: null };
  }
  const usedIds = new Set(existing.map((c) => c.id));
  const nextNum = existing.length + 1;
  const id = makeUniqueId(`custom-clip-${nextNum}`, usedIds, 'custom-clip');
  const created: ClipPreset = {
    id,
    label: defaultLabel.trim() || `Custom Clip ${nextNum}`,
    start_sec: range.startSec,
    end_sec: range.endSec,
    crop_mode: 'pad_blur',
    crop_x_offset: 0,
    burn_subtitles: true,
    target_lufs: -14,
    reason: 'Manual user clip',
    auto_track_face: false,
    karaoke_subtitles: true,
    subtitle_style: 'cobalt',
  };
  return {
    clips: [...existing, created],
    created,
  };
}

export function updateClipPreset(
  clips: ClipPreset[],
  id: string,
  patch: {
    label?: string;
    start_sec?: number;
    end_sec?: number;
    hook_banner_text?: string | null;
    reason?: string;
  },
  maxDurationSec: number,
): { clips: ClipPreset[]; updated: ClipPreset | null } {
  let updated: ClipPreset | null = null;
  const nextClips = clips.map((clip) => {
    if (clip.id !== id) return clip;
    const clamped = clampClipRange(
      patch.start_sec ?? clip.start_sec,
      patch.end_sec ?? clip.end_sec,
      maxDurationSec,
    );
    updated = {
      ...clip,
      label: patch.label !== undefined ? patch.label.trim() || clip.label : clip.label,
      start_sec: clamped.startSec,
      end_sec: clamped.endSec,
      reason: patch.reason !== undefined ? patch.reason.trim() : clip.reason,
      hook_banner_text:
        patch.hook_banner_text !== undefined
          ? patch.hook_banner_text?.trim() || null
          : clip.hook_banner_text,
    };
    return updated;
  });
  return { clips: nextClips, updated };
}

export function createManualMontagePlan(
  existing: MontagePlan[],
  label: string,
  initialSegments: MontageSegment[],
  transition: 'cut' | 'crossfade',
): { plans: MontagePlan[]; created: MontagePlan } {
  const usedIds = new Set(existing.map((p) => p.id));
  const nextNum = existing.length + 1;
  const id = makeUniqueId(`montage-custom-${nextNum}`, usedIds, 'montage-custom');
  const cleanSegs = initialSegments
    .filter(
      (s) =>
        Number.isFinite(s.start_sec) &&
        Number.isFinite(s.end_sec) &&
        s.start_sec >= 0 &&
        s.end_sec > s.start_sec + 0.5,
    )
    .map((s) => ({
      ...s,
      start_sec: roundTenth(s.start_sec),
      end_sec: roundTenth(s.end_sec),
    }));
  const created: MontagePlan = {
    id,
    label: label.trim() || `Custom Montage ${nextNum}`,
    reason: 'Manual montage plan',
    score: null,
    transition,
    segments: cleanSegs,
  };
  return {
    plans: [...existing, created],
    created,
  };
}

export function updateMontagePlanMeta(
  plans: MontagePlan[],
  id: string,
  patch: { label?: string; reason?: string; transition?: 'cut' | 'crossfade' },
): MontagePlan[] {
  return plans.map((plan) => {
    if (plan.id !== id) return plan;
    return {
      ...plan,
      label: patch.label !== undefined ? patch.label.trim() || plan.label : plan.label,
      reason: patch.reason !== undefined ? patch.reason.trim() : plan.reason,
      transition: patch.transition ?? plan.transition,
    };
  });
}

export function syncMontagePlanSegments(
  plans: MontagePlan[],
  activePlanId: string | null,
  segments: MontageSegment[],
  transition: 'cut' | 'crossfade',
): MontagePlan[] {
  if (!activePlanId) return plans;
  let changed = false;
  const next = plans.map((plan) => {
    if (plan.id !== activePlanId) return plan;
    changed = true;
    return {
      ...plan,
      transition,
      segments: segments.map((s) => ({ ...s })),
    };
  });
  return changed ? next : plans;
}
