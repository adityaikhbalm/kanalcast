import { formatDatetimeLocal } from './timezones.ts';
import type {
  AppConfig,
  ChapterMarker,
  ClipPreset,
  ContentTemplate,
  FaceTrackKeyframe,
  PlatformPayload,
  StudioTarget,
  VerticalCropMode,
} from './types';

export interface StudioComposerFields {
  ytTitle: string;
  ytDescription: string;
  ytTagsText: string;
  ytPrivacy: string;
  ytThumbPath: string;
  ytSrtPath: string;
  ytPlaylistId: string;
  ytFirstComment: string;
  shortsTitle: string;
  shortsDescription: string;
  shortsTagsText: string;
  shortsRelatedVideoId: string;
  shortsFirstComment: string;
  igCaption: string;
  igFirstComment: string;
  ttCaption: string;
  fbTitle: string;
  fbCaption: string;
  fbAsReel: boolean;
  fbFirstComment: string;
  thText: string;
  thAttachVideo: boolean;
  thTopicTag: string;
  thReplyControl: string;
  thIsMadeWithAi: boolean;
  ytMadeForKids?: boolean;
  ytContainsSyntheticMedia?: boolean;
  igIsAiGenerated?: boolean;
  igIsTrialReel?: boolean;
  ttIsAigc?: boolean;
}

export interface StudioProClipFields {
  clipStart: number;
  clipEnd: number;
  clipCropMode: VerticalCropMode;
  clipPanX: number;
  autoTrackFace: boolean;
  trackKeyframes: FaceTrackKeyframe[];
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
  splitFaceX: number;
  splitFaceY: number;
  splitFaceZoom: number;
  outputFps: number;
  hwEncoder: string;
  visionSubjectMode: string;
  visionModelTier: string;
}

