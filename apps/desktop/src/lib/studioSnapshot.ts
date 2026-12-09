import type { StudioComposerFields } from './studioPayloads.ts';
import type {
  AudioPeak,
  ClipResult,
  FaceTrackKeyframe,
  MontagePlan,
  MontageSegment,
  ProjectImport,
  SeoPackage,
  StudioLeftToolTab,
  StudioTarget,
  StudioWorkspaceSnapshot,
  VerticalCropMode,
} from './types';

export type PreviewStageMode = 'source' | 'clip' | 'split';
export type LeftToolTab = StudioLeftToolTab;
export type NarrationSource = 'none' | 'script_file' | 'whisper_audio';
export type YoutubePrivacy = 'private' | 'unlisted' | 'public';

export interface StudioProSnapshotFields {
  burnSubtitles: boolean;
  karaokeSubtitles: boolean;
  subtitleStyle: string;
  subtitleFont: string;
  subtitlePosition: string;
  subtitleFontSize: number;
  subtitleMaxWords: number;
  hookBannerText: string;
  hookBannerSec: number;
  outroCtaText: string;
  removeSilence: boolean;
  silenceThresholdDb: number;
  silenceMinSec: number;
  voiceEnhance: boolean;
  bgmPath: string;
  bgmVolume: number;
  targetLufs: number;
  showProgressBar: boolean;
  watermarkPath: string;
  watermarkOpacity: number;
  watermarkPosition: string;
  splitFaceZoom: number;
  splitFaceX: number;
  splitFaceY: number;
  outputFps: number;
  hwEncoder: string;
}

export interface StudioComposerPersistedFields extends Omit<StudioComposerFields, 'ytPrivacy'> {
  ytPrivacy: YoutubePrivacy;
  publishMediaOverrides: Partial<Record<StudioTarget, string>>;
  activeTarget: StudioTarget;
  scheduleLocal: string;
  lastPublishedShortId: string | null;
}

export interface StudioClipsPersistedFields {
  renderedClips: ClipResult[];
  activeClipPath: string | null;
  selectedPresetId: string | null;
  clipBuilderMode: 'standalone' | 'montage';
  montagePlans: MontagePlan[];
  selectedMontageId: string | null;
  montageSegments: MontageSegment[];
  montageTransition: 'cut' | 'crossfade';
  clipStart: number;
  clipEnd: number;
  clipCropMode: VerticalCropMode;
  clipPanX: number;
  autoTrackFace: boolean;
  trackKeyframes: FaceTrackKeyframe[];
  manualFocusCount: number;
}

export interface StudioSessionCoreFields {
  projectPathInput: string;
  project: ProjectImport;
  seo: SeoPackage | null;
  wordCount: number;
  audioPeaks: AudioPeak[];
  narrationSource: NarrationSource;
  scriptFileName: string | null;
  aiEnhanced: boolean;
  previewStageMode: PreviewStageMode;
  leftToolTab: LeftToolTab;
}

export const DEFAULT_PRO_STATE: StudioProSnapshotFields = {
  burnSubtitles: true,
  karaokeSubtitles: true,
  subtitleStyle: 'cobalt',
  subtitleFont: 'Segoe UI',
  subtitlePosition: 'bottom_safe',
  subtitleFontSize: 60,
  subtitleMaxWords: 4,
  hookBannerText: '',
  hookBannerSec: 3.2,
  outroCtaText: '',
  removeSilence: false,
  silenceThresholdDb: -34,
  silenceMinSec: 0.65,
  voiceEnhance: false,
  bgmPath: '',
  bgmVolume: 0.22,
  targetLufs: -14,
  showProgressBar: false,
  watermarkPath: '',
  watermarkOpacity: 0.65,
  watermarkPosition: 'top_right',
  splitFaceZoom: 1.5,
  splitFaceX: 0,
  splitFaceY: 0,
  outputFps: 30,
  hwEncoder: 'auto',
};

export const DEFAULT_COMPOSER_PERSISTED_STATE: StudioComposerPersistedFields = {
  ytTitle: '',
  ytDescription: '',
  ytTagsText: '',
  ytPrivacy: 'public',
  ytThumbPath: '',
  ytSrtPath: '',
  ytPlaylistId: '',
  ytFirstComment: '',
  shortsTitle: '',
  shortsDescription: '',
  shortsTagsText: '',
  shortsRelatedVideoId: '',
  shortsFirstComment: '',
  igCaption: '',
  igFirstComment: '',
  ttCaption: '',
  fbTitle: '',
  fbCaption: '',
  fbAsReel: true,
  fbFirstComment: '',
  thText: '',
  thAttachVideo: false,
  thTopicTag: '',
  thReplyControl: 'everyone',
  thIsMadeWithAi: false,
  ytMadeForKids: false,
  ytContainsSyntheticMedia: false,
  igIsAiGenerated: false,
  igIsTrialReel: false,
  ttIsAigc: false,
  publishMediaOverrides: {},
  activeTarget: 'youtube',
  scheduleLocal: '',
  lastPublishedShortId: null,
};

