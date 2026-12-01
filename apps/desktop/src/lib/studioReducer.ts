import type {
  ClipPreset,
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
      return segments.map((seg, idx) =>
        idx === action.index ? { ...seg, ...action.patch } : seg,
      );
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