export function formatChapterStamp(sec: number): string {
  const total = Math.max(0, Math.round(sec));
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  if (h > 0) {
    return `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
  }
  return `${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
}

export function buildChaptersBlockText(chapters: ChapterMarker[]): string {
  const lines: string[] = [];
  let lastSec = -100;
  chapters.forEach((ch, idx) => {
    const s = idx === 0 ? 0 : Math.max(0, Math.round(ch.start_sec));
    if (idx > 0 && s - lastSec < 10) return;
    lines.push(`${formatChapterStamp(s)} ${ch.title}`);
    lastSec = s;
  });
  return lines.join('\n');
}

export function upsertChaptersInDescription(
  currentDescription: string,
  chapters: ChapterMarker[],
  header: 'Chapters:' | 'Daftar Bab:',
): string {
  if (chapters.length === 0) return currentDescription;
  const block = buildChaptersBlockText(chapters);
  const current = currentDescription.trim();
  const blockPattern =
    /(?:Daftar Bab:|Chapters:)\s*\r?\n(?:\d{1,2}:\d{2}(?::\d{2})?\s+[^\r\n]+\r?\n?)*/i;
  if (blockPattern.test(current)) {
    return current.replace(blockPattern, `${header}\n${block}\n`);
  }
  if (!current) {
    return `${header}\n${block}`;
  }
  return `${current}\n\n${header}\n${block}`;
}

export function splitThreadsChain(thText: string): string[] {
  const blocks: string[] = [];
  let current: string[] = [];
  for (const line of thText.split(/\r?\n/)) {
    if (line.trim() === '---') {
      const joined = current.join('\n').trim();
      if (joined) blocks.push(joined);
      current = [];
    } else {
      current.push(line);
    }
  }
  const tail = current.join('\n').trim();
  if (tail) blocks.push(tail);
  return blocks;
}

export function normalizePlaylistId(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed) return '';
  try {
    if (trimmed.includes('://') || trimmed.includes('list=')) {
      const parsed = new URL(
        trimmed.startsWith('http') ? trimmed : `https://youtube.com/?${trimmed}`,
      );
      const list = parsed.searchParams.get('list');
      if (list) return list.trim();
    }
  } catch {
    // Fall back to regex extraction below
  }
  const match = trimmed.match(/[?&]list=([A-Za-z0-9_-]+)/);
  return match ? match[1] : trimmed;
}

export function computeQuickScheduleLocal(
  kind: 'plus2h' | 'tomorrow19' | 'weekend19',
  now = new Date(),
): string {
  const target = new Date(now);
  if (kind === 'plus2h') {
    target.setHours(target.getHours() + 2, 0, 0, 0);
  } else if (kind === 'tomorrow19') {
    target.setDate(target.getDate() + 1);
    target.setHours(19, 0, 0, 0);
  } else {
    const daysToSun = (7 - target.getDay()) % 7 || 7;
    target.setDate(target.getDate() + daysToSun);
    target.setHours(19, 0, 0, 0);
  }
  return formatDatetimeLocal(target);
}

export function formatActivePlatformCopy(
  target: StudioTarget,
  fields: StudioComposerFields,
): string {
  if (target === 'youtube') {
    return [
      fields.ytTitle.trim(),
      fields.ytDescription.trim(),
      fields.ytTagsText.trim() ? `Tags: ${fields.ytTagsText.trim()}` : '',
    ]
      .filter(Boolean)
      .join('\n\n');
  }
  if (target === 'youtube_shorts') {
    return [
      fields.shortsTitle.trim(),
      fields.shortsDescription.trim(),
      fields.shortsTagsText.trim() ? `Tags: ${fields.shortsTagsText.trim()}` : '',
    ]
      .filter(Boolean)
      .join('\n\n');
  }
  if (target === 'instagram') return fields.igCaption.trim();
  if (target === 'tiktok') return fields.ttCaption.trim();
  if (target === 'facebook') {
    return [fields.fbTitle.trim(), fields.fbCaption.trim()].filter(Boolean).join('\n\n');
  }
  return fields.thText.trim();
}

export function buildStudioClipPresetPayload(
  state: StudioProClipFields,
  base: Partial<ClipPreset>,
  srtPath: string | null,
): ClipPreset {
  const resolvedCropMode: VerticalCropMode = state.autoTrackFace
    ? 'crop'
    : (base.crop_mode ?? state.clipCropMode);
  const rawHook =
    base.hook_banner_text !== undefined ? (base.hook_banner_text ?? '') : state.hookBannerText;
  const trimmedHook = rawHook.trim();
  const safeHookSec =
    typeof state.hookBannerSec === 'number' && Number.isFinite(state.hookBannerSec)
      ? Math.min(8, Math.max(1, state.hookBannerSec))
      : 3.2;
  const trimmedOutro = state.outroCtaText.trim();
  const isMontageRender = Boolean(base.montage_segments && base.montage_segments.length >= 2);
  const useCustomKfs =
    !isMontageRender &&
    state.autoTrackFace &&
    resolvedCropMode === 'crop' &&
    state.trackKeyframes.length > 0 &&
    (base.start_sec === undefined || Math.abs(base.start_sec - state.clipStart) < 0.05);
  return {
    id: base.id ?? 'studio-clip',
    label: base.label ?? 'Studio 9:16 Clip',
    start_sec: base.start_sec ?? state.clipStart,
    end_sec: base.end_sec ?? state.clipEnd,
    crop_mode: resolvedCropMode,
    crop_x_offset: base.crop_x_offset ?? state.clipPanX,
    burn_subtitles: state.burnSubtitles && Boolean(srtPath),
    target_lufs: state.targetLufs,
    reason: base.reason ?? 'Desktop Studio export',
    auto_track_face: state.autoTrackFace,
    karaoke_subtitles: state.burnSubtitles && state.karaokeSubtitles,
    subtitle_style: state.subtitleStyle,
    score: base.score ?? null,
    subtitle_font: state.subtitleFont,
    subtitle_position: state.subtitlePosition,
    subtitle_font_size: state.subtitleFontSize,
    subtitle_max_words: state.subtitleMaxWords,
    hook_banner_text: trimmedHook || null,
    hook_banner_sec: safeHookSec,
    show_progress_bar: state.showProgressBar,
    watermark_path: state.watermarkPath.trim() || null,
    watermark_opacity: state.watermarkOpacity,
    watermark_position: state.watermarkPosition,
    outro_cta_text: trimmedOutro || null,
    remove_silence: state.removeSilence,
    silence_threshold_db: state.silenceThresholdDb,
    silence_min_sec: state.silenceMinSec,
    voice_enhance: state.voiceEnhance,
    bgm_path: state.bgmPath.trim() || null,
    bgm_volume: state.bgmVolume,
    split_face_x_offset: state.splitFaceX,
    split_face_y_offset: state.splitFaceY,
    split_face_zoom: state.splitFaceZoom,
    output_fps: state.outputFps,
    hw_encoder: state.hwEncoder,
    custom_track_keyframes: useCustomKfs ? state.trackKeyframes : null,
    montage_segments: base.montage_segments ?? null,
    montage_transition: base.montage_transition ?? null,
    vision_subject_mode: state.visionSubjectMode,
    vision_model_tier: state.visionModelTier,
  };
}

export function buildStudioTargetDispatch(params: {
  target: StudioTarget;
  videoPath: string | null;
  fields: StudioComposerFields;
  config: AppConfig | null | undefined;
  errNoVideo: string;
  errNoThreadsText: string;
}): { payload: PlatformPayload; localVideoPath: string } | { error: string } {
  const { target, videoPath, fields, config, errNoVideo, errNoThreadsText } = params;
  const needsVideo = !(target === 'threads' && !fields.thAttachVideo);
  if (needsVideo && !videoPath) {
    return { error: errNoVideo };
  }

  if (target === 'youtube') {
    const tags = fields.ytTagsText
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean);
    return {
      localVideoPath: videoPath ?? '',
      payload: {
        kind: 'youtube',
        title: fields.ytTitle,
        description: fields.ytDescription,
        tags,
        category_id: config?.youtube_default_category_id ?? '27',
        default_language: config?.default_language ?? 'id',
        privacy_status: fields.ytPrivacy,
        made_for_kids: Boolean(fields.ytMadeForKids),
        contains_synthetic_media: Boolean(fields.ytContainsSyntheticMedia),
        thumbnail_path: fields.ytThumbPath.trim() || null,
        caption_srt_path: fields.ytSrtPath.trim() || null,
        playlist_id: normalizePlaylistId(fields.ytPlaylistId) || null,
        publish_at: null,
        is_short: false,
        related_video_id: null,
        first_comment: fields.ytFirstComment.trim() || null,
      },
    };
  }

  if (target === 'youtube_shorts') {
    const tags = fields.shortsTagsText
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean);
    return {
      localVideoPath: videoPath ?? '',
      payload: {
        kind: 'youtube',
        title: fields.shortsTitle || fields.ytTitle,
        description: fields.shortsDescription || fields.igCaption,
        tags,
        category_id: config?.youtube_default_category_id ?? '27',
        default_language: config?.default_language ?? 'id',
        privacy_status: fields.ytPrivacy,
        made_for_kids: Boolean(fields.ytMadeForKids),
        contains_synthetic_media: Boolean(fields.ytContainsSyntheticMedia),
        thumbnail_path: null,
        caption_srt_path: null,
        playlist_id: normalizePlaylistId(fields.ytPlaylistId) || null,
        publish_at: null,
        is_short: true,
        related_video_id: fields.shortsRelatedVideoId.trim() || null,
        first_comment: fields.shortsFirstComment.trim() || null,
      },
    };
  }

  if (target === 'instagram') {
    return {
      localVideoPath: videoPath ?? '',
      payload: {
        kind: 'instagram',
        caption: fields.igCaption,
        share_to_feed: true,
        cover_url: null,
        thumb_offset_ms: 1500,
        is_trial_reel: Boolean(fields.igIsTrialReel),
        is_ai_generated: Boolean(fields.igIsAiGenerated),
        first_comment: fields.igFirstComment.trim() || null,
      },
    };
  }

  if (target === 'tiktok') {
    return {
      localVideoPath: videoPath ?? '',
      payload: {
        kind: 'tiktok',
        caption: fields.ttCaption,
        post_mode: config?.tiktok_post_mode ?? 'UPLOAD',
        privacy_level: 'PUBLIC_TO_EVERYONE',
        disable_duet: false,
        disable_comment: false,
        disable_stitch: false,
        is_aigc: Boolean(fields.ttIsAigc),
        cover_timestamp_ms: 1500,
      },
    };
  }

  if (target === 'facebook') {
    return {
      localVideoPath: videoPath ?? '',
      payload: {
        kind: 'facebook',
        title: fields.fbTitle,
        description: fields.fbCaption,
        as_reel: fields.fbAsReel,
        scheduled_publish_time: null,
        first_comment: fields.fbFirstComment.trim() || null,
      },
    };
  }

  const parts = splitThreadsChain(fields.thText);
  const mainText = parts[0] ?? fields.thText.trim();
  if (!fields.thAttachVideo && !mainText) {
    return { error: errNoThreadsText };
  }
  const cleanTag = fields.thTopicTag.trim().replace(/^#/, '');
  return {
    localVideoPath: needsVideo ? (videoPath ?? '') : '',
    payload: {
      kind: 'threads',
      text: mainText,
      attach_video: fields.thAttachVideo,
      topic_tag: cleanTag || null,
      reply_control: fields.thReplyControl,
      extra_posts: parts.slice(1),
      is_made_with_ai: fields.thIsMadeWithAi,
    },
  };
}