export const DEFAULT_CLIPS_PERSISTED_STATE: StudioClipsPersistedFields = {
  renderedClips: [],
  activeClipPath: null,
  selectedPresetId: null,
  clipBuilderMode: 'standalone',
  montagePlans: [],
  selectedMontageId: null,
  montageSegments: [],
  montageTransition: 'cut',
  clipStart: 0,
  clipEnd: 45,
  clipCropMode: 'pad_blur',
  clipPanX: 0,
  autoTrackFace: false,
  trackKeyframes: [],
  manualFocusCount: 0,
};

export function sanitizeHookBannerSec(val: unknown): number {
  if (typeof val === 'number' && Number.isFinite(val)) {
    return Math.min(8, Math.max(1, val));
  }
  const parsed = Number(val);
  if (Number.isFinite(parsed) && parsed > 0) {
    return Math.min(8, Math.max(1, parsed));
  }
  return DEFAULT_PRO_STATE.hookBannerSec;
}

export function serializeWorkspaceState(
  core: StudioSessionCoreFields,
  pro: StudioProSnapshotFields,
  composer: StudioComposerPersistedFields,
  clips: StudioClipsPersistedFields,
): Omit<StudioWorkspaceSnapshot, 'saved_at'> {
  return {
    schema_version: 1,
    project_path_input: core.projectPathInput,
    project: core.project,
    seo: core.seo,
    word_count: core.wordCount,
    audio_peaks: core.audioPeaks,
    narration_source: core.narrationSource,
    script_file_name: core.scriptFileName,
    ai_enhanced: core.aiEnhanced,
    rendered_clips: clips.renderedClips.slice(0, 60),
    active_clip_path: clips.activeClipPath,
    selected_preset_id: clips.selectedPresetId,
    publish_media_overrides: composer.publishMediaOverrides,
    active_target: composer.activeTarget,
    preview_stage_mode: core.previewStageMode,
    left_tool_tab: core.leftToolTab,
    schedule_local: composer.scheduleLocal,
    clip_builder_mode: clips.clipBuilderMode,
    montage_plans: clips.montagePlans,
    selected_montage_id: clips.selectedMontageId,
    montage_segments: clips.montageSegments,
    montage_transition: clips.montageTransition,
    clip_start: clips.clipStart,
    clip_end: clips.clipEnd,
    clip_crop_mode: clips.clipCropMode,
    clip_pan_x: clips.clipPanX,
    auto_track_face: clips.autoTrackFace,
    track_keyframes: clips.trackKeyframes,
    manual_focus_count: clips.manualFocusCount,
    burn_subtitles: pro.burnSubtitles,
    karaoke_subtitles: pro.karaokeSubtitles,
    subtitle_style: pro.subtitleStyle,
    subtitle_font: pro.subtitleFont,
    subtitle_position: pro.subtitlePosition,
    subtitle_font_size: pro.subtitleFontSize,
    subtitle_max_words: pro.subtitleMaxWords,
    hook_banner_text: pro.hookBannerText,
    hook_banner_sec: sanitizeHookBannerSec(pro.hookBannerSec),
    outro_cta_text: pro.outroCtaText,
    remove_silence: pro.removeSilence,
    silence_threshold_db: pro.silenceThresholdDb,
    silence_min_sec: pro.silenceMinSec,
    voice_enhance: pro.voiceEnhance,
    bgm_path: pro.bgmPath,
    bgm_volume: pro.bgmVolume,
    target_lufs: pro.targetLufs,
    show_progress_bar: pro.showProgressBar,
    watermark_path: pro.watermarkPath,
    watermark_opacity: pro.watermarkOpacity,
    watermark_position: pro.watermarkPosition,
    split_face_zoom: pro.splitFaceZoom,
    split_face_x: pro.splitFaceX,
    split_face_y: pro.splitFaceY,
    output_fps: pro.outputFps,
    hw_encoder: pro.hwEncoder,
    yt_title: composer.ytTitle,
    yt_description: composer.ytDescription,
    yt_tags_text: composer.ytTagsText,
    yt_playlist_id: composer.ytPlaylistId,
    yt_thumb_path: composer.ytThumbPath,
    yt_srt_path: composer.ytSrtPath,
    yt_first_comment: composer.ytFirstComment,
    yt_privacy: composer.ytPrivacy,
    shorts_title: composer.shortsTitle,
    shorts_description: composer.shortsDescription,
    shorts_tags_text: composer.shortsTagsText,
    shorts_related_video_id: composer.shortsRelatedVideoId,
    shorts_first_comment: composer.shortsFirstComment,
    last_published_short_id: composer.lastPublishedShortId,
    ig_caption: composer.igCaption,
    ig_first_comment: composer.igFirstComment,
    tt_caption: composer.ttCaption,
    fb_title: composer.fbTitle,
    fb_caption: composer.fbCaption,
    fb_as_reel: composer.fbAsReel,
    fb_first_comment: composer.fbFirstComment,
    th_text: composer.thText,
    th_attach_video: composer.thAttachVideo,
    th_topic_tag: composer.thTopicTag,
    th_reply_control: composer.thReplyControl,
    th_is_made_with_ai: composer.thIsMadeWithAi,
    yt_made_for_kids: Boolean(composer.ytMadeForKids),
    yt_contains_synthetic_media: Boolean(composer.ytContainsSyntheticMedia),
    ig_is_ai_generated: Boolean(composer.igIsAiGenerated),
    ig_is_trial_reel: Boolean(composer.igIsTrialReel),
    tt_is_aigc: Boolean(composer.ttIsAigc),
  };
}

