import type {
  ClipResult,
  FaceTrackKeyframe,
  MontageSegment,
  ProjectImport,
  StudioTarget,
  StudioWorkspaceSnapshot,
} from './types';

export interface ResolvedTargetMedia {
  path: string | null;
  sourceKind: 'rendered_clip' | 'master_16x9' | 'none';
  clip: ClipResult | null;
  isVertical: boolean;
  needsVerticalWarning: boolean;
}

export function sanitizeProjectFileBaseName(name: string): string {
  const cleaned = name
    .trim()
    .replace(/[<>:"/\\|?*\x00-\x1f]/g, '_')
    .replace(/\s+/g, '_')
    .replace(/_+/g, '_')
    .replace(/^_+|_+$/g, '');
  return (cleaned || 'kanalcast_project').slice(0, 64);
}

export function parseWorkspaceSnapshot(
  raw: string | Record<string, unknown> | StudioWorkspaceSnapshot | null | undefined,
): StudioWorkspaceSnapshot | null {
  try {
    if (!raw) return null;
    const parsed = (
      typeof raw === 'string' ? JSON.parse(raw) : raw
    ) as Partial<StudioWorkspaceSnapshot> | null;
    if (!parsed || typeof parsed !== 'object') return null;
    if (!parsed.project || typeof parsed.project !== 'object') return null;
    if (typeof parsed.project.id !== 'string' || !parsed.project.id.trim()) return null;
    const project = {
      ...parsed.project,
      root_dir: typeof parsed.project.root_dir === 'string' ? parsed.project.root_dir : '',
      chapters: Array.isArray(parsed.project.chapters) ? parsed.project.chapters : [],
      recommended_clips: Array.isArray(parsed.project.recommended_clips)
        ? parsed.project.recommended_clips
        : [],
      narration_text:
        typeof parsed.project.narration_text === 'string' ? parsed.project.narration_text : '',
    };
    return {
      ...parsed,
      project,
    } as StudioWorkspaceSnapshot;
  } catch {
    return null;
  }
}

export function resolveTargetMediaChoice(params: {
  target: StudioTarget;
  fbAsReel?: boolean;
  thAttachVideo?: boolean;
  project: ProjectImport | null;
  renderedClips: ClipResult[];
  activeClip: ClipResult | null;
  overrides: Partial<Record<StudioTarget, string>>;
}): ResolvedTargetMedia {
  const {
    target,
    fbAsReel = true,
    thAttachVideo = false,
    project,
    renderedClips,
    activeClip,
    overrides,
  } = params;

  const masterPath = project?.master_video_path ?? project?.share_video_path ?? null;
  const expectsVertical =
    target === 'youtube_shorts' ||
    target === 'instagram' ||
    target === 'tiktok' ||
    (target === 'facebook' && fbAsReel);

  if (target === 'threads' && !thAttachVideo) {
    return {
      path: null,
      sourceKind: 'none',
      clip: null,
      isVertical: false,
      needsVerticalWarning: false,
    };
  }

  const override = overrides[target]?.trim();
  if (override === 'master') {
    if (!masterPath) {
      return {
        path: null,
        sourceKind: 'none',
        clip: null,
        isVertical: false,
        needsVerticalWarning: false,
      };
    }
    const masterIsVertical = Boolean(
      project?.probe && project.probe.height > project.probe.width,
    );
    return {
      path: masterPath,
      sourceKind: 'master_16x9',
      clip: null,
      isVertical: masterIsVertical,
      needsVerticalWarning: expectsVertical && !masterIsVertical,
    };
  }

  if (override) {
    const matched =
      renderedClips.find((c) => c.output_path === override) ??
      (activeClip?.output_path === override ? activeClip : null);
    if (matched) {
      return {
        path: matched.output_path,
        sourceKind: 'rendered_clip',
        clip: matched,
        isVertical: matched.height > matched.width,
        needsVerticalWarning: expectsVertical && matched.height <= matched.width,
      };
    }
  }

  // Default behavior: YouTube uses Master video (or vertical if master itself is vertical);
  // Short-form platforms prefer the active rendered 9:16 clip, or fall back with an explicit warning.
  if (target === 'youtube' || target === 'threads') {
    if (masterPath) {
      const masterIsVertical = Boolean(
        project?.probe && project.probe.height > project.probe.width,
      );
      return {
        path: masterPath,
        sourceKind: 'master_16x9',
        clip: null,
        isVertical: masterIsVertical,
        needsVerticalWarning: false,
      };
    }
    if (activeClip) {
      return {
        path: activeClip.output_path,
        sourceKind: 'rendered_clip',
        clip: activeClip,
        isVertical: activeClip.height > activeClip.width,
        needsVerticalWarning: false,
      };
    }
    return {
      path: null,
      sourceKind: 'none',
      clip: null,
      isVertical: false,
      needsVerticalWarning: false,
    };
  }

  if (activeClip) {
    return {
      path: activeClip.output_path,
      sourceKind: 'rendered_clip',
      clip: activeClip,
      isVertical: activeClip.height > activeClip.width,
      needsVerticalWarning: expectsVertical && activeClip.height <= activeClip.width,
    };
  }

  if (masterPath) {
    const masterIsVertical = Boolean(
      project?.probe && project.probe.height > project.probe.width,
    );
    return {
      path: masterPath,
      sourceKind: 'master_16x9',
      clip: null,
      isVertical: masterIsVertical,
      needsVerticalWarning: expectsVertical && !masterIsVertical,
    };
  }

  return {
    path: null,
    sourceKind: 'none',
    clip: null,
    isVertical: false,
    needsVerticalWarning: false,
  };
}

export function computeMontageDurationSec(
  segments: MontageSegment[],
  transition: 'cut' | 'crossfade' | string = 'cut',
): number {
  if (segments.length === 0) return 0;
  let total = 0;
  for (const seg of segments) {
    total += Math.max(0, seg.end_sec - seg.start_sec);
  }
  if (transition === 'crossfade' && segments.length >= 2) {
    total = Math.max(0.5, total - (segments.length - 1) * 0.2);
  }
  return Math.round(total * 10) / 10;
}

export function reorderMontageSegments(
  segments: MontageSegment[],
  fromIndex: number,
  toIndex: number,
): MontageSegment[] {
  const next = [...segments];
  if (
    fromIndex < 0 ||
    toIndex < 0 ||
    fromIndex >= next.length ||
    toIndex >= next.length ||
    fromIndex === toIndex
  ) {
    return next;
  }
  const [moved] = next.splice(fromIndex, 1);
  next.splice(toIndex, 0, moved);
  return next;
}

export function requiredVisionModelsFor(subjectMode: string, modelTier: string): string[] {
  const tier = modelTier === 'medium' || modelTier === 'heavy' ? modelTier : 'light';
  if (subjectMode === 'human_animal') {
    if (tier === 'heavy') return ['yunet_face', 'yolox_m'];
    if (tier === 'medium') return ['yunet_face', 'yolox_s'];
    return ['yunet_face', 'yolox_nano'];
  }
  if (subjectMode === 'anime_character') {
    if (tier === 'heavy') return ['anime_head_m'];
    if (tier === 'medium') return ['anime_head_s'];
    return ['anime_head_n'];
  }
  if (tier === 'heavy') return ['yunet_face', 'yolox_m', 'anime_head_m'];
  if (tier === 'medium') return ['yunet_face', 'yolox_s', 'anime_head_s'];
  return ['yunet_face', 'yolox_nano', 'anime_head_n'];
}

export function upsertManualTrackKeyframe(
  keyframes: FaceTrackKeyframe[],
  timeSec: number,
  centerXNorm: number,
  clipDurationSec: number,
): FaceTrackKeyframe[] {
  const safeDur = Math.max(0.5, Number.isFinite(clipDurationSec) ? clipDurationSec : 30);
  const clampedTime = Math.round(Math.max(0, Math.min(safeDur, timeSec)) * 100) / 100;
  const clampedX = Math.round(Math.max(0.16, Math.min(0.84, centerXNorm)) * 1000) / 1000;

  if (keyframes.length === 0) {
    return [
      {
        time_sec: 0,
        center_x_norm: clampedX,
        confidence: 1,
        scene_cut: false,
      },
      ...(clampedTime > 0.35
        ? [
            {
              time_sec: clampedTime,
              center_x_norm: clampedX,
              confidence: 1,
              scene_cut: false,
            },
          ]
        : []),
    ];
  }

  const next = keyframes
    .filter((kf) => Math.abs(kf.time_sec - clampedTime) >= 0.35)
    .map((kf) => ({ ...kf }));

  next.push({
    time_sec: clampedTime,
    center_x_norm: clampedX,
    confidence: 1,
    scene_cut: false,
  });
  next.sort((a, b) => a.time_sec - b.time_sec);
  return next;
}

/** Linearly interpolates normalized X subject focus between keyframes, snapping on scene cuts. */
export function interpolatedCenterNorm(tClip: number, kfs: FaceTrackKeyframe[]): number {
  if (kfs.length === 0) return 0.5;
  if (tClip <= kfs[0].time_sec) return kfs[0].center_x_norm;
  for (let i = 1; i < kfs.length; i += 1) {
    const a = kfs[i - 1];
    const b = kfs[i];
    if (tClip <= b.time_sec) {
      if (b.scene_cut) return a.center_x_norm;
      const span = Math.max(0.01, b.time_sec - a.time_sec);
      const ratio = (tClip - a.time_sec) / span;
      return a.center_x_norm + (b.center_x_norm - a.center_x_norm) * ratio;
    }
  }
  return kfs[kfs.length - 1].center_x_norm;
}