export function extractTemplateFromStudio(params: {
  id: string;
  name: string;
  activeTarget: StudioTarget;
  composer: StudioComposerFields;
  pro: Pick<
    StudioProClipFields,
    | 'clipCropMode'
    | 'autoTrackFace'
    | 'karaokeSubtitles'
    | 'subtitleStyle'
    | 'subtitleFont'
    | 'subtitlePosition'
    | 'removeSilence'
    | 'voiceEnhance'
    | 'showProgressBar'
    | 'hookBannerText'
    | 'outroCtaText'
  >;
  createdAtIso?: string;
}): ContentTemplate {
  const { id, name, activeTarget, composer, pro, createdAtIso } = params;
  const hookByTarget =
    activeTarget === 'youtube_shorts'
      ? composer.shortsTitle
      : activeTarget === 'youtube'
        ? composer.ytTitle
        : activeTarget === 'facebook'
          ? composer.fbTitle
          : '';
  const captionByTarget =
    activeTarget === 'youtube'
      ? composer.ytDescription
      : activeTarget === 'youtube_shorts'
        ? composer.shortsDescription
        : activeTarget === 'instagram'
          ? composer.igCaption
          : activeTarget === 'tiktok'
            ? composer.ttCaption
            : activeTarget === 'facebook'
              ? composer.fbCaption
              : composer.thText;
  const tagsByTarget =
    activeTarget === 'youtube_shorts'
      ? composer.shortsTagsText
      : activeTarget === 'youtube'
        ? composer.ytTagsText
        : '';
  const firstCommentByTarget =
    activeTarget === 'youtube_shorts'
      ? composer.shortsFirstComment
      : activeTarget === 'youtube'
        ? composer.ytFirstComment
        : activeTarget === 'instagram'
          ? composer.igFirstComment
          : activeTarget === 'facebook'
            ? composer.fbFirstComment
            : '';

  return {
    id,
    name,
    category: activeTarget,
    hook_template: hookByTarget,
    caption_template: captionByTarget,
    hashtags: tagsByTarget,
    first_comment_template: firstCommentByTarget,
    crop_mode: pro.clipCropMode,
    auto_track_face: pro.autoTrackFace,
    karaoke_subtitles: pro.karaokeSubtitles,
    subtitle_style: pro.subtitleStyle,
    subtitle_font: pro.subtitleFont,
    subtitle_position: pro.subtitlePosition,
    remove_silence: pro.removeSilence,
    voice_enhance: pro.voiceEnhance,
    show_progress_bar: pro.showProgressBar,
    hook_banner_text: pro.hookBannerText.trim() || null,
    outro_cta_text: pro.outroCtaText.trim() || null,
    created_at: createdAtIso ?? new Date().toISOString(),
  };
}