export function extractHydrationSlices(snap: StudioWorkspaceSnapshot): {
  core: StudioSessionCoreFields;
  pro: StudioProSnapshotFields;
  composer: StudioComposerPersistedFields;
  clips: StudioClipsPersistedFields;
} {
  const renderedClips = snap.rendered_clips ?? [];
  const activeClip =
    renderedClips.find((c) => c.output_path === snap.active_clip_path) ??
    renderedClips[0] ??
    null;

  const core: StudioSessionCoreFields = {
    projectPathInput: snap.project_path_input ?? snap.project.root_dir,
    project: snap.project,
    seo: snap.seo ?? null,
    wordCount: snap.word_count ?? snap.word_timestamps?.length ?? 0,
    audioPeaks: snap.audio_peaks ?? [],
    narrationSource: snap.narration_source ?? 'none',
    scriptFileName: snap.script_file_name ?? null,
    aiEnhanced: Boolean(snap.ai_enhanced),
    previewStageMode:
      snap.preview_stage_mode === 'clip' && activeClip
        ? 'clip'
        : snap.preview_stage_mode === 'source'
          ? 'source'
          : 'split',
    leftToolTab: snap.left_tool_tab ?? 'clips',
  };

  const pro: StudioProSnapshotFields = {
    burnSubtitles: snap.burn_subtitles ?? DEFAULT_PRO_STATE.burnSubtitles,
    karaokeSubtitles: snap.karaoke_subtitles ?? DEFAULT_PRO_STATE.karaokeSubtitles,
    subtitleStyle: snap.subtitle_style ?? DEFAULT_PRO_STATE.subtitleStyle,
    subtitleFont: snap.subtitle_font ?? DEFAULT_PRO_STATE.subtitleFont,
    subtitlePosition: snap.subtitle_position ?? DEFAULT_PRO_STATE.subtitlePosition,
    subtitleFontSize: snap.subtitle_font_size ?? DEFAULT_PRO_STATE.subtitleFontSize,
    subtitleMaxWords: snap.subtitle_max_words ?? DEFAULT_PRO_STATE.subtitleMaxWords,
    hookBannerText: snap.hook_banner_text ?? DEFAULT_PRO_STATE.hookBannerText,
    hookBannerSec: sanitizeHookBannerSec(snap.hook_banner_sec),
    outroCtaText: snap.outro_cta_text ?? DEFAULT_PRO_STATE.outroCtaText,
    removeSilence: Boolean(snap.remove_silence),
    silenceThresholdDb: snap.silence_threshold_db ?? DEFAULT_PRO_STATE.silenceThresholdDb,
    silenceMinSec: snap.silence_min_sec ?? DEFAULT_PRO_STATE.silenceMinSec,
    voiceEnhance: Boolean(snap.voice_enhance),
    bgmPath: snap.bgm_path ?? DEFAULT_PRO_STATE.bgmPath,
    bgmVolume: snap.bgm_volume ?? DEFAULT_PRO_STATE.bgmVolume,
    targetLufs: snap.target_lufs ?? DEFAULT_PRO_STATE.targetLufs,
    showProgressBar: Boolean(snap.show_progress_bar),
    watermarkPath: snap.watermark_path ?? DEFAULT_PRO_STATE.watermarkPath,
    watermarkOpacity: snap.watermark_opacity ?? DEFAULT_PRO_STATE.watermarkOpacity,
    watermarkPosition: snap.watermark_position ?? DEFAULT_PRO_STATE.watermarkPosition,
    splitFaceZoom: snap.split_face_zoom ?? DEFAULT_PRO_STATE.splitFaceZoom,
    splitFaceX: snap.split_face_x ?? DEFAULT_PRO_STATE.splitFaceX,
    splitFaceY: snap.split_face_y ?? DEFAULT_PRO_STATE.splitFaceY,
    outputFps: snap.output_fps ?? DEFAULT_PRO_STATE.outputFps,
    hwEncoder: snap.hw_encoder ?? DEFAULT_PRO_STATE.hwEncoder,
  };

  const composer: StudioComposerPersistedFields = {
    publishMediaOverrides: { ...(snap.publish_media_overrides ?? {}) },
    activeTarget: snap.active_target ?? 'youtube',
    scheduleLocal: snap.schedule_local ?? '',
    lastPublishedShortId: snap.last_published_short_id ?? null,
    ytTitle: snap.yt_title ?? '',
    ytDescription: snap.yt_description ?? '',
    ytTagsText: snap.yt_tags_text ?? '',
    ytPlaylistId: snap.yt_playlist_id ?? '',
    ytThumbPath: snap.yt_thumb_path ?? '',
    ytSrtPath: snap.yt_srt_path ?? '',
    ytFirstComment: snap.yt_first_comment ?? '',
    ytPrivacy: snap.yt_privacy ?? 'public',
    shortsTitle: snap.shorts_title ?? '',
    shortsDescription: snap.shorts_description ?? '',
    shortsTagsText: snap.shorts_tags_text ?? '',
    shortsRelatedVideoId: snap.shorts_related_video_id ?? '',
    shortsFirstComment: snap.shorts_first_comment ?? '',
    igCaption: snap.ig_caption ?? '',
    igFirstComment: snap.ig_first_comment ?? '',
    ttCaption: snap.tt_caption ?? '',
    fbTitle: snap.fb_title ?? '',
    fbCaption: snap.fb_caption ?? '',
    fbAsReel: snap.fb_as_reel ?? true,
    fbFirstComment: snap.fb_first_comment ?? '',
    thText: snap.th_text ?? '',
    thAttachVideo: Boolean(snap.th_attach_video),
    thTopicTag: snap.th_topic_tag ?? '',
    thReplyControl: snap.th_reply_control ?? 'everyone',
    thIsMadeWithAi: Boolean(snap.th_is_made_with_ai),
    ytMadeForKids: Boolean(snap.yt_made_for_kids),
    ytContainsSyntheticMedia: Boolean(snap.yt_contains_synthetic_media),
    igIsAiGenerated: Boolean(snap.ig_is_ai_generated),
    igIsTrialReel: Boolean(snap.ig_is_trial_reel),
    ttIsAigc: Boolean(snap.tt_is_aigc),
  };

  const clips: StudioClipsPersistedFields = {
    renderedClips,
    activeClipPath: activeClip?.output_path ?? null,
    selectedPresetId: snap.selected_preset_id ?? null,
    clipBuilderMode: snap.clip_builder_mode === 'montage' ? 'montage' : 'standalone',
    montagePlans: snap.montage_plans ?? [],
    selectedMontageId: snap.selected_montage_id ?? null,
    montageSegments: snap.montage_segments ?? [],
    montageTransition: snap.montage_transition === 'crossfade' ? 'crossfade' : 'cut',
    clipStart: snap.clip_start ?? 0,
    clipEnd: snap.clip_end ?? Math.min(45, snap.project.probe?.duration_sec ?? 45),
    clipCropMode: snap.clip_crop_mode ?? 'pad_blur',
    clipPanX: snap.clip_pan_x ?? 0,
    autoTrackFace: Boolean(snap.auto_track_face),
    trackKeyframes: snap.track_keyframes ?? [],
    manualFocusCount: snap.manual_focus_count ?? 0,
  };

  return { core, pro, composer, clips };
}

export function collectSnapshotMediaPaths(snap: StudioWorkspaceSnapshot): string[] {
  const raw: Array<string | null | undefined> = [
    snap.project.master_video_path,
    snap.project.share_video_path,
    snap.yt_thumb_path,
    ...(snap.rendered_clips ?? []).flatMap((clip) => [clip.output_path, clip.thumbnail_path]),
  ];
  const unique = new Set<string>();
  for (const p of raw) {
    const clean = p?.trim();
    if (clean) unique.add(clean);
  }
  return [...unique];
}
