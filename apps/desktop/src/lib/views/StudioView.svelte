<script lang="ts">
  import { onDestroy, onMount, tick } from 'svelte';
  import {
    api,
    buildBrowserPreviewMontagePlans,
    buildBrowserPreviewVisionStatus,
    formatDuration,
    isTauriRuntime,
    mediaUrlFromPath,
    onClipRenderProgress,
    onVisionDownloadProgress,
    onWhisperDownloadProgress,
    openExternalUrl,
    pickAudioFile,
    pickImage,
    pickPath,
    pickProjectFile,
    pickSrtFile,
    pickTextFile,
    saveProjectFileDialog,
    srtToPlainText,
  } from '../api';
  import FloatingToast from '../components/FloatingToast.svelte';
  import Icon from '../components/Icon.svelte';
  import StudioBatchDrawer from '../components/StudioBatchDrawer.svelte';
  import StudioProDrawer from '../components/StudioProDrawer.svelte';
  import StudioWorkflowBar from '../components/StudioWorkflowBar.svelte';
  import SubtitleEditorDrawer from '../components/SubtitleEditorDrawer.svelte';
  import TemplateLibraryDrawer from '../components/TemplateLibraryDrawer.svelte';
  import VerticalFeedPreview from '../components/VerticalFeedPreview.svelte';
  import VideoClipPreview from '../components/VideoClipPreview.svelte';
  import { i18n } from '../i18n/index.svelte';
  import {
    computeMontageDurationSec,
    parseWorkspaceSnapshot,
    reorderMontageSegments,
    requiredVisionModelsFor,
    resolveTargetMediaChoice,
    upsertManualTrackKeyframe,
  } from '../studioWorkspace';
  import type {
    AppConfig,
    AudioPeak,
    ChapterMarker,
    ClipBuilderMode,
    ClipPreset,
    ClipResult,
    ContentTemplate,
    EncoderCapabilities,
    FaceTrackKeyframe,
    MontagePlan,
    MontageSegment,
    Platform,
    PlatformPayload,
    ProjectImport,
    RenderProgressEvent,
    SeoPackage,
    StudioLeftToolTab,
    StudioTarget,
    StudioWorkspaceSnapshot,
    TitleScore,
    VerticalCropMode,
    VisionDownloadProgress,
    VisionStatus,
    WhisperDownloadProgress,
    WhisperStatus,
    WordTimestamp,
  } from '../types';

  interface Props {
    isActive?: boolean;
    config: AppConfig | null;
    whisperStatus: WhisperStatus | null;
    suggestedScheduleLocal: string;
    suggestedScheduleSeq: number;
    trendIdeaTitle: string;
    trendIdeaIsShort: boolean;
    trendIdeaSeq: number;
    onJobCreated: () => Promise<void>;
    onOpenAiSettings: () => void;
  }

  let {
    isActive = true,
    config,
    whisperStatus,
    suggestedScheduleLocal,
    suggestedScheduleSeq,
    trendIdeaTitle,
    trendIdeaIsShort,
    trendIdeaSeq,
    onJobCreated,
    onOpenAiSettings,
  }: Props = $props();

  const studioTargets: readonly StudioTarget[] = [
    'youtube',
    'youtube_shorts',
    'instagram',
    'tiktok',
    'facebook',
    'threads',
  ];

  function targetToPlatform(target: StudioTarget): Platform {
    return target === 'youtube_shorts' ? 'youtube' : target;
  }

  let projectPathInput = $state('');
  let project = $state<ProjectImport | null>(null);
  let recentProjects = $state.raw<ProjectImport[]>([]);
  let seo = $state<SeoPackage | null>(null);
  let activeTarget = $state<StudioTarget>('youtube');
  let previewStageMode = $state<'source' | 'clip'>('source');
  let leftToolTab = $state<StudioLeftToolTab>('clips');
  let selectedPresetId = $state<string | null>(null);
  let publishMediaOverrides = $state<Partial<Record<StudioTarget, string>>>({});
  let videoPreviewRef: VideoClipPreview | null = $state(null);
  let verticalPreviewRef: VerticalFeedPreview | null = $state(null);
  let scheduleLocal = $state('');
  let appliedSlotNotice = $state<string | null>(null);
  let lastAppliedSeq = $state(0);
  let lastAppliedTrendSeq = $state(0);
  let manualFocusCount = $state(0);
  let detectingChaptersBusy = $state(false);
  let saveIndicator = $state<'idle' | 'saving' | 'saved'>('idle');
  let hydratingWorkspace = $state(false);
  let autoSaveTimer: ReturnType<typeof setTimeout> | null = null;
  let lastSavedFingerprint = '';

  // Audio-first vs optional .TXT script source state
  let narrationSource = $state<'none' | 'script_file' | 'whisper_audio'>('none');
  let scriptFileName = $state<string | null>(null);
  let dismissedWhisperPrompt = $state(false);
  let downloadingWhisper = $state(false);
  let whisperProgress = $state<WhisperDownloadProgress | null>(null);
  let unlistenWhisper: (() => void) | null = null;
  let renderProgress = $state<RenderProgressEvent | null>(null);
  let unlistenRender: (() => void) | null = null;
  let encoderCaps = $state<EncoderCapabilities | null>(null);
  let wordTimestamps = $state.raw<WordTimestamp[]>([]);
  let audioPeaks = $state.raw<AudioPeak[]>([]);
  let subtitleEditorOpen = $state(false);

  $effect(() => {
    if (suggestedScheduleLocal && suggestedScheduleSeq > lastAppliedSeq) {
      scheduleLocal = suggestedScheduleLocal;
      lastAppliedSeq = suggestedScheduleSeq;
      appliedSlotNotice = suggestedScheduleLocal.replace('T', ' ');
    }
  });

  $effect(() => {
    if (trendIdeaTitle && trendIdeaSeq > lastAppliedTrendSeq) {
      lastAppliedTrendSeq = trendIdeaSeq;
      if (trendIdeaIsShort) {
        activeTarget = 'youtube_shorts';
        shortsTitle = trendIdeaTitle;
        if (!ytTitle.trim()) ytTitle = trendIdeaTitle;
      } else {
        activeTarget = 'youtube';
        ytTitle = trendIdeaTitle;
      }
      toast = {
        kind: 'ok',
        text: `${i18n.t.trends.useIdeaBtn}: ${trendIdeaTitle}`,
      };
    }
  });

  // Clip controls + opt-in moving face/speaker auto-track + Studio Pro DSP/brand/export options
  let clipStart = $state(0);
  let clipEnd = $state(35);
  let clipCropMode = $state<VerticalCropMode>('pad_blur');
  let clipPanX = $state(0);
  let autoTrackFace = $state(false);
  let trackKeyframes = $state.raw<FaceTrackKeyframe[]>([]);
  let trackEngineUsed = $state<string | null>(null);
  let trackingBusy = $state(false);
  let visionStatus = $state<VisionStatus | null>(null);
  let visionSubjectMode = $state('auto');
  let visionModelTier = $state('light');
  let autoWhisperOnImport = $state(true);
  let downloadingVision = $state(false);
  let deletingVisionModel = $state<string | null>(null);
  let confirmDeleteVisionModel = $state<string | null>(null);
  let visionProgress = $state<VisionDownloadProgress | null>(null);
  let unlistenVision: (() => void) | null = null;
  let manageVisionModels = $state(false);
  let retrackTimer: ReturnType<typeof setTimeout> | null = null;
  let syncedCfgVisionKey = '';

  let clipBuilderMode = $state<ClipBuilderMode>('standalone');
  let montagePlans = $state.raw<MontagePlan[]>([]);
  let selectedMontageId = $state<string | null>(null);
  let montageSegments = $state.raw<MontageSegment[]>([]);
  let montageTransition = $state<'cut' | 'crossfade'>('cut');

  $effect(() => {
    if (!config) return;
    const key = `${config.vision_subject_mode ?? 'auto'}|${config.vision_model_tier ?? 'light'}|${config.auto_whisper_on_import ?? true}`;
    if (key !== syncedCfgVisionKey) {
      syncedCfgVisionKey = key;
      visionSubjectMode = config.vision_subject_mode || 'auto';
      visionModelTier = config.vision_model_tier || 'light';
      autoWhisperOnImport = config.auto_whisper_on_import ?? true;
    }
  });
  let burnSubtitles = $state(true);
  let karaokeSubtitles = $state(true);
  let subtitleStyle = $state<string>('cobalt');
  let subtitleFont = $state('Segoe UI');
  let subtitlePosition = $state('bottom_safe');
  let subtitleFontSize = $state(60);
  let subtitleMaxWords = $state(4);
  let hookBannerText = $state('');
  let hookBannerSec = $state(3.2);
  let outroCtaText = $state('');
  let removeSilence = $state(false);
  let silenceThresholdDb = $state(-34);
  let silenceMinSec = $state(0.65);
  let voiceEnhance = $state(false);
  let bgmPath = $state('');
  let bgmVolume = $state(0.22);
  let targetLufs = $state(-14);
  let showProgressBar = $state(false);
  let watermarkPath = $state('');
  let watermarkOpacity = $state(0.65);
  let watermarkPosition = $state('top_right');
  let splitFaceZoom = $state(1.5);
  let splitFaceX = $state(0);
  let splitFaceY = $state(0);
  let outputFps = $state(30);
  let hwEncoder = $state('auto');
  let renderedClip = $state<ClipResult | null>(null);
  let renderedClips = $state<ClipResult[]>([]);

  // Composer editable fields
  let ytTitle = $state('');
  let ytDescription = $state('');
  let ytTagsText = $state('');
  let ytPlaylistId = $state('');
  let ytThumbPath = $state('');
  let ytSrtPath = $state('');
  let ytFirstComment = $state('');
  let ytPrivacy = $state<'private' | 'unlisted' | 'public'>('public');
  let unlockingPreAudit = $state(false);

  // Dedicated YouTube Shorts composer fields
  let shortsTitle = $state('');
  let shortsDescription = $state('');
  let shortsTagsText = $state('');
  let shortsRelatedVideoId = $state('');
  let shortsFirstComment = $state('');
  let lastPublishedShortId = $state<string | null>(null);

  async function disablePreAuditLock() {
    if (!config) return;
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    unlockingPreAudit = true;
    try {
      await api.saveConfig({ ...config, youtube_audit_locked_private: false });
      await onJobCreated();
      toast = { kind: 'ok', text: i18n.t.studio.ytPrivacyLockDisabledMsg };
    } catch (e) {
      toast = { kind: 'err', text: String(e) };
    } finally {
      unlockingPreAudit = false;
    }
  }

  let igCaption = $state('');
  let igFirstComment = $state('');
  let ttCaption = $state('');
  let fbTitle = $state('');
  let fbCaption = $state('');
  let fbAsReel = $state(true);
  let fbFirstComment = $state('');
  let thText = $state('');
  let thAttachVideo = $state(false);
  let thTopicTag = $state('');
  let thReplyControl = $state('everyone');

  // Reusable Hook / Template library
  let templatesOpen = $state(false);
  let templates = $state<ContentTemplate[]>([]);
  let savingTemplate = $state(false);

  // Batch dispatch & UX state
  let batchOpen = $state(false);
  let batchTargets = $state<Record<StudioTarget, boolean>>({
    youtube: true,
    youtube_shorts: true,
    instagram: true,
    tiktok: true,
    facebook: false,
    threads: true,
  });
  let batchStaggerHours = $state(2);
  let copiedActive = $state(false);
  let copiedTimer: ReturnType<typeof setTimeout> | null = null;
  let aiEnhanced = $state(false);
  let busyAction = $state<
    | 'import'
    | 'whisper'
    | 'ai'
    | 'ai_clips'
    | 'ai_montage'
    | 'render'
    | 'render_batch'
    | 'thumb'
    | 'publish'
    | null
  >(null);
  let activeSchedPreset = $state<'plus2h' | 'tomorrow19' | 'weekend19' | null>(null);

  let titleAudit = $state<TitleScore | null>(null);
  let videoWarnings = $state<string[]>([]);
  let specsCheckedClean = $state(false);
  let busyMessage = $state<string | null>(null);
  let toast = $state<{ kind: 'ok' | 'err'; text: string; showAiLink?: boolean } | null>(null);

  let hasActiveCopy = $derived.by(() => {
    if (activeTarget === 'youtube') {
      return Boolean(ytTitle.trim() || ytDescription.trim() || ytTagsText.trim());
    }
    if (activeTarget === 'youtube_shorts') {
      return Boolean(shortsTitle.trim() || shortsDescription.trim() || shortsTagsText.trim());
    }
    if (activeTarget === 'instagram') return Boolean(igCaption.trim());
    if (activeTarget === 'tiktok') return Boolean(ttCaption.trim());
    if (activeTarget === 'facebook') return Boolean(fbTitle.trim() || fbCaption.trim());
    return Boolean(thText.trim());
  });

  let hasPreparedAssets = $derived(
    Boolean(renderedClip || aiEnhanced || ytSrtPath.trim() || hasActiveCopy),
  );

  let showWhisperSetupBanner = $derived(
    project !== null &&
      narrationSource === 'none' &&
      !whisperStatus?.ready &&
      !dismissedWhisperPrompt,
  );

  let activeOfflineModelSizeMb = $derived.by(() => {
    const models = whisperStatus?.models ?? [];
    const targetId =
      config?.whisper_offline_model || whisperStatus?.active_model_id || 'large-v3-turbo-q5_0';
    return models.find((m) => m.id === targetId)?.size_mb ?? 547;
  });

  let requiredVisionIds = $derived(requiredVisionModelsFor(visionSubjectMode, visionModelTier));
  let activeVisionReady = $derived.by(() => {
    const models = visionStatus?.models ?? [];
    if (models.length === 0) return false;
    return requiredVisionIds.every((id) => models.find((m) => m.id === id)?.installed);
  });
  let activeVisionMissingMb = $derived.by(() => {
    const models = visionStatus?.models ?? [];
    return requiredVisionIds.reduce((sum, id) => {
      const m = models.find((item) => item.id === id);
      return sum + (m && !m.installed ? m.size_mb : 0);
    }, 0);
  });
  let montageTotalSec = $derived(computeMontageDurationSec(montageSegments, montageTransition));

  let activeContextLabel = $derived.by(() => {
    if (narrationSource === 'script_file') {
      return scriptFileName
        ? `${i18n.t.studio.contextScriptTxt} (${scriptFileName})`
        : i18n.t.studio.contextScriptTxt;
    }
    if (narrationSource === 'whisper_audio') return i18n.t.studio.contextWhisperDone;
    if (whisperStatus?.ready) return i18n.t.studio.contextWhisperAuto;
    return i18n.t.studio.contextMetadataOnly;
  });

  $effect(() => {
    if (!isActive) {
      videoPreviewRef?.pause();
      verticalPreviewRef?.pause();
    }
  });

  function buildWorkspacePayload(): Omit<StudioWorkspaceSnapshot, 'saved_at'> | null {
    if (!project) return null;
    return {
      schema_version: 1,
      project_path_input: projectPathInput,
      project,
      seo,
      word_timestamps: wordTimestamps,
      audio_peaks: audioPeaks,
      narration_source: narrationSource,
      script_file_name: scriptFileName,
      ai_enhanced: aiEnhanced,
      rendered_clips: renderedClips,
      active_clip_path: renderedClip?.output_path ?? null,
      selected_preset_id: selectedPresetId,
      publish_media_overrides: publishMediaOverrides,
      active_target: activeTarget,
      preview_stage_mode: previewStageMode,
      left_tool_tab: leftToolTab,
      schedule_local: scheduleLocal,
      clip_builder_mode: clipBuilderMode,
      montage_plans: montagePlans,
      selected_montage_id: selectedMontageId,
      montage_segments: montageSegments,
      montage_transition: montageTransition,
      clip_start: clipStart,
      clip_end: clipEnd,
      clip_crop_mode: clipCropMode,
      clip_pan_x: clipPanX,
      auto_track_face: autoTrackFace,
      track_keyframes: trackKeyframes,
      manual_focus_count: manualFocusCount,
      burn_subtitles: burnSubtitles,
      karaoke_subtitles: karaokeSubtitles,
      subtitle_style: subtitleStyle,
      subtitle_font: subtitleFont,
      subtitle_position: subtitlePosition,
      subtitle_font_size: subtitleFontSize,
      subtitle_max_words: subtitleMaxWords,
      hook_banner_text: hookBannerText,
      hook_banner_sec: hookBannerSec,
      outro_cta_text: outroCtaText,
      remove_silence: removeSilence,
      silence_threshold_db: silenceThresholdDb,
      silence_min_sec: silenceMinSec,
      voice_enhance: voiceEnhance,
      bgm_path: bgmPath,
      bgm_volume: bgmVolume,
      target_lufs: targetLufs,
      show_progress_bar: showProgressBar,
      watermark_path: watermarkPath,
      watermark_opacity: watermarkOpacity,
      watermark_position: watermarkPosition,
      split_face_zoom: splitFaceZoom,
      split_face_x: splitFaceX,
      split_face_y: splitFaceY,
      output_fps: outputFps,
      hw_encoder: hwEncoder,
      yt_title: ytTitle,
      yt_description: ytDescription,
      yt_tags_text: ytTagsText,
      yt_playlist_id: ytPlaylistId,
      yt_thumb_path: ytThumbPath,
      yt_srt_path: ytSrtPath,
      yt_first_comment: ytFirstComment,
      yt_privacy: ytPrivacy,
      shorts_title: shortsTitle,
      shorts_description: shortsDescription,
      shorts_tags_text: shortsTagsText,
      shorts_related_video_id: shortsRelatedVideoId,
      shorts_first_comment: shortsFirstComment,
      last_published_short_id: lastPublishedShortId,
      ig_caption: igCaption,
      ig_first_comment: igFirstComment,
      tt_caption: ttCaption,
      fb_title: fbTitle,
      fb_caption: fbCaption,
      fb_as_reel: fbAsReel,
      fb_first_comment: fbFirstComment,
      th_text: thText,
      th_attach_video: thAttachVideo,
      th_topic_tag: thTopicTag,
      th_reply_control: thReplyControl,
    };
  }

  $effect(() => {
    const payload = buildWorkspacePayload();
    if (!payload || hydratingWorkspace || !isTauriRuntime()) return;
    const fp = JSON.stringify(payload);
    if (fp === lastSavedFingerprint) return;

    saveIndicator = 'saving';
    if (autoSaveTimer) clearTimeout(autoSaveTimer);
    const projectId = payload.project.id;
    autoSaveTimer = setTimeout(() => {
      autoSaveTimer = null;
      const fullJson = JSON.stringify({ ...payload, saved_at: new Date().toISOString() });
      void api
        .saveStudioWorkspace(projectId, fullJson)
        .then(() => {
          lastSavedFingerprint = fp;
          saveIndicator = 'saved';
          recentProjects = [
            payload.project,
            ...recentProjects.filter((rp) => rp.id !== payload.project.id),
          ];
        })
        .catch(() => {
          saveIndicator = 'idle';
        });
    }, 900);
  });

  function formatChapterStamp(sec: number): string {
    const total = Math.max(0, Math.round(sec));
    const h = Math.floor(total / 3600);
    const m = Math.floor((total % 3600) / 60);
    const s = total % 60;
    if (h > 0) {
      return `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
    }
    return `${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
  }

  function buildChaptersBlockText(chapters: ChapterMarker[]): string {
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

  function syncChaptersIntoDescription(chapters: ChapterMarker[], notify = false) {
    if (chapters.length === 0) return;
    const block = buildChaptersBlockText(chapters);
    const header =
      config?.default_language?.toLowerCase() === 'en' || i18n.locale === 'en'
        ? 'Chapters:'
        : 'Daftar Bab:';
    const current = ytDescription.trim();
    const blockPattern = /(?:Daftar Bab:|Chapters:)\s*\r?\n(?:\d{1,2}:\d{2}(?::\d{2})?\s+[^\r\n]+\r?\n?)*/i;
    if (blockPattern.test(current)) {
      ytDescription = current.replace(blockPattern, `${header}\n${block}\n`);
    } else if (!current) {
      ytDescription = `${header}\n${block}`;
    } else {
      ytDescription = `${current}\n\n${header}\n${block}`;
    }
    if (notify) {
      toast = { kind: 'ok', text: i18n.t.studio.chaptersSyncedMsg };
    }
  }

  function resolvedMediaForTarget(target: StudioTarget) {
    return resolveTargetMediaChoice({
      target,
      fbAsReel,
      thAttachVideo,
      project,
      renderedClips,
      activeClip: renderedClip,
      overrides: publishMediaOverrides,
    });
  }

  let activeMediaInfo = $derived(resolvedMediaForTarget(activeTarget));
  let activeVideoPath = $derived(activeMediaInfo.path);
  let ytThumbPreviewUrl = $derived(mediaUrlFromPath(ytThumbPath.trim() || null));

  let activeVerticalCaption = $derived.by(() => {
    if (activeTarget === 'youtube_shorts') return shortsTitle || shortsDescription;
    if (activeTarget === 'instagram') return igCaption;
    if (activeTarget === 'tiktok') return ttCaption;
    if (activeTarget === 'facebook') return fbTitle || fbCaption;
    return shortsTitle || ytTitle || igCaption;
  });

  let thParts = $derived.by(() => {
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
  });

  let thMaxPartLen = $derived(
    thParts.length > 0 ? Math.max(...thParts.map((p) => p.length)) : thText.length,
  );
  let thAnyOver500 = $derived(thMaxPartLen > 500);

  let canPublish = $derived(
    activeTarget === 'threads'
      ? thAttachVideo
        ? Boolean(activeVideoPath)
        : thParts.length > 0
      : Boolean(activeVideoPath),
  );

  let ytTagsUsagePct = $derived(Math.min(100, (ytTagsText.length / 500) * 100));
  let shortsTagsUsagePct = $derived(Math.min(100, (shortsTagsText.length / 500) * 100));

  async function refreshRecentProjects() {
    if (!isTauriRuntime()) return;
    try {
      recentProjects = await api.listProjects();
    } catch {
      // Keep current list on transient SQLite read error
    }
  }

  async function refreshTemplates() {
    if (!isTauriRuntime()) return;
    try {
      templates = await api.listTemplates();
    } catch {
      // Keep current templates on transient SQLite read error
    }
  }

  let activeSampleSubtitleLine = $derived.by(() => {
    const raw = seo?.srt_subtitles ?? '';
    if (!raw.trim()) return '';
    for (const block of raw.replace(/\r\n/g, '\n').split(/\n{2,}/)) {
      const lines = block
        .split('\n')
        .map((l) => l.trim())
        .filter(Boolean);
      const tsIdx = lines.findIndex((l) => l.includes('-->'));
      if (tsIdx >= 0 && lines.length > tsIdx + 1) {
        const text = lines.slice(tsIdx + 1).join(' ').trim();
        if (text) return text;
      }
    }
    return '';
  });

  async function refreshEncoderCapabilities() {
    if (!isTauriRuntime()) return;
    try {
      encoderCaps = await api.detectEncoders();
    } catch {
      // Fall back silently to CPU default
    }
  }

  async function applyWorkspaceSnapshot(snap: StudioWorkspaceSnapshot) {
    hydratingWorkspace = true;
    try {
      await Promise.all([
        authorizeMediaPreview(snap.project.master_video_path),
        authorizeMediaPreview(snap.project.share_video_path),
        authorizeMediaPreview(snap.yt_thumb_path),
        ...(snap.rendered_clips ?? []).flatMap((clip) => [
          authorizeMediaPreview(clip.output_path),
          authorizeMediaPreview(clip.thumbnail_path),
        ]),
      ]);

      project = snap.project;
      projectPathInput = snap.project_path_input ?? snap.project.root_dir;
      seo = snap.seo ?? null;
      wordTimestamps = snap.word_timestamps ?? [];
      audioPeaks = snap.audio_peaks ?? [];
      narrationSource = snap.narration_source ?? 'none';
      scriptFileName = snap.script_file_name ?? null;
      aiEnhanced = Boolean(snap.ai_enhanced);
      renderedClips = snap.rendered_clips ?? [];
      renderedClip =
        renderedClips.find((c) => c.output_path === snap.active_clip_path) ??
        renderedClips[0] ??
        null;
      selectedPresetId = snap.selected_preset_id ?? null;
      publishMediaOverrides = snap.publish_media_overrides ?? {};
      activeTarget = snap.active_target ?? 'youtube';
      previewStageMode =
        snap.preview_stage_mode === 'clip' && renderedClip ? 'clip' : 'source';
      leftToolTab = snap.left_tool_tab ?? 'clips';
      scheduleLocal = snap.schedule_local ?? '';

      clipStart = snap.clip_start ?? 0;
      clipEnd = snap.clip_end ?? Math.min(45, snap.project.probe?.duration_sec ?? 45);
      clipCropMode = snap.clip_crop_mode ?? 'pad_blur';
      clipPanX = snap.clip_pan_x ?? 0;
      autoTrackFace = Boolean(snap.auto_track_face);
      trackKeyframes = snap.track_keyframes ?? [];
      trackEngineUsed = null;
      manualFocusCount = snap.manual_focus_count ?? 0;
      clipBuilderMode = snap.clip_builder_mode === 'montage' ? 'montage' : 'standalone';
      montagePlans = snap.montage_plans ?? [];
      selectedMontageId = snap.selected_montage_id ?? null;
      montageSegments = snap.montage_segments ?? [];
      montageTransition = snap.montage_transition === 'crossfade' ? 'crossfade' : 'cut';
      burnSubtitles = snap.burn_subtitles ?? true;
      karaokeSubtitles = snap.karaoke_subtitles ?? true;
      subtitleStyle = snap.subtitle_style ?? 'cobalt';
      subtitleFont = snap.subtitle_font ?? 'Segoe UI';
      subtitlePosition = snap.subtitle_position ?? 'bottom_safe';
      subtitleFontSize = snap.subtitle_font_size ?? 60;
      subtitleMaxWords = snap.subtitle_max_words ?? 4;
      hookBannerText = snap.hook_banner_text ?? '';
      hookBannerSec = snap.hook_banner_sec ?? 3.2;
      outroCtaText = snap.outro_cta_text ?? '';
      removeSilence = Boolean(snap.remove_silence);
      silenceThresholdDb = snap.silence_threshold_db ?? -34;
      silenceMinSec = snap.silence_min_sec ?? 0.65;
      voiceEnhance = Boolean(snap.voice_enhance);
      bgmPath = snap.bgm_path ?? '';
      bgmVolume = snap.bgm_volume ?? 0.22;
      targetLufs = snap.target_lufs ?? -14;
      showProgressBar = Boolean(snap.show_progress_bar);
      watermarkPath = snap.watermark_path ?? '';
      watermarkOpacity = snap.watermark_opacity ?? 0.65;
      watermarkPosition = snap.watermark_position ?? 'top_right';
      splitFaceZoom = snap.split_face_zoom ?? 1.5;
      splitFaceX = snap.split_face_x ?? 0;
      splitFaceY = snap.split_face_y ?? 0;
      outputFps = snap.output_fps ?? 30;
      hwEncoder = snap.hw_encoder ?? 'auto';

      ytTitle = snap.yt_title ?? '';
      ytDescription = snap.yt_description ?? '';
      ytTagsText = snap.yt_tags_text ?? '';
      ytPlaylistId = snap.yt_playlist_id ?? '';
      ytThumbPath = snap.yt_thumb_path ?? '';
      ytSrtPath = snap.yt_srt_path ?? '';
      ytFirstComment = snap.yt_first_comment ?? '';
      ytPrivacy = snap.yt_privacy ?? 'public';

      shortsTitle = snap.shorts_title ?? '';
      shortsDescription = snap.shorts_description ?? '';
      shortsTagsText = snap.shorts_tags_text ?? '';
      shortsRelatedVideoId = snap.shorts_related_video_id ?? '';
      shortsFirstComment = snap.shorts_first_comment ?? '';
      lastPublishedShortId = snap.last_published_short_id ?? null;

      igCaption = snap.ig_caption ?? '';
      igFirstComment = snap.ig_first_comment ?? '';
      ttCaption = snap.tt_caption ?? '';
      fbTitle = snap.fb_title ?? '';
      fbCaption = snap.fb_caption ?? '';
      fbAsReel = snap.fb_as_reel ?? true;
      fbFirstComment = snap.fb_first_comment ?? '';
      thText = snap.th_text ?? '';
      thAttachVideo = Boolean(snap.th_attach_video);
      thTopicTag = snap.th_topic_tag ?? '';
      thReplyControl = snap.th_reply_control ?? 'everyone';

      subtitleEditorOpen = false;
      videoWarnings = [];
      specsCheckedClean = false;
      dismissedWhisperPrompt = narrationSource !== 'none';

      const freshPayload = buildWorkspacePayload();
      lastSavedFingerprint = freshPayload ? JSON.stringify(freshPayload) : '';
      saveIndicator = 'saved';
    } finally {
      hydratingWorkspace = false;
    }
    void runTitleLint();
  }

  onMount(async () => {
    void refreshRecentProjects();
    void refreshTemplates();
    void refreshEncoderCapabilities();
    unlistenWhisper = await onWhisperDownloadProgress((p) => {
      whisperProgress = p;
    });
    unlistenRender = await onClipRenderProgress((p) => {
      renderProgress = p;
    });
    unlistenVision = await onVisionDownloadProgress((p) => {
      visionProgress = p;
    });
    if (isTauriRuntime()) {
      try {
        visionStatus = await api.getVisionStatus();
      } catch {
        // Non-fatal if vision catalog status check fails on mount
      }
    } else {
      visionStatus = buildBrowserPreviewVisionStatus(visionSubjectMode, visionModelTier);
    }
    if (isTauriRuntime()) {
      try {
        const savedRaw = await api.loadStudioWorkspace(null);
        if (savedRaw && !project) {
          const snap = parseWorkspaceSnapshot(savedRaw);
          if (snap) {
            await applyWorkspaceSnapshot(snap);
          }
        }
      } catch {
        // Non-fatal if no previous workspace exists yet
      }
    }
  });

  onDestroy(() => {
    unlistenWhisper?.();
    unlistenRender?.();
    unlistenVision?.();
    if (copiedTimer) clearTimeout(copiedTimer);
    if (autoSaveTimer) clearTimeout(autoSaveTimer);
    if (retrackTimer) clearTimeout(retrackTimer);
  });

  async function authorizeMediaPreview(path?: string | null) {
    const trimmed = path?.trim();
    if (!trimmed || !isTauriRuntime()) return;
    try {
      await api.allowMediaPreview(trimmed);
    } catch {
      // Ignore if file no longer exists or is outside allowed media extensions
    }
  }

  async function activateProject(imported: ProjectImport, noticePrefix: string) {
    hydratingWorkspace = true;
    try {
      await Promise.all([
        authorizeMediaPreview(imported.master_video_path),
        authorizeMediaPreview(imported.share_video_path),
      ]);
      project = imported;
      projectPathInput = imported.root_dir;
      renderedClip = null;
      renderedClips = [];
      selectedPresetId = null;
      publishMediaOverrides = {};
      previewStageMode = 'source';
      leftToolTab = 'clips';
      trackKeyframes = [];
      trackEngineUsed = null;
      manualFocusCount = 0;
      clipBuilderMode = 'standalone';
      montagePlans = [];
      selectedMontageId = null;
      montageSegments = [];
      montageTransition = 'cut';
      wordTimestamps = [];
      audioPeaks = [];
      subtitleEditorOpen = false;
      lastPublishedShortId = null;
      ytThumbPath = '';
      ytSrtPath = '';
      ytPlaylistId = '';
      ytFirstComment = '';
      shortsFirstComment = '';
      igFirstComment = '';
      fbFirstComment = '';
      appliedSlotNotice = null;
      activeSchedPreset = null;
      videoWarnings = [];
      specsCheckedClean = false;
      dismissedWhisperPrompt = false;
      aiEnhanced = false;

      if (imported.narration_text.trim().length > 0) {
        narrationSource = 'script_file';
        scriptFileName = null;
      } else {
        narrationSource = 'none';
        scriptFileName = null;
      }

      const generated = await api.generateSeo(imported);
      applySeo(generated);

      if (imported.recommended_clips.length > 0) {
        selectPreset(imported.recommended_clips[0], false);
      } else if (imported.probe) {
        clipStart = 0;
        clipEnd = Math.min(45, imported.probe.duration_sec);
      }
      lastSavedFingerprint = '';
      saveIndicator = 'idle';
    } finally {
      hydratingWorkspace = false;
    }

    toast = {
      kind: 'ok',
      text: `${noticePrefix} '${imported.name}' (${imported.chapters.length} ${i18n.t.studio.chaptersWord}, ${imported.recommended_clips.length} ${i18n.t.studio.clipsWord}).`,
    };

    // Scan vocal energy peaks quietly in the background so timeline highlight markers appear.
    const mediaSrc = imported.master_video_path ?? imported.share_video_path;
    if (mediaSrc && isTauriRuntime()) {
      void api
        .detectAudioPeaks(mediaSrc)
        .then((peaks) => {
          if (project?.id === imported.id) {
            audioPeaks = peaks;
          }
        })
        .catch(() => {});
    }
  }

  async function attachScriptFile() {
    if (!project) {
      toast = { kind: 'err', text: i18n.t.studio.errNoProject };
      return;
    }
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const p = await pickTextFile();
    if (!p) return;
    try {
      const raw = await api.readTextFile(p);
      const isSrt = p.toLowerCase().endsWith('.srt');
      const plain = isSrt ? srtToPlainText(raw) : raw.trim();
      const updatedProject: ProjectImport = { ...project, narration_text: plain };
      project = updatedProject;
      narrationSource = 'script_file';
      scriptFileName = p.split(/[\\/]/).pop() ?? p;
      dismissedWhisperPrompt = true;

      const regenerated = await api.generateSeo(updatedProject);
      if (isSrt) {
        regenerated.srt_subtitles = raw;
        ytSrtPath = p;
      }
      applySeo(regenerated);
      toast = { kind: 'ok', text: `${i18n.t.studio.scriptLoadedMsg} ${scriptFileName}` };
    } catch (err) {
      toast = { kind: 'err', text: String(err) };
    }
  }

  function clearAttachedScript() {
    if (!project) return;
    project = { ...project, narration_text: '' };
    narrationSource = 'none';
    scriptFileName = null;
    dismissedWhisperPrompt = false;
  }

  async function quickDownloadWhisperOffline() {
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const modelId =
      config?.whisper_offline_model || whisperStatus?.active_model_id || 'large-v3-turbo-q5_0';
    downloadingWhisper = true;
    whisperProgress = { stage: 'engine', percent: 0, downloaded_mb: 0, total_mb: 0 };
    toast = null;
    try {
      await api.downloadWhisperOffline(modelId);
      await onJobCreated();
      dismissedWhisperPrompt = true;
      toast = { kind: 'ok', text: i18n.t.settings.whisperDownloadDoneMsg };
    } catch (err) {
      toast = { kind: 'err', text: String(err), showAiLink: true };
    } finally {
      downloadingWhisper = false;
      whisperProgress = null;
    }
  }

  function formatLocalDatetimeInput(d: Date): string {
    const pad = (n: number) => String(n).padStart(2, '0');
    return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
  }

  function applyQuickSchedule(kind: 'plus2h' | 'tomorrow19' | 'weekend19') {
    const target = new Date();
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
    scheduleLocal = formatLocalDatetimeInput(target);
    activeSchedPreset = kind;
  }

  async function importFromPath(path: string) {
    if (!path.trim()) {
      toast = { kind: 'err', text: i18n.t.studio.errNoProject };
      return;
    }
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    busyAction = 'import';
    busyMessage = i18n.t.studio.busyImport;
    toast = null;
    let importedProject: ProjectImport | null = null;
    try {
      const imported = await api.importProject(path.trim());
      importedProject = imported;
      await activateProject(imported, i18n.t.studio.importSuccess);
      await refreshRecentProjects();
    } catch (err) {
      toast = { kind: 'err', text: String(err) };
    } finally {
      busyAction = null;
      busyMessage = null;
    }

    const mediaSrc = importedProject?.master_video_path ?? importedProject?.share_video_path;
    if (importedProject && !importedProject.narration_text.trim() && mediaSrc) {
      let reusedLocal = false;
      try {
        const localSrt = await api.readLocalSrtIfExists(importedProject.root_dir, mediaSrc);
        if (localSrt && localSrt.srt.trim()) {
          const plain = srtToPlainText(localSrt.srt);
          let updatedProject: ProjectImport = { ...importedProject, narration_text: plain };
          const regenerated = await api.generateSeo(updatedProject);
          regenerated.srt_subtitles = localSrt.srt;
          project = updatedProject;
          wordTimestamps = localSrt.words;
          ytSrtPath = localSrt.path;
          narrationSource = 'whisper_audio';
          dismissedWhisperPrompt = true;
          applySeo(regenerated);
          if (updatedProject.chapters.length <= 1) {
            try {
              updatedProject = await detectAndApplyChapters(updatedProject, localSrt.srt, false);
            } catch {
              // Chapter auto-detect is non-fatal when reusing local .SRT
            }
          }
          const baseName = localSrt.path.split(/[\\/]/).pop() ?? localSrt.path;
          toast = {
            kind: 'ok',
            text: `${i18n.t.studio.autoWhisperReusedSrtMsg} ${baseName}`,
          };
          reusedLocal = true;
        }
      } catch {
        // Non-fatal local .SRT lookup failure; fall through to Auto-Whisper check
      }

      if (!reusedLocal && autoWhisperOnImport && whisperStatus?.ready) {
        await runWhisperTranscribe();
      }
    }
  }

  async function resumeProject(saved: ProjectImport) {
    if (!isTauriRuntime()) return;
    busyAction = 'import';
    busyMessage = i18n.t.studio.busyImport;
    toast = null;
    try {
      const savedRaw = await api.loadStudioWorkspace(saved.id).catch(() => null);
      const snap = savedRaw ? parseWorkspaceSnapshot(savedRaw) : null;
      if (snap) {
        await applyWorkspaceSnapshot(snap);
        toast = {
          kind: 'ok',
          text: `${i18n.t.studio.projectFileLoadedMsg} '${snap.project.name}' (${snap.project.chapters.length} ${i18n.t.studio.chaptersWord}, ${snap.rendered_clips?.length ?? 0} MP4).`,
        };
      } else {
        await activateProject(saved, i18n.t.studio.importSuccess);
      }
    } catch (err) {
      toast = { kind: 'err', text: String(err) };
    } finally {
      busyAction = null;
      busyMessage = null;
    }
  }

  async function saveProjectFile() {
    const payload = buildWorkspacePayload();
    if (!payload) {
      toast = { kind: 'err', text: i18n.t.studio.errNoProject };
      return;
    }
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    try {
      const outPath = await saveProjectFileDialog(payload.project.name);
      if (!outPath) return;
      const fullJson = JSON.stringify({ ...payload, saved_at: new Date().toISOString() });
      const savedPath = await api.saveProjectFile(outPath, fullJson);
      await api.saveStudioWorkspace(payload.project.id, fullJson);
      lastSavedFingerprint = JSON.stringify(payload);
      saveIndicator = 'saved';
      toast = { kind: 'ok', text: `${i18n.t.studio.projectFileSavedMsg} ${savedPath}` };
    } catch (err) {
      toast = { kind: 'err', text: String(err) };
    }
  }

  async function openProjectFile() {
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    try {
      const filePath = await pickProjectFile();
      if (!filePath) return;
      const raw = await api.loadProjectFile(filePath);
      const snap = parseWorkspaceSnapshot(raw);
      if (!snap) {
        toast = { kind: 'err', text: 'Invalid .kanalcast project structure.' };
        return;
      }
      await applyWorkspaceSnapshot(snap);
      await refreshRecentProjects();
      toast = {
        kind: 'ok',
        text: `${i18n.t.studio.projectFileLoadedMsg} '${snap.project.name}'`,
      };
    } catch (err) {
      toast = { kind: 'err', text: String(err) };
    }
  }

  async function removeRecentProject(id: string) {
    if (!isTauriRuntime()) return;
    try {
      await api.deleteProject(id);
      recentProjects = recentProjects.filter((p) => p.id !== id);
      if (project?.id === id) {
        project = null;
      }
    } catch (err) {
      toast = { kind: 'err', text: String(err) };
    }
  }

  function applySeo(pkg: SeoPackage) {
    seo = pkg;
    ytTitle = pkg.primary_title;
    ytDescription = pkg.youtube_description;
    ytTagsText = pkg.youtube_tags.join(', ');
    shortsTitle = pkg.primary_title.includes('#Shorts')
      ? pkg.primary_title.slice(0, 100)
      : `${pkg.primary_title.slice(0, 91)} #Shorts`;
    shortsDescription = pkg.instagram_caption.includes('#Shorts')
      ? pkg.instagram_caption
      : `${pkg.instagram_caption}\n\n#Shorts`;
    shortsTagsText = pkg.youtube_tags.join(', ');
    igCaption = pkg.instagram_caption;
    ttCaption = pkg.tiktok_caption;
    fbTitle = pkg.primary_title;
    fbCaption = pkg.facebook_caption;
    thText = pkg.threads_post ?? '';
    if (pkg.title_variants.length > 0) {
      titleAudit = pkg.title_variants[0];
    }
  }

  async function selectPreset(preset: ClipPreset, autoPlay = false) {
    selectedPresetId = preset.id;
    clipStart = Math.round(preset.start_sec * 10) / 10;
    clipEnd = Math.round(preset.end_sec * 10) / 10;
    clipPanX = preset.crop_x_offset;
    burnSubtitles = preset.burn_subtitles;
    if (preset.auto_track_face === true || autoTrackFace) {
      autoTrackFace = true;
      clipCropMode = 'crop';
    } else {
      clipCropMode = preset.crop_mode;
    }
    if (preset.karaoke_subtitles !== undefined) {
      karaokeSubtitles = preset.karaoke_subtitles;
    }
    if (preset.subtitle_style) {
      subtitleStyle = preset.subtitle_style;
    }
    if (preset.hook_banner_text !== undefined && preset.hook_banner_text !== null) {
      hookBannerText = preset.hook_banner_text;
    }
    trackKeyframes = [];
    manualFocusCount = 0;

    if (autoPlay) {
      verticalPreviewRef?.pause();
      previewStageMode = 'source';
      await tick();
      videoPreviewRef?.playSegment(clipStart, clipEnd);
      if (
        autoTrackFace &&
        isTauriRuntime() &&
        (project?.master_video_path || project?.share_video_path)
      ) {
        void runFaceTrackPreview();
      }
    }
  }

  function persistStudioQuickConfig(patch: Partial<AppConfig>) {
    if (patch.vision_subject_mode !== undefined) {
      visionSubjectMode = patch.vision_subject_mode;
    }
    if (patch.vision_model_tier !== undefined) {
      visionModelTier = patch.vision_model_tier;
    }
    if (patch.auto_whisper_on_import !== undefined) {
      autoWhisperOnImport = patch.auto_whisper_on_import;
    }
    if (!isTauriRuntime()) {
      visionStatus = buildBrowserPreviewVisionStatus(visionSubjectMode, visionModelTier);
      return;
    }
    if (!config) return;
    const nextCfg: AppConfig = {
      ...config,
      ...patch,
    };
    void api
      .saveConfig(nextCfg)
      .then(async () => {
        try {
          visionStatus = await api.getVisionStatus();
        } catch {
          // Non-fatal vision status refresh failure
        }
        await onJobCreated();
      })
      .catch(() => {});
  }

  function scheduleRetrackPreview() {
    if (!autoTrackFace || !isTauriRuntime()) return;
    if (!(project?.master_video_path || project?.share_video_path)) return;
    if (retrackTimer) clearTimeout(retrackTimer);
    retrackTimer = setTimeout(() => {
      retrackTimer = null;
      if (autoTrackFace && !trackingBusy) {
        void runFaceTrackPreview();
      }
    }, 450);
  }

  function handleCropChange(mode: VerticalCropMode, offset: number) {
    clipCropMode = mode;
    clipPanX = offset;
    if (mode !== 'crop' && autoTrackFace) {
      autoTrackFace = false;
      trackKeyframes = [];
      trackEngineUsed = null;
      manualFocusCount = 0;
    }
  }

  function handleToggleAutoTrack(enabled: boolean) {
    autoTrackFace = enabled;
    manualFocusCount = 0;
    if (enabled) {
      clipCropMode = 'crop';
      previewStageMode = 'source';
      videoPreviewRef?.seekTo(clipStart);
      if (
        isTauriRuntime() &&
        (project?.master_video_path || project?.share_video_path)
      ) {
        void runFaceTrackPreview();
      }
    } else {
      trackKeyframes = [];
      trackEngineUsed = null;
    }
  }

  function handleManualFocusClick(clipRelSec: number, centerXNorm: number) {
    trackKeyframes = upsertManualTrackKeyframe(
      trackKeyframes,
      clipRelSec,
      centerXNorm,
      Math.max(1, clipEnd - clipStart),
    );
    manualFocusCount += 1;
  }

  function handleResetManualFocus() {
    manualFocusCount = 0;
    trackKeyframes = [];
    if (autoTrackFace && isTauriRuntime()) {
      void runFaceTrackPreview();
    }
  }

  async function detectAndApplyChapters(
    targetProject: ProjectImport,
    srtText: string,
    forceSyncDescription: boolean,
  ): Promise<ProjectImport> {
    if (!srtText.trim() || !isTauriRuntime()) return targetProject;
    const detected = await api.detectChapters(targetProject, srtText);
    if (detected.length >= 2) {
      const updated = { ...targetProject, chapters: detected };
      project = updated;
      const hasPlaceholder =
        ytDescription.includes('00:00 Pembukaan') ||
        ytDescription.includes('00:00 Introduction');
      if (forceSyncDescription || hasPlaceholder || !aiEnhanced) {
        syncChaptersIntoDescription(detected, false);
      }
      return updated;
    }
    return targetProject;
  }

  async function runDetectChapters() {
    if (!project) {
      toast = { kind: 'err', text: i18n.t.studio.errNoProject };
      return;
    }
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    let srt = seo?.srt_subtitles.trim() ?? '';
    if (!srt && ytSrtPath.trim()) {
      try {
        srt = (await api.readTextFile(ytSrtPath.trim())).trim();
        if (seo && srt) seo = { ...seo, srt_subtitles: srt };
      } catch {
        // Ignore if file missing
      }
    }
    if (!srt) {
      toast = { kind: 'err', text: i18n.t.studio.errNoSrt };
      return;
    }
    detectingChaptersBusy = true;
    toast = null;
    try {
      const updated = await detectAndApplyChapters(project, srt, true);
      toast = {
        kind: 'ok',
        text: `${i18n.t.studio.chaptersDetectedMsg} ${updated.chapters.length} ${i18n.t.studio.chaptersUnit.toLowerCase()}.`,
      };
    } catch (err) {
      toast = { kind: 'err', text: String(err) };
    } finally {
      detectingChaptersBusy = false;
    }
  }

  async function runFaceTrackPreview() {
    const src = project?.master_video_path ?? project?.share_video_path;
    if (!src) {
      toast = { kind: 'err', text: i18n.t.studio.errNoProject };
      return;
    }
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    trackingBusy = true;
    manualFocusCount = 0;
    toast = null;
    try {
      const res = await api.analyzeFaceTrack(
        src,
        clipStart,
        clipEnd,
        visionSubjectMode,
        visionModelTier,
      );
      trackKeyframes = res.keyframes;
      trackEngineUsed = res.engine_used ?? null;
      const engNote = res.engine_used ? ` [${res.engine_used}]` : '';
      toast = {
        kind: 'ok',
        text: `${i18n.t.studio.trackReadyMsg} ${res.keyframes.length} keyframe (${res.face_frames}/${res.frames_analyzed} frame)${engNote}.`,
      };
    } catch (err) {
      toast = { kind: 'err', text: String(err) };
    } finally {
      trackingBusy = false;
    }
  }

  async function handleStudioDownloadVisionPack() {
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    downloadingVision = true;
    visionProgress = {
      model_id: requiredVisionIds[0] ?? 'yunet_face',
      stage: 'download',
      percent: 0,
      downloaded_mb: 0,
      total_mb: activeVisionMissingMb,
    };
    toast = null;
    try {
      visionStatus = await api.downloadVisionPack(visionSubjectMode, visionModelTier);
      await onJobCreated();
      toast = { kind: 'ok', text: i18n.t.studio.visionDownloadDoneMsg };
      if (autoTrackFace) {
        void runFaceTrackPreview();
      }
    } catch (err) {
      toast = { kind: 'err', text: String(err) };
    } finally {
      downloadingVision = false;
      visionProgress = null;
    }
  }

  async function handleStudioDeleteVisionModel(modelId: string) {
    if (confirmDeleteVisionModel !== modelId) {
      confirmDeleteVisionModel = modelId;
      return;
    }
    confirmDeleteVisionModel = null;
    if (!isTauriRuntime()) return;
    deletingVisionModel = modelId;
    toast = null;
    try {
      visionStatus = await api.deleteVisionModel(modelId);
    } catch (err) {
      toast = { kind: 'err', text: String(err) };
    } finally {
      deletingVisionModel = null;
    }
  }

  function selectMontagePlan(plan: MontagePlan) {
    selectedMontageId = plan.id;
    montageSegments = plan.segments.map((s) => ({ ...s }));
    montageTransition = plan.transition === 'crossfade' ? 'crossfade' : 'cut';
    if (plan.segments.length > 0) {
      clipStart = plan.segments[0].start_sec;
      clipEnd = plan.segments[0].end_sec;
    }
  }

  function addCurrentRangeToMontage() {
    if (clipEnd <= clipStart + 0.5) return;
    const nextSeg: MontageSegment = {
      start_sec: Math.round(clipStart * 10) / 10,
      end_sec: Math.round(clipEnd * 10) / 10,
      role: `${i18n.t.studio.montageCustomRole} ${montageSegments.length + 1}`,
      note: `${formatDuration(clipStart)} - ${formatDuration(clipEnd)}`,
    };
    montageSegments = [...montageSegments, nextSeg];
    if (!selectedMontageId) selectedMontageId = 'montage-custom';
  }

  function moveMontageSegment(index: number, delta: number) {
    montageSegments = reorderMontageSegments(montageSegments, index, index + delta);
  }

  function removeMontageSegment(index: number) {
    montageSegments = montageSegments.filter((_, idx) => idx !== index);
  }

  async function previewMontagePlayback() {
    if (montageSegments.length === 0) return;
    verticalPreviewRef?.pause();
    previewStageMode = 'source';
    await tick();
    videoPreviewRef?.playMontage(montageSegments);
  }

  async function runAiHighlightMontages() {
    if (!isTauriRuntime()) {
      const demoPlans = buildBrowserPreviewMontagePlans(project?.probe?.duration_sec ?? 300);
      montagePlans = demoPlans;
      if (demoPlans.length > 0) {
        selectMontagePlan(demoPlans[0]);
      }
      toast = {
        kind: 'ok',
        text: `${i18n.t.studio.montagePlansSuccess} ${demoPlans.length}`,
      };
      return;
    }
    if (!project) {
      toast = { kind: 'err', text: i18n.t.studio.errNoProject };
      return;
    }
    busyAction = 'ai_montage';
    toast = null;
    try {
      let currentProject = project;
      let currentSrt = seo?.srt_subtitles ?? '';
      const src = currentProject.master_video_path ?? currentProject.share_video_path;
      if (!hasTimedSrtCues(currentSrt) && whisperStatus?.ready && src) {
        busyMessage = i18n.t.studio.busyAiClipsWhisper;
        const srtPath = `${currentProject.root_dir || '.'}/kanalcast_exports/subtitles_whisper.srt`;
        const tr = await api.transcribeVideoDetailed(src, srtPath);
        currentSrt = tr.srt;
        wordTimestamps = tr.words;
        ytSrtPath = srtPath;
        if (seo) {
          seo = { ...seo, srt_subtitles: tr.srt };
        }
        if (narrationSource !== 'script_file') {
          currentProject = { ...currentProject, narration_text: srtToPlainText(tr.srt) };
          project = currentProject;
          narrationSource = 'whisper_audio';
          dismissedWhisperPrompt = true;
        }
        if (currentProject.chapters.length <= 1) {
          currentProject = await detectAndApplyChapters(currentProject, tr.srt, false);
        }
      }
      busyMessage = i18n.t.studio.busyAiMontage;
      const plans = await api.detectAiMontages(currentProject, currentSrt);
      montagePlans = plans;
      if (plans.length > 0) {
        selectMontagePlan(plans[0]);
      }
      toast = {
        kind: 'ok',
        text: `${i18n.t.studio.montagePlansSuccess} ${plans.length}`,
      };
    } catch (err) {
      toast = { kind: 'err', text: String(err), showAiLink: true };
    } finally {
      busyAction = null;
      busyMessage = null;
    }
  }

  async function renderHighlightMontage() {
    if (montageSegments.length < 2) {
      toast = { kind: 'err', text: i18n.t.studio.montageMinTwoWarn };
      return;
    }
    const activePlan = montagePlans.find((p) => p.id === selectedMontageId);
    await renderVerticalClip({
      id: activePlan?.id ?? 'montage-custom',
      label: activePlan?.label ?? 'Highlight Montage 9:16',
      start_sec: montageSegments[0].start_sec,
      end_sec: montageSegments[montageSegments.length - 1].end_sec,
      reason: activePlan?.reason ?? 'Highlight Montage 9:16',
      montage_segments: montageSegments,
      montage_transition: montageTransition,
    });
  }

  function hasTimedSrtCues(raw: string | undefined | null): boolean {
    return Boolean(raw && raw.includes('-->'));
  }

  async function runAiAutoClip() {
    if (!project) {
      toast = { kind: 'err', text: i18n.t.studio.errNoProject };
      return;
    }
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    busyAction = 'ai_clips';
    toast = null;
    try {
      let currentProject = project;
      let currentSrt = seo?.srt_subtitles ?? '';

      // Automatically transcribe audio via Whisper first if no timed .SRT cues exist yet.
      const src = currentProject.master_video_path ?? currentProject.share_video_path;
      if (!hasTimedSrtCues(currentSrt) && whisperStatus?.ready && src) {
        busyMessage = i18n.t.studio.busyAiClipsWhisper;
        const srtPath = `${currentProject.root_dir || '.'}/kanalcast_exports/subtitles_whisper.srt`;
        const tr = await api.transcribeVideoDetailed(src, srtPath);
        currentSrt = tr.srt;
        wordTimestamps = tr.words;
        ytSrtPath = srtPath;
        if (seo) {
          seo = { ...seo, srt_subtitles: tr.srt };
        }
        if (narrationSource !== 'script_file') {
          currentProject = { ...currentProject, narration_text: srtToPlainText(tr.srt) };
          project = currentProject;
          narrationSource = 'whisper_audio';
        }
        if (currentProject.chapters.length <= 1) {
          currentProject = await detectAndApplyChapters(currentProject, tr.srt, false);
        }
      }

      busyMessage = i18n.t.studio.busyAiClips;
      const clips = await api.detectAiViralClips(currentProject, currentSrt);
      project = { ...currentProject, recommended_clips: clips };
      if (clips.length > 0) {
        selectPreset(clips[0], false);
      }
      toast = {
        kind: 'ok',
        text: `${i18n.t.studio.aiClipsSuccess} ${clips.length} ${i18n.t.studio.clipsWord}.`,
      };
    } catch (err) {
      toast = { kind: 'err', text: String(err), showAiLink: true };
    } finally {
      busyAction = null;
      busyMessage = null;
    }
  }

  async function browseFolder() {
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const p = await pickPath(true);
    if (p) await importFromPath(p);
  }

  async function browseVideo() {
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const p = await pickPath(false);
    if (p) await importFromPath(p);
  }

  async function browseThumb() {
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const img = await pickImage();
    if (img) {
      await authorizeMediaPreview(img);
      ytThumbPath = img;
    }
  }

  async function browseSrt() {
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const srt = await pickSrtFile();
    if (srt) {
      ytSrtPath = srt;
    }
  }

  function normalizePlaylistId(raw: string): string {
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

  async function captureFrameAsThumbnail(timestampSec: number) {
    const src = project?.master_video_path ?? project?.share_video_path;
    if (!src) {
      toast = { kind: 'err', text: i18n.t.studio.errNoProject };
      return;
    }
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    busyAction = 'thumb';
    busyMessage = i18n.t.studio.busyThumb;
    toast = null;
    try {
      const stamp = Math.max(0, Math.floor(timestampSec));
      const outPath = `${project?.root_dir || '.'}/kanalcast_exports/thumb_${stamp}s.jpg`;
      const saved = await api.captureThumbnail(src, outPath, timestampSec);
      ytThumbPath = saved;
      toast = { kind: 'ok', text: `${i18n.t.studio.thumbCapturedMsg} ${saved}` };
    } catch (err) {
      toast = { kind: 'err', text: String(err) };
    } finally {
      busyAction = null;
      busyMessage = null;
    }
  }

  async function runWhisperTranscribe() {
    const src = project?.master_video_path ?? project?.share_video_path;
    if (!src) {
      toast = { kind: 'err', text: i18n.t.studio.errNoProject };
      return;
    }
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    busyAction = 'whisper';
    busyMessage = i18n.t.studio.busyWhisper;
    toast = null;
    try {
      const srtPath = `${project?.root_dir || '.'}/kanalcast_exports/subtitles_whisper.srt`;
      const tr = await api.transcribeVideoDetailed(src, srtPath);
      wordTimestamps = tr.words;
      if (seo) {
        seo = { ...seo, srt_subtitles: tr.srt };
      }
      if (project && narrationSource !== 'script_file') {
        project = { ...project, narration_text: srtToPlainText(tr.srt) };
        narrationSource = 'whisper_audio';
      }
      ytSrtPath = srtPath;
      let extraChapNote = '';
      if (project && project.chapters.length <= 1) {
        try {
          const updated = await detectAndApplyChapters(project, tr.srt, false);
          if (updated.chapters.length >= 2) {
            extraChapNote = ` · ${updated.chapters.length} ${i18n.t.studio.chaptersWord}`;
          }
        } catch {
          // Chapter auto-detect is non-fatal after Whisper completes
        }
      }
      const wordNote = tr.words.length > 0 ? ` · ${tr.words.length} word-timestamps` : '';
      toast = {
        kind: 'ok',
        text: `${i18n.t.studio.whisperSuccess}${wordNote}${extraChapNote} (${srtPath})`,
      };
    } catch (err) {
      toast = { kind: 'err', text: String(err), showAiLink: true };
    } finally {
      busyAction = null;
      busyMessage = null;
    }
  }

  async function saveEditedSrt(nextSrt: string) {
    if (seo) {
      seo = { ...seo, srt_subtitles: nextSrt };
    }
    if (project && narrationSource !== 'script_file') {
      project = { ...project, narration_text: srtToPlainText(nextSrt) };
    }
    if (isTauriRuntime()) {
      const targetPath =
        ytSrtPath.trim() || `${project?.root_dir || '.'}/kanalcast_exports/subtitles_edited.srt`;
      await api.writeSrt(targetPath, nextSrt);
      ytSrtPath = targetPath;
    }
    subtitleEditorOpen = false;
    toast = { kind: 'ok', text: i18n.t.studio.subtitleEditorSavedMsg };
  }

  async function pickBgmFile() {
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const p = await pickAudioFile();
    if (p) bgmPath = p;
  }

  async function pickWatermarkFile() {
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const p = await pickImage();
    if (p) watermarkPath = p;
  }

  async function openRenderedFolder(path: string) {
    if (!isTauriRuntime()) return;
    try {
      await api.revealInFolder(path);
    } catch (err) {
      toast = { kind: 'err', text: String(err) };
    }
  }

  async function exportSrtOnly() {
    const content = seo?.srt_subtitles.trim() ?? '';
    if (!content) {
      toast = { kind: 'err', text: i18n.t.studio.errNoSrt };
      return;
    }
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    try {
      const srtPath = `${project?.root_dir || '.'}/kanalcast_exports/subtitles.srt`;
      const saved = await api.writeSrt(srtPath, content);
      ytSrtPath = saved;
      toast = { kind: 'ok', text: `${i18n.t.studio.exportSrtSuccess} ${saved}` };
    } catch (err) {
      toast = { kind: 'err', text: String(err) };
    }
  }

  async function copyActivePlatformCopy() {
    let text = '';
    if (activeTarget === 'youtube') {
      text = [
        ytTitle.trim(),
        ytDescription.trim(),
        ytTagsText.trim() ? `Tags: ${ytTagsText.trim()}` : '',
      ]
        .filter(Boolean)
        .join('\n\n');
    } else if (activeTarget === 'youtube_shorts') {
      text = [
        shortsTitle.trim(),
        shortsDescription.trim(),
        shortsTagsText.trim() ? `Tags: ${shortsTagsText.trim()}` : '',
      ]
        .filter(Boolean)
        .join('\n\n');
    } else if (activeTarget === 'instagram') {
      text = igCaption.trim();
    } else if (activeTarget === 'tiktok') {
      text = ttCaption.trim();
    } else if (activeTarget === 'facebook') {
      text = [fbTitle.trim(), fbCaption.trim()].filter(Boolean).join('\n\n');
    } else {
      text = thText.trim();
    }
    if (!text) return;
    try {
      await navigator.clipboard.writeText(text);
      copiedActive = true;
      if (copiedTimer) clearTimeout(copiedTimer);
      copiedTimer = setTimeout(() => {
        copiedActive = false;
        copiedTimer = null;
      }, 2000);
    } catch (err) {
      toast = { kind: 'err', text: String(err) };
    }
  }

  function appendThreadReply() {
    const trimmed = thText.trimEnd();
    thText = trimmed ? `${trimmed}\n---\n` : '\n---\n';
  }

  async function runTitleLint() {
    if (!ytTitle.trim() || !isTauriRuntime()) return;
    try {
      titleAudit = await api.lintTitle(ytTitle);
    } catch {
      // ignore transient lint error
    }
  }

  async function runAiEnhance() {
    if (!project || !seo) return;
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }

    busyAction = 'ai';
    toast = null;
    try {
      let currentProject = project;
      let currentSeo = seo;

      const src = currentProject.master_video_path ?? currentProject.share_video_path;
      if (narrationSource === 'none' && whisperStatus?.ready && src) {
        busyMessage = i18n.t.studio.busyAutoWhisper;
        const srtPath = `${currentProject.root_dir || '.'}/kanalcast_exports/subtitles_whisper.srt`;
        const tr = await api.transcribeVideoDetailed(src, srtPath);
        wordTimestamps = tr.words;
        ytSrtPath = srtPath;
        currentSeo = { ...currentSeo, srt_subtitles: tr.srt };
        currentProject = { ...currentProject, narration_text: srtToPlainText(tr.srt) };
        project = currentProject;
        seo = currentSeo;
        narrationSource = 'whisper_audio';
      }

      busyMessage = i18n.t.studio.busyAi;
      const enhanced = await api.enhanceSeoAi(currentProject, currentSeo);
      if (enhanced.chapters && enhanced.chapters.length >= 2) {
        project = { ...currentProject, chapters: enhanced.chapters };
      }
      applySeo(enhanced);
      aiEnhanced = true;
      toast = { kind: 'ok', text: i18n.t.studio.aiSuccess };
    } catch (err) {
      toast = { kind: 'err', text: String(err), showAiLink: true };
    } finally {
      busyAction = null;
      busyMessage = null;
    }
  }

  async function prepareSrtForClip(): Promise<string | null> {
    if (!burnSubtitles) return null;
    if (ytSrtPath.trim()) return ytSrtPath.trim();
    if (seo?.srt_subtitles.trim()) {
      const srtPath = `${project?.root_dir || '.'}/kanalcast_exports/subtitles.srt`;
      await api.writeSrt(srtPath, seo.srt_subtitles);
      ytSrtPath = srtPath;
      return srtPath;
    }
    return null;
  }

  function registerRenderedClip(res: ClipResult) {
    renderedClip = res;
    renderedClips = [res, ...renderedClips.filter((c) => c.output_path !== res.output_path)];
    if (res.thumbnail_path && !ytThumbPath) {
      ytThumbPath = res.thumbnail_path;
    }
  }

  async function openRenderedClipInPreview(clip: ClipResult) {
    videoPreviewRef?.pause();
    renderedClip = clip;
    previewStageMode = 'clip';
    await tick();
    verticalPreviewRef?.play();
  }

  function useClipForShortPlatforms(clip: ClipResult) {
    renderedClip = clip;
    publishMediaOverrides = {
      ...publishMediaOverrides,
      youtube_shorts: clip.output_path,
      instagram: clip.output_path,
      tiktok: clip.output_path,
      facebook: clip.output_path,
    };
    if (activeTarget === 'youtube' || activeTarget === 'threads') {
      activeTarget = 'youtube_shorts';
    }
    const shortName = clip.output_path.split(/[\\/]/).pop() ?? clip.output_path;
    toast = {
      kind: 'ok',
      text: `${i18n.t.studio.clipSelectedForPublishMsg} ${shortName}`,
    };
  }

  function buildClipPresetPayload(
    base: Partial<ClipPreset>,
    srtPath: string | null,
  ): ClipPreset {
    const resolvedCropMode: VerticalCropMode = autoTrackFace
      ? 'crop'
      : (base.crop_mode ?? clipCropMode);
    const trimmedHook = (base.hook_banner_text ?? hookBannerText).trim();
    const trimmedOutro = outroCtaText.trim();
    const isMontageRender =
      Boolean(base.montage_segments && base.montage_segments.length >= 2);
    const useCustomKfs =
      !isMontageRender &&
      autoTrackFace &&
      resolvedCropMode === 'crop' &&
      trackKeyframes.length > 0 &&
      (base.start_sec === undefined || Math.abs(base.start_sec - clipStart) < 0.05);
    return {
      id: base.id ?? 'studio-clip',
      label: base.label ?? 'Studio 9:16 Clip',
      start_sec: base.start_sec ?? clipStart,
      end_sec: base.end_sec ?? clipEnd,
      crop_mode: resolvedCropMode,
      crop_x_offset: base.crop_x_offset ?? clipPanX,
      burn_subtitles: burnSubtitles && Boolean(srtPath),
      target_lufs: targetLufs,
      reason: base.reason ?? 'Desktop Studio export',
      auto_track_face: autoTrackFace,
      karaoke_subtitles: burnSubtitles && karaokeSubtitles,
      subtitle_style: subtitleStyle,
      score: base.score ?? null,
      subtitle_font: subtitleFont,
      subtitle_position: subtitlePosition,
      subtitle_font_size: subtitleFontSize,
      subtitle_max_words: subtitleMaxWords,
      hook_banner_text: trimmedHook || null,
      hook_banner_sec: hookBannerSec,
      show_progress_bar: showProgressBar,
      watermark_path: watermarkPath.trim() || null,
      watermark_opacity: watermarkOpacity,
      watermark_position: watermarkPosition,
      outro_cta_text: trimmedOutro || null,
      remove_silence: removeSilence,
      silence_threshold_db: silenceThresholdDb,
      silence_min_sec: silenceMinSec,
      voice_enhance: voiceEnhance,
      bgm_path: bgmPath.trim() || null,
      bgm_volume: bgmVolume,
      split_face_x_offset: splitFaceX,
      split_face_y_offset: splitFaceY,
      split_face_zoom: splitFaceZoom,
      output_fps: outputFps,
      hw_encoder: hwEncoder,
      custom_track_keyframes: useCustomKfs ? trackKeyframes : null,
      montage_segments: base.montage_segments ?? null,
      montage_transition: base.montage_transition ?? null,
      vision_subject_mode: visionSubjectMode,
      vision_model_tier: visionModelTier,
    };
  }

  async function renderVerticalClip(presetOverride: Partial<ClipPreset> = {}) {
    const src = project?.master_video_path ?? project?.share_video_path;
    if (!src) {
      toast = { kind: 'err', text: i18n.t.studio.errNoProject };
      return;
    }
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    busyAction = 'render';
    busyMessage = i18n.t.studio.busyRender;
    renderProgress = null;
    toast = null;
    try {
      const srtPath = await prepareSrtForClip();
      const sSec = presetOverride.start_sec ?? clipStart;
      const eSec = presetOverride.end_sec ?? clipEnd;
      const isMontage = Boolean(
        presetOverride.montage_segments && presetOverride.montage_segments.length >= 2,
      );
      const outPath = isMontage
        ? `${project?.root_dir || '.'}/kanalcast_exports/montage_9x16_${Math.floor(sSec)}_${presetOverride.montage_segments!.length}sc.mp4`
        : `${project?.root_dir || '.'}/kanalcast_exports/clip_9x16_${Math.floor(sSec)}_${Math.floor(eSec)}.mp4`;
      const preset = buildClipPresetPayload(presetOverride, srtPath);
      const res = await api.renderClip(src, outPath, preset, srtPath);
      registerRenderedClip(res);
      previewStageMode = 'clip';
      const extraNotes: string[] = [];
      if (res.encoder_used) extraNotes.push(res.encoder_used);
      if ((res.silence_removed_sec ?? 0) > 0) {
        extraNotes.push(`-${res.silence_removed_sec?.toFixed(1)}s dead air`);
      }
      const suffix = extraNotes.length > 0 ? ` [${extraNotes.join(', ')}]` : '';
      toast = {
        kind: 'ok',
        text: `${i18n.t.studio.clipReady} (${res.width}x${res.height}, ${res.duration_sec.toFixed(1)}s, ${(res.size_bytes / 1048576).toFixed(1)} MB)${suffix}.`,
      };
    } catch (err) {
      toast = { kind: 'err', text: String(err) };
    } finally {
      busyAction = null;
      busyMessage = null;
      renderProgress = null;
    }
  }

  async function renderSpecificPreset(presetItem: ClipPreset) {
    selectPreset(presetItem, false);
    await renderVerticalClip(presetItem);
  }

  async function renderAllRecommendedClips() {
    const src = project?.master_video_path ?? project?.share_video_path;
    const list = project?.recommended_clips ?? [];
    if (!src || list.length === 0) {
      toast = { kind: 'err', text: i18n.t.studio.errNoProject };
      return;
    }
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    busyAction = 'render_batch';
    busyMessage = i18n.t.studio.renderingAllClips;
    renderProgress = null;
    toast = null;
    let okCount = 0;
    try {
      const srtPath = await prepareSrtForClip();
      for (let idx = 0; idx < list.length; idx += 1) {
        const presetItem = list[idx];
        busyMessage = `${i18n.t.studio.renderingAllClips} (${idx + 1}/${list.length})`;
        const outPath = `${project?.root_dir || '.'}/kanalcast_exports/clip_${idx + 1}_${Math.floor(presetItem.start_sec)}_${Math.floor(presetItem.end_sec)}.mp4`;
        const built = buildClipPresetPayload(presetItem, srtPath);
        const res = await api.renderClip(src, outPath, built, srtPath);
        registerRenderedClip(res);
        okCount += 1;
      }
      if (okCount > 0) {
        previewStageMode = 'clip';
      }
      toast = {
        kind: 'ok',
        text: `${i18n.t.studio.clipReady}: ${okCount}/${list.length} ${i18n.t.studio.clipsWord}.`,
      };
    } catch (err) {
      toast = { kind: 'err', text: String(err) };
    } finally {
      busyAction = null;
      busyMessage = null;
      renderProgress = null;
    }
  }

  async function checkCompliance() {
    if (!activeVideoPath) return;
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    specsCheckedClean = false;
    try {
      videoWarnings = await api.validateVideo(
        activeVideoPath,
        targetToPlatform(activeTarget),
        activeTarget === 'youtube_shorts',
      );
      if (videoWarnings.length === 0) {
        specsCheckedClean = true;
      }
    } catch (err) {
      videoWarnings = [String(err)];
    }
  }

  async function handleSaveTemplate(name: string) {
    const newTpl: ContentTemplate = {
      id: `tpl-${Date.now()}`,
      name,
      category: activeTarget,
      hook_template: activeTarget === 'youtube_shorts' ? shortsTitle : ytTitle,
      caption_template:
        activeTarget === 'instagram'
          ? igCaption
          : activeTarget === 'tiktok'
            ? ttCaption
            : activeTarget === 'youtube_shorts'
              ? shortsDescription
              : fbCaption,
      hashtags: activeTarget === 'youtube_shorts' ? shortsTagsText : ytTagsText,
      first_comment_template:
        activeTarget === 'youtube_shorts'
          ? shortsFirstComment
          : activeTarget === 'youtube'
            ? ytFirstComment
            : activeTarget === 'instagram'
              ? igFirstComment
              : fbFirstComment,
      crop_mode: clipCropMode,
      auto_track_face: autoTrackFace,
      karaoke_subtitles: karaokeSubtitles,
      subtitle_style: subtitleStyle,
      subtitle_font: subtitleFont,
      subtitle_position: subtitlePosition,
      remove_silence: removeSilence,
      voice_enhance: voiceEnhance,
      show_progress_bar: showProgressBar,
      hook_banner_text: hookBannerText.trim() || null,
      outro_cta_text: outroCtaText.trim() || null,
      created_at: new Date().toISOString(),
    };
    savingTemplate = true;
    try {
      if (isTauriRuntime()) {
        const saved = await api.saveTemplate(newTpl);
        templates = [saved, ...templates.filter((t) => t.id !== saved.id)];
      } else {
        templates = [newTpl, ...templates];
      }
      toast = { kind: 'ok', text: `${i18n.t.studio.templateSavedMsg} ${name}` };
    } catch (err) {
      toast = { kind: 'err', text: String(err) };
    } finally {
      savingTemplate = false;
    }
  }

  function handleApplyTemplate(tpl: ContentTemplate) {
    clipCropMode = tpl.crop_mode;
    autoTrackFace = tpl.auto_track_face;
    karaokeSubtitles = tpl.karaoke_subtitles;
    if (tpl.subtitle_style) {
      subtitleStyle = tpl.subtitle_style;
    }
    if (tpl.subtitle_font) subtitleFont = tpl.subtitle_font;
    if (tpl.subtitle_position) subtitlePosition = tpl.subtitle_position;
    if (tpl.remove_silence !== undefined) removeSilence = tpl.remove_silence;
    if (tpl.voice_enhance !== undefined) voiceEnhance = tpl.voice_enhance;
    if (tpl.show_progress_bar !== undefined) showProgressBar = tpl.show_progress_bar;
    if (tpl.hook_banner_text !== undefined) hookBannerText = tpl.hook_banner_text ?? '';
    if (tpl.outro_cta_text !== undefined) outroCtaText = tpl.outro_cta_text ?? '';
    if (tpl.hook_template.trim()) {
      if (activeTarget === 'youtube_shorts') {
        shortsTitle = tpl.hook_template;
      } else {
        ytTitle = tpl.hook_template;
      }
    }
    if (tpl.caption_template.trim()) {
      igCaption = tpl.caption_template;
      ttCaption = tpl.caption_template;
      shortsDescription = tpl.caption_template;
      fbCaption = tpl.caption_template;
    }
    if (tpl.hashtags.trim()) {
      ytTagsText = tpl.hashtags;
      shortsTagsText = tpl.hashtags;
    }
    if (tpl.first_comment_template.trim()) {
      ytFirstComment = tpl.first_comment_template;
      shortsFirstComment = tpl.first_comment_template;
      igFirstComment = tpl.first_comment_template;
      fbFirstComment = tpl.first_comment_template;
    }
    toast = { kind: 'ok', text: `${i18n.t.studio.templateAppliedMsg} ${tpl.name}` };
  }

  async function handleDeleteTemplate(id: string) {
    try {
      if (isTauriRuntime()) {
        await api.deleteTemplate(id);
      }
      templates = templates.filter((t) => t.id !== id);
    } catch (err) {
      toast = { kind: 'err', text: String(err) };
    }
  }

  function applyCampaignPreset() {
    batchTargets = {
      youtube: true,
      youtube_shorts: true,
      instagram: true,
      tiktok: true,
      facebook: false,
      threads: true,
    };
    batchStaggerHours = 2;
    if (!scheduleLocal.trim()) {
      applyQuickSchedule('tomorrow19');
    }
  }

  function buildTargetDispatch(
    target: StudioTarget,
  ): { payload: PlatformPayload; localVideoPath: string } | { error: string } {
    const videoPath = resolvedMediaForTarget(target).path;
    const needsVideo = !(target === 'threads' && !thAttachVideo);
    if (needsVideo && !videoPath) {
      return { error: i18n.t.studio.errNoVideo };
    }

    if (target === 'youtube') {
      const tags = ytTagsText
        .split(',')
        .map((s) => s.trim())
        .filter(Boolean);
      return {
        localVideoPath: videoPath ?? '',
        payload: {
          kind: 'youtube',
          title: ytTitle,
          description: ytDescription,
          tags,
          category_id: config?.youtube_default_category_id ?? '27',
          default_language: config?.default_language ?? 'id',
          privacy_status: ytPrivacy,
          made_for_kids: false,
          contains_synthetic_media: false,
          thumbnail_path: ytThumbPath.trim() || null,
          caption_srt_path: ytSrtPath.trim() || null,
          playlist_id: normalizePlaylistId(ytPlaylistId) || null,
          publish_at: null,
          is_short: false,
          related_video_id: null,
          first_comment: ytFirstComment.trim() || null,
        },
      };
    }

    if (target === 'youtube_shorts') {
      const tags = shortsTagsText
        .split(',')
        .map((s) => s.trim())
        .filter(Boolean);
      return {
        localVideoPath: videoPath ?? '',
        payload: {
          kind: 'youtube',
          title: shortsTitle || ytTitle,
          description: shortsDescription || igCaption,
          tags,
          category_id: config?.youtube_default_category_id ?? '27',
          default_language: config?.default_language ?? 'id',
          privacy_status: ytPrivacy,
          made_for_kids: false,
          contains_synthetic_media: false,
          thumbnail_path: null,
          caption_srt_path: null,
          playlist_id: normalizePlaylistId(ytPlaylistId) || null,
          publish_at: null,
          is_short: true,
          related_video_id: shortsRelatedVideoId.trim() || null,
          first_comment: shortsFirstComment.trim() || null,
        },
      };
    }

    if (target === 'instagram') {
      return {
        localVideoPath: videoPath ?? '',
        payload: {
          kind: 'instagram',
          caption: igCaption,
          share_to_feed: true,
          cover_url: null,
          thumb_offset_ms: 1500,
          is_trial_reel: false,
          is_ai_generated: false,
          first_comment: igFirstComment.trim() || null,
        },
      };
    }

    if (target === 'tiktok') {
      return {
        localVideoPath: videoPath ?? '',
        payload: {
          kind: 'tiktok',
          caption: ttCaption,
          post_mode: config?.tiktok_post_mode ?? 'UPLOAD',
          privacy_level: 'PUBLIC_TO_EVERYONE',
          disable_duet: false,
          disable_comment: false,
          disable_stitch: false,
          is_aigc: false,
          cover_timestamp_ms: 1500,
        },
      };
    }

    if (target === 'facebook') {
      return {
        localVideoPath: videoPath ?? '',
        payload: {
          kind: 'facebook',
          title: fbTitle,
          description: fbCaption,
          as_reel: fbAsReel,
          scheduled_publish_time: null,
          first_comment: fbFirstComment.trim() || null,
        },
      };
    }

    const mainText = thParts[0] ?? thText.trim();
    if (!thAttachVideo && !mainText) {
      return { error: i18n.t.studio.errNoThreadsText };
    }
    const cleanTag = thTopicTag.trim().replace(/^#/, '');
    return {
      localVideoPath: needsVideo ? (videoPath ?? '') : '',
      payload: {
        kind: 'threads',
        text: mainText,
        attach_video: thAttachVideo,
        topic_tag: cleanTag || null,
        reply_control: thReplyControl,
        extra_posts: thParts.slice(1),
      },
    };
  }

  async function dispatchPublish(immediate: boolean) {
    const built = buildTargetDispatch(activeTarget);
    if ('error' in built) {
      toast = { kind: 'err', text: built.error };
      return;
    }
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }

    if (!immediate && !scheduleLocal.trim()) {
      toast = { kind: 'err', text: i18n.t.studio.errNoScheduleTime };
      return;
    }

    const scheduledIso = immediate
      ? new Date().toISOString()
      : new Date(scheduleLocal).toISOString();

    busyAction = 'publish';
    busyMessage = `${immediate ? i18n.t.studio.busyPublish : i18n.t.studio.busySchedule} ${i18n.platformName(activeTarget)}...`;
    toast = null;

    try {
      const job = await api.scheduleJob({
        project_id: project?.id ?? null,
        local_video_path: built.localVideoPath,
        scheduled_for: scheduledIso,
        payload: built.payload,
        force_queue: false,
      });
      if (activeTarget === 'youtube' && job.remote_post_id && !shortsRelatedVideoId.trim()) {
        shortsRelatedVideoId = job.remote_post_id;
      }
      if (activeTarget === 'youtube_shorts' && job.remote_post_id) {
        lastPublishedShortId = job.remote_post_id;
      }
      await onJobCreated();
      toast = {
        kind: 'ok',
        text: `${i18n.platformName(activeTarget)}: ${job.status}${job.release_url ? ` (${job.release_url})` : ''}`,
      };
    } catch (err) {
      toast = { kind: 'err', text: String(err) };
    } finally {
      busyAction = null;
      busyMessage = null;
    }
  }

  async function dispatchBatch() {
    const selected = studioTargets.filter((t) => batchTargets[t]);
    if (selected.length === 0) {
      toast = { kind: 'err', text: i18n.t.studio.batchNoneErr };
      return;
    }
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }

    const baseMs = scheduleLocal ? new Date(scheduleLocal).getTime() : Date.now();
    const safeBaseMs = Number.isNaN(baseMs) ? Date.now() : baseMs;
    const notes: string[] = [];
    let failedCount = 0;

    busyAction = 'publish';
    busyMessage = `${i18n.t.studio.busySchedule} ${selected.length} platform...`;
    toast = null;

    try {
      for (let idx = 0; idx < selected.length; idx += 1) {
        const t = selected[idx];
        const built = buildTargetDispatch(t);
        if ('error' in built) {
          failedCount += 1;
          notes.push(`${i18n.t.platformShort[t]}: ${built.error}`);
          continue;
        }
        const targetIso = new Date(safeBaseMs + idx * batchStaggerHours * 3600_000).toISOString();
        try {
          const job = await api.scheduleJob({
            project_id: project?.id ?? null,
            local_video_path: built.localVideoPath,
            scheduled_for: targetIso,
            payload: built.payload,
            force_queue: false,
          });
          if (t === 'youtube' && job.remote_post_id && !shortsRelatedVideoId.trim()) {
            shortsRelatedVideoId = job.remote_post_id;
          }
          if (t === 'youtube_shorts' && job.remote_post_id) {
            lastPublishedShortId = job.remote_post_id;
          }
          notes.push(`${i18n.t.platformShort[t]}: ${job.status}`);
        } catch (err) {
          failedCount += 1;
          notes.push(`${i18n.t.platformShort[t]}: ${String(err)}`);
        }
      }
      await onJobCreated();
      toast = {
        kind: failedCount === selected.length ? 'err' : 'ok',
        text: `${i18n.t.studio.batchDonePrefix} ${notes.join(' | ')}`,
      };
    } finally {
      busyAction = null;
      busyMessage = null;
    }
  }

  async function dispatchDripCampaign(intervalDays: number, hourLocal: number) {
    if (renderedClips.length < 2) {
      toast = { kind: 'err', text: i18n.t.studio.dripNoClipsErr };
      return;
    }
    const shortTargets: StudioTarget[] = (
      ['youtube_shorts', 'instagram', 'tiktok', 'facebook'] as StudioTarget[]
    ).filter((t) => batchTargets[t]);
    if (shortTargets.length === 0) {
      toast = { kind: 'err', text: i18n.t.studio.batchNoneErr };
      return;
    }
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }

    busyAction = 'publish';
    busyMessage = `${i18n.t.studio.busySchedule} Drip Campaign (${renderedClips.length} clip)...`;
    toast = null;

    const startDate = new Date();
    startDate.setDate(startDate.getDate() + 1);
    startDate.setHours(hourLocal, 0, 0, 0);

    let scheduledOk = 0;
    let failedCount = 0;
    const orderedClips = [...renderedClips].reverse();

    try {
      for (let cIdx = 0; cIdx < orderedClips.length; cIdx += 1) {
        const clip = orderedClips[cIdx];
        const dayOffset = cIdx * Math.max(1, intervalDays);
        for (let pIdx = 0; pIdx < shortTargets.length; pIdx += 1) {
          const t = shortTargets[pIdx];
          const built = buildTargetDispatch(t);
          if ('error' in built) {
            failedCount += 1;
            continue;
          }
          const slotDate = new Date(startDate.getTime());
          slotDate.setDate(slotDate.getDate() + dayOffset);
          slotDate.setMinutes(slotDate.getMinutes() + pIdx * 30);

          try {
            await api.scheduleJob({
              project_id: project?.id ?? null,
              local_video_path: clip.output_path,
              scheduled_for: slotDate.toISOString(),
              payload: built.payload,
              force_queue: false,
            });
            scheduledOk += 1;
          } catch {
            failedCount += 1;
          }
        }
      }
      await onJobCreated();
      toast = {
        kind: scheduledOk > 0 ? 'ok' : 'err',
        text: `${i18n.t.studio.dripDonePrefix} ${scheduledOk} job${failedCount > 0 ? ` (${failedCount} gagal)` : ''}.`,
      };
    } finally {
      busyAction = null;
      busyMessage = null;
    }
  }
</script>

<div class="studio view-enter">
  <header class="page-head">
    <div>
      <h1 class="page-title">{i18n.t.studio.title}</h1>
      <p class="page-subtitle">{i18n.t.studio.subtitle}</p>
    </div>
  </header>

  <StudioWorkflowBar
    hasProject={Boolean(project)}
    projectName={project?.name ?? null}
    {hasPreparedAssets}
    {canPublish}
  />

  <!-- Source Import Bar -->
  <section class="panel import-panel">
    <div class="import-bar">
      <div class="import-left">
        <label class="field-label" for="proj-path">{i18n.t.studio.sourceLabel}</label>
        <div class="path-input-row">
          <input
            id="proj-path"
            class="input mono"
            placeholder={i18n.t.studio.sourcePlaceholder}
            bind:value={projectPathInput}
            onkeydown={(e) => {
              if (e.key === 'Enter') void importFromPath(projectPathInput);
            }}
          />
          <button
            type="button"
            class="btn btn-sm load-path-btn"
            onclick={() => importFromPath(projectPathInput)}
            disabled={!projectPathInput.trim() || Boolean(busyMessage)}
          >
            {i18n.t.studio.loadPathBtn}
          </button>
        </div>
      </div>
      <div class="import-actions">
        <button type="button" class="btn btn-primary" onclick={browseVideo} disabled={Boolean(busyMessage)}>
          <Icon name="film" size={15} />
          <span>{i18n.t.studio.pickVideo}</span>
        </button>
        <button type="button" class="btn" onclick={browseFolder} disabled={Boolean(busyMessage)}>
          <Icon name="folder" size={15} />
          <span>{i18n.t.studio.pickFolder}</span>
        </button>
        <button
          type="button"
          class="btn"
          onclick={attachScriptFile}
          disabled={!project || Boolean(busyMessage)}
        >
          <span>{i18n.t.studio.pickScriptBtn}</span>
        </button>
        <button type="button" class="btn" onclick={openProjectFile} disabled={Boolean(busyMessage)}>
          <Icon name="folder" size={14} />
          <span>{i18n.t.studio.openProjectFileBtn}</span>
        </button>
        <button
          type="button"
          class="btn"
          onclick={saveProjectFile}
          disabled={!project || Boolean(busyMessage)}
        >
          <Icon name="save" size={14} />
          <span>{i18n.t.studio.saveProjectFileBtn}</span>
        </button>
      </div>
    </div>

    <div class="auto-whisper-row">
      <label class="studio-check">
        <input
          type="checkbox"
          checked={autoWhisperOnImport}
          onchange={(e) =>
            persistStudioQuickConfig({ auto_whisper_on_import: e.currentTarget.checked })}
        />
        <span>{i18n.t.studio.autoWhisperToggleLabel}</span>
      </label>
    </div>

    {#if project}
      <div class="context-bar">
        <span class="recent-label">{i18n.t.studio.contextSourceLabel}</span>
        <span
          class="tag {narrationSource === 'script_file' || narrationSource === 'whisper_audio'
            ? 'tag-accent'
            : whisperStatus?.ready
              ? 'tag-neutral'
              : 'tag-amber'}"
        >
          {activeContextLabel}
        </span>
        {#if narrationSource === 'script_file'}
          <button
            type="button"
            class="btn btn-sm btn-ghost"
            onclick={clearAttachedScript}
            aria-label={i18n.t.studio.clearScriptAria}
          >
            <Icon name="close" size={12} />
          </button>
        {/if}
        {#if saveIndicator !== 'idle'}
          <span class="tag {saveIndicator === 'saving' ? 'tag-amber' : 'tag-neutral'} save-badge">
            {saveIndicator === 'saving'
              ? i18n.t.studio.workspaceSaving
              : i18n.t.studio.workspaceAutoSaved}
          </span>
        {/if}
      </div>
    {/if}

    {#if recentProjects.length > 0}
      <div class="recent-bar">
        <span class="recent-label">{i18n.t.studio.recentProjectsLabel}</span>
        <div class="recent-list">
          {#each recentProjects as rp (rp.id)}
            <div class="recent-pill {project?.id === rp.id ? 'active' : ''}">
              <button
                type="button"
                class="recent-open"
                onclick={() => resumeProject(rp)}
                title={rp.root_dir}
              >
                <span class="recent-name">{rp.name}</span>
                {#if rp.probe}
                  <span class="mono recent-dur">{formatDuration(rp.probe.duration_sec)}</span>
                {/if}
              </button>
              <button
                type="button"
                class="recent-del"
                aria-label={`${i18n.t.studio.deleteProjectAria}: ${rp.name}`}
                onclick={() => removeRecentProject(rp.id)}
              >
                <Icon name="close" size={12} />
              </button>
            </div>
          {/each}
        </div>
      </div>
    {/if}
  </section>

  {#if appliedSlotNotice}
    <div class="banner banner-accent" role="status">
      <div class="inline-row">
        <Icon name="clock" size={15} />
        <span>
          {i18n.t.studio.slotAppliedNotice}
          <strong class="mono">{appliedSlotNotice}</strong>
        </span>
      </div>
      <button type="button" class="btn btn-sm btn-ghost" onclick={() => (appliedSlotNotice = null)}>
        <Icon name="close" size={14} />
        <span class="sr-only">{i18n.t.chrome.dismissNotice}</span>
      </button>
    </div>
  {/if}

  {#if showWhisperSetupBanner || downloadingWhisper}
    <section class="panel whisper-guide-banner" aria-label={i18n.t.studio.whisperPromptTitle}>
      <div class="whisper-guide-head">
        <div class="inline-row">
          <Icon name="alert" size={16} />
          <strong>{i18n.t.studio.whisperPromptTitle}</strong>
        </div>
        {#if !downloadingWhisper}
          <button
            type="button"
            class="btn btn-sm btn-ghost"
            onclick={() => (dismissedWhisperPrompt = true)}
          >
            <Icon name="close" size={14} />
            <span class="sr-only">{i18n.t.chrome.dismissNotice}</span>
          </button>
        {/if}
      </div>

      <p class="whisper-guide-body">{i18n.t.studio.whisperPromptBody}</p>

      {#if downloadingWhisper && whisperProgress}
        <div class="dl-progress-box" role="status" aria-live="polite">
          <div class="label-row">
            <span class="mono dl-stage">
              {i18n.t.studio.whisperDownloadingMsg} ({whisperProgress.stage})
            </span>
            <span class="mono dl-stage">
              {whisperProgress.percent}%
              {#if whisperProgress.total_mb > 0}
                ({whisperProgress.downloaded_mb.toFixed(1)}/{whisperProgress.total_mb.toFixed(0)} MB)
              {/if}
            </span>
          </div>
          <div class="dl-track">
            <div class="dl-fill" style={`width: ${whisperProgress.percent}%;`}></div>
          </div>
        </div>
      {:else}
        <div class="whisper-guide-actions">
          <button
            type="button"
            class="btn btn-primary btn-sm"
            onclick={() => void quickDownloadWhisperOffline()}
          >
            {i18n.t.studio.whisperDownloadQuickBtn} (~{activeOfflineModelSizeMb} MB)
          </button>
          <button type="button" class="btn btn-sm" onclick={attachScriptFile}>
            {i18n.t.studio.pickScriptBtn}
          </button>
          <button type="button" class="btn btn-sm" onclick={onOpenAiSettings}>
            <Icon name="sliders" size={13} />
            <span>{i18n.t.studio.whisperOpenSettingsBtn}</span>
          </button>
          <button
            type="button"
            class="btn btn-sm btn-ghost"
            onclick={() => (dismissedWhisperPrompt = true)}
          >
            {i18n.t.studio.whisperContinueMetaBtn}
          </button>
        </div>
      {/if}
    </section>
  {/if}

  {#if busyMessage}
    <div class="banner banner-amber" role="status" aria-live="polite">
      <div class="busy-stack">
        <span>{busyMessage}</span>
        {#if renderProgress}
          <div class="render-prog-meta mono">
            <span>
              {renderProgress.stage === 'silence_scan'
                ? i18n.t.studio.renderStageSilence
                : renderProgress.stage === 'face_track'
                  ? i18n.t.studio.renderStageTrack
                  : renderProgress.stage.startsWith('render:')
                    ? `${i18n.t.studio.renderStageEncode} (${renderProgress.stage.slice(7)})`
                    : i18n.t.studio.renderStagePrepare}
            </span>
            <span>
              {renderProgress.percent}%
              {#if renderProgress.speed}
                · {renderProgress.speed}
              {/if}
            </span>
          </div>
          <div class="dl-track">
            <div class="dl-fill" style={`width: ${renderProgress.percent}%;`}></div>
          </div>
        {/if}
      </div>
    </div>
  {/if}

  <div class="studio-grid">
    <!-- Left Column: Unified Dual-Mode Stage (16:9 Source / 9:16 Rendered Clip) + 5 Compact Studio Tool Tabs -->
    <div class="col">
      <section class="panel preview-stage-panel">
        <div class="card-head stage-head">
          <div class="stage-title-group">
            <h2 class="section-title">{i18n.t.studio.previewHeading}</h2>
            <div class="stage-mode-switch" role="tablist" aria-label={i18n.t.studio.previewHeading}>
              <button
                type="button"
                role="tab"
                aria-selected={previewStageMode === 'source'}
                class="stage-mode-btn {previewStageMode === 'source' ? 'active' : ''}"
                onclick={() => {
                  verticalPreviewRef?.pause();
                  previewStageMode = 'source';
                }}
              >
                {i18n.t.studio.previewTabSource}
              </button>
              <button
                type="button"
                role="tab"
                aria-selected={previewStageMode === 'clip'}
                class="stage-mode-btn {previewStageMode === 'clip' ? 'active' : ''}"
                onclick={() => {
                  videoPreviewRef?.pause();
                  previewStageMode = 'clip';
                }}
              >
                {i18n.t.studio.previewTabClip} ({renderedClips.length})
              </button>
            </div>
          </div>

          <div class="head-btn-row">
            <button
              type="button"
              class="btn btn-sm"
              onclick={runWhisperTranscribe}
              disabled={!project || Boolean(busyMessage)}
            >
              {busyAction === 'whisper'
                ? i18n.t.studio.transcribingBtn
                : narrationSource === 'whisper_audio'
                  ? i18n.t.studio.retranscribeWhisperBtn
                  : i18n.t.studio.whisperSrtBtn}
            </button>
            <button
              type="button"
              class="btn btn-sm"
              onclick={exportSrtOnly}
              disabled={!project || !seo?.srt_subtitles.trim() || Boolean(busyMessage)}
            >
              {i18n.t.studio.exportSrtBtn}
            </button>
            <button
              type="button"
              class="btn btn-amber btn-sm"
              onclick={() => void renderVerticalClip()}
              disabled={!project || Boolean(busyMessage)}
            >
              <Icon name="scissors" size={14} />
              <span>{renderedClip ? i18n.t.studio.rerenderClipBtn : i18n.t.studio.renderClipBtn}</span>
            </button>
          </div>
        </div>

        <div class="stage-pane" hidden={previewStageMode !== 'source'}>
          <VideoClipPreview
            bind:this={videoPreviewRef}
            isActive={isActive && previewStageMode === 'source'}
            showFramingControls={false}
            videoPath={project?.master_video_path ?? project?.share_video_path ?? null}
            durationSec={project?.probe?.duration_sec ?? 60}
            startSec={clipStart}
            endSec={clipEnd}
            cropMode={clipCropMode}
            cropXOffset={clipPanX}
            {autoTrackFace}
            {trackKeyframes}
            trackEngineLabel={trackEngineUsed}
            montageSegments={clipBuilderMode === 'montage' ? montageSegments : []}
            {audioPeaks}
            {trackingBusy}
            {manualFocusCount}
            onRangeChange={(s, e) => {
              clipStart = s;
              clipEnd = e;
              trackKeyframes = [];
              manualFocusCount = 0;
              if (autoTrackFace && isTauriRuntime()) {
                scheduleRetrackPreview();
              }
            }}
            onCropChange={handleCropChange}
            onToggleAutoTrack={handleToggleAutoTrack}
            onAnalyzeTrack={runFaceTrackPreview}
            onManualFocusClick={handleManualFocusClick}
            onResetManualFocus={handleResetManualFocus}
            onCaptureFrame={captureFrameAsThumbnail}
            onPickVideo={browseVideo}
            onPickFolder={browseFolder}
          />
        </div>
        <div class="stage-pane" hidden={previewStageMode !== 'clip'}>
          <VerticalFeedPreview
            bind:this={verticalPreviewRef}
            embedded={true}
            platformLabel={activeTarget === 'youtube'
              ? i18n.t.platformShort.youtube_shorts
              : i18n.platformName(activeTarget)}
            caption={activeVerticalCaption}
            {renderedClip}
            thumbPath={renderedClip?.thumbnail_path ?? (ytThumbPath.trim() || null)}
            durationSec={renderedClip?.duration_sec ?? Math.max(1, clipEnd - clipStart)}
            karaokeEnabled={burnSubtitles && karaokeSubtitles}
            {subtitleStyle}
            autoTrackEnabled={autoTrackFace}
            sampleSubtitleLine={activeSampleSubtitleLine}
            {hookBannerText}
            onOpenFolder={(p) => void openRenderedFolder(p)}
            onUseForPublish={renderedClip
              ? () => renderedClip && useClipForShortPlatforms(renderedClip)
              : undefined}
          />
        </div>
      </section>

      <!-- Compact 5-Tab Studio Tool Deck right underneath the Player -->
      <section class="panel tools-deck-panel">
        <div class="tool-tabs" role="tablist" aria-label={i18n.t.studio.proToolsTitle}>
          <button
            type="button"
            role="tab"
            aria-selected={leftToolTab === 'clips'}
            class="tool-tab {leftToolTab === 'clips' ? 'active' : ''}"
            onclick={() => (leftToolTab = 'clips')}
          >
            {i18n.t.studio.toolTabClips}
            {#if renderedClips.length > 0 || (project?.recommended_clips.length ?? 0) > 0}
              <span class="tag tag-accent mono tool-count">
                {renderedClips.length > 0
                  ? renderedClips.length
                  : (project?.recommended_clips.length ?? 0)}
              </span>
            {/if}
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={leftToolTab === 'framing'}
            class="tool-tab {leftToolTab === 'framing' ? 'active' : ''}"
            onclick={() => (leftToolTab = 'framing')}
          >
            {i18n.t.studio.toolTabFraming}
            {#if autoTrackFace}
              <span class="tab-dot" aria-hidden="true"></span>
            {/if}
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={leftToolTab === 'subtitles'}
            class="tool-tab {leftToolTab === 'subtitles' ? 'active' : ''}"
            onclick={() => (leftToolTab = 'subtitles')}
          >
            {i18n.t.studio.toolTabSubtitles}
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={leftToolTab === 'audio_brand'}
            class="tool-tab {leftToolTab === 'audio_brand' ? 'active' : ''}"
            onclick={() => (leftToolTab = 'audio_brand')}
          >
            {i18n.t.studio.toolTabAudioBrand}
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={leftToolTab === 'chapters'}
            class="tool-tab {leftToolTab === 'chapters' ? 'active' : ''}"
            onclick={() => (leftToolTab = 'chapters')}
          >
            {i18n.t.studio.toolTabChapters}
            {#if (project?.chapters.length ?? 0) > 0}
              <span class="tag tag-neutral mono tool-count">{project?.chapters.length}</span>
            {/if}
          </button>
        </div>

        <div class="tool-body">
          {#if leftToolTab === 'clips'}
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
                    <button
                      type="button"
                      class="btn btn-sm"
                      onclick={runAiAutoClip}
                      disabled={!project || Boolean(busyMessage)}
                    >
                      <Icon name="pulse" size={13} />
                      <span>
                        {busyAction === 'ai_clips'
                          ? i18n.t.studio.aiAutoClippingBtn
                          : i18n.t.studio.aiAutoClipBtn}
                      </span>
                    </button>
                    {#if project && project.recommended_clips.length > 1}
                      <button
                        type="button"
                        class="btn btn-sm"
                        onclick={renderAllRecommendedClips}
                        disabled={Boolean(busyMessage)}
                      >
                        <Icon name="scissors" size={13} />
                        <span>{i18n.t.studio.renderAllClipsBtn} ({project.recommended_clips.length})</span>
                      </button>
                    {/if}
                  </div>
                </div>

                {#if project && project.recommended_clips.length > 0}
                  <div class="preset-list">
                    {#each project.recommended_clips as c}
                      {@const isPresetActive = selectedPresetId === c.id}
                      <div class="preset-card {isPresetActive ? 'active' : ''}">
                        <button
                          type="button"
                          class="preset-main"
                          onclick={() => void selectPreset(c, true)}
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
                        <button
                          type="button"
                          class="btn btn-sm preset-render-btn"
                          disabled={!project || Boolean(busyMessage)}
                          onclick={() => void renderSpecificPreset(c)}
                        >
                          <Icon name="scissors" size={12} />
                          <span>{i18n.t.studio.renderThisClipBtn}</span>
                        </button>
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
                    <button
                      type="button"
                      class="btn btn-sm"
                      onclick={runAiHighlightMontages}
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
                      onclick={addCurrentRangeToMontage}
                      disabled={clipEnd <= clipStart + 0.5 || Boolean(busyMessage)}
                    >
                      {i18n.t.studio.montageAddFromRangeBtn}
                    </button>
                  </div>
                </div>

                {#if montagePlans.length > 0}
                  <div class="preset-list">
                    {#each montagePlans as plan}
                      {@const isPlanActive = selectedMontageId === plan.id}
                      <div class="preset-card {isPlanActive ? 'active' : ''}">
                        <button
                          type="button"
                          class="preset-main"
                          onclick={() => selectMontagePlan(plan)}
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
                        onclick={() => (montageTransition = 'cut')}
                      >
                        {i18n.t.studio.montageTransitionCut}
                      </button>
                      <button
                        type="button"
                        class="stage-mode-btn {montageTransition === 'crossfade' ? 'active' : ''}"
                        onclick={() => (montageTransition = 'crossfade')}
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
                      <div class="montage-scene-row">
                        <button
                          type="button"
                          class="montage-scene-main"
                          onclick={() => {
                            previewStageMode = 'source';
                            videoPreviewRef?.playSegment(seg.start_sec, seg.end_sec);
                          }}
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
                            onclick={() => moveMontageSegment(idx, -1)}
                          >
                            ^
                          </button>
                          <button
                            type="button"
                            class="btn btn-sm btn-ghost"
                            disabled={idx === montageSegments.length - 1}
                            aria-label={i18n.t.studio.montageMoveDownAria}
                            onclick={() => moveMontageSegment(idx, 1)}
                          >
                            v
                          </button>
                          <button
                            type="button"
                            class="btn btn-sm btn-ghost"
                            aria-label={i18n.t.studio.montageRemoveAria}
                            onclick={() => removeMontageSegment(idx)}
                          >
                            <Icon name="close" size={12} />
                          </button>
                        </div>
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
                    onclick={previewMontagePlayback}
                  >
                    <Icon name="play" size={13} />
                    <span>{i18n.t.studio.montagePreviewBtn}</span>
                  </button>
                  <button
                    type="button"
                    class="btn btn-amber btn-sm"
                    disabled={montageSegments.length < 2 || !project || Boolean(busyMessage)}
                    onclick={renderHighlightMontage}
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
                    onclick={() => renderedClip && void openRenderedFolder(renderedClip.output_path)}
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
                        onclick={() => void openRenderedClipInPreview(clip)}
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
                        onclick={() => useClipForShortPlatforms(clip)}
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
          {:else if leftToolTab === 'framing'}
            <div class="framing-tab-stack">
              <div class="framing-grid">
                <div class="framing-mode">
                  <label class="field-label" for="crop-mode">{i18n.t.studio.verticalModeLabel}</label>
                  <select
                    id="crop-mode"
                    class="select"
                    value={clipCropMode}
                    onchange={(e) =>
                      handleCropChange(
                        (e.currentTarget.value as VerticalCropMode) || 'pad_blur',
                        clipPanX,
                      )}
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
                      oninput={(e) => handleCropChange(clipCropMode, parseFloat(e.currentTarget.value))}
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
                        if (Number.isFinite(val) && val >= 0) {
                          clipStart = val;
                          if (clipEnd <= val + 1) clipEnd = val + 5;
                          trackKeyframes = [];
                          manualFocusCount = 0;
                          scheduleRetrackPreview();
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
                        if (Number.isFinite(val) && val > clipStart + 1) {
                          clipEnd = val;
                          trackKeyframes = [];
                          manualFocusCount = 0;
                          scheduleRetrackPreview();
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
                        onchange={(e) => handleToggleAutoTrack(e.currentTarget.checked)}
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
                        <button type="button" class="btn btn-sm" onclick={handleResetManualFocus}>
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
                        onclick={runFaceTrackPreview}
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
                        persistStudioQuickConfig({ vision_subject_mode: e.currentTarget.value });
                        scheduleRetrackPreview();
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
                        persistStudioQuickConfig({ vision_model_tier: e.currentTarget.value });
                        scheduleRetrackPreview();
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
                        onclick={handleStudioDownloadVisionPack}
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
                          onclick={() => void handleStudioDeleteVisionModel(vm.id)}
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
          {:else if leftToolTab === 'subtitles'}
            <StudioProDrawer
              mode="subtitles"
              cropMode={clipCropMode}
              bind:burnSubtitles
              bind:karaokeSubtitles
              bind:subtitleStyle
              bind:subtitleFont
              bind:subtitlePosition
              bind:subtitleFontSize
              bind:subtitleMaxWords
              bind:hookBannerText
              bind:hookBannerSec
              bind:outroCtaText
              wordCount={wordTimestamps.length}
              hasSrt={Boolean(seo?.srt_subtitles.trim())}
              bind:removeSilence
              bind:silenceThresholdDb
              bind:silenceMinSec
              bind:voiceEnhance
              bind:bgmPath
              bind:bgmVolume
              bind:targetLufs
              bind:showProgressBar
              bind:watermarkPath
              bind:watermarkOpacity
              bind:watermarkPosition
              bind:splitFaceZoom
              bind:splitFaceX
              bind:splitFaceY
              bind:outputFps
              bind:hwEncoder
              {encoderCaps}
              {subtitleEditorOpen}
              onToggleSubtitleEditor={() => (subtitleEditorOpen = !subtitleEditorOpen)}
              onPickBgm={pickBgmFile}
              onPickWatermark={pickWatermarkFile}
            />

            {#if subtitleEditorOpen}
              <div class="sub-editor-wrap">
                <SubtitleEditorDrawer
                  srtContent={seo?.srt_subtitles ?? ''}
                  {clipStart}
                  {clipEnd}
                  wordCount={wordTimestamps.length}
                  onSave={saveEditedSrt}
                  onClose={() => (subtitleEditorOpen = false)}
                />
              </div>
            {/if}
          {:else if leftToolTab === 'audio_brand'}
            <StudioProDrawer
              mode="audio_brand_export"
              cropMode={clipCropMode}
              bind:burnSubtitles
              bind:karaokeSubtitles
              bind:subtitleStyle
              bind:subtitleFont
              bind:subtitlePosition
              bind:subtitleFontSize
              bind:subtitleMaxWords
              bind:hookBannerText
              bind:hookBannerSec
              bind:outroCtaText
              wordCount={wordTimestamps.length}
              hasSrt={Boolean(seo?.srt_subtitles.trim())}
              bind:removeSilence
              bind:silenceThresholdDb
              bind:silenceMinSec
              bind:voiceEnhance
              bind:bgmPath
              bind:bgmVolume
              bind:targetLufs
              bind:showProgressBar
              bind:watermarkPath
              bind:watermarkOpacity
              bind:watermarkPosition
              bind:splitFaceZoom
              bind:splitFaceX
              bind:splitFaceY
              bind:outputFps
              bind:hwEncoder
              {encoderCaps}
              {subtitleEditorOpen}
              onToggleSubtitleEditor={() => (subtitleEditorOpen = !subtitleEditorOpen)}
              onPickBgm={pickBgmFile}
              onPickWatermark={pickWatermarkFile}
            />
          {:else}
            <div class="chapters-deck">
              <div class="presets-head">
                <span class="field-label presets-label">
                  {i18n.t.studio.chaptersHeading} ({project?.chapters.length ?? 0} {i18n.t.studio.chaptersUnit})
                </span>
                <div class="head-btn-row">
                  <button
                    type="button"
                    class="btn btn-sm"
                    disabled={!project || detectingChaptersBusy || Boolean(busyMessage)}
                    onclick={() => void runDetectChapters()}
                  >
                    <Icon name="list" size={13} />
                    <span>
                      {detectingChaptersBusy
                        ? i18n.t.studio.detectingChaptersBtn
                        : i18n.t.studio.detectChaptersBtn}
                    </span>
                  </button>
                  {#if project && project.chapters.length > 0}
                    <button
                      type="button"
                      class="btn btn-sm"
                      onclick={() =>
                        project && syncChaptersIntoDescription(project.chapters, true)}
                    >
                      <span>{i18n.t.studio.syncChaptersToDescBtn}</span>
                    </button>
                  {/if}
                </div>
              </div>

              {#if project && project.chapters.length > 0}
                <p class="deck-empty-hint">{i18n.t.studio.chaptersClickHint}</p>
                <div class="chapter-list">
                  {#each project.chapters as ch}
                    <button
                      type="button"
                      class="chapter-row"
                      onclick={() => {
                        verticalPreviewRef?.pause();
                        previewStageMode = 'source';
                        videoPreviewRef?.seekTo(ch.start_sec);
                      }}
                    >
                      <span class="mono chap-time">{formatDuration(ch.start_sec)}</span>
                      <span class="chap-title">{ch.title}</span>
                    </button>
                  {/each}
                </div>
              {:else}
                <p class="deck-empty-hint">{i18n.t.studio.chaptersEmptyHint}</p>
              {/if}
            </div>
          {/if}
        </div>
      </section>
    </div>

    <!-- Right Column: Multi-Platform Composer (6 Targets) & SEO Optimizer -->
    <div class="col">
      <section class="panel composer-panel">
        <div class="card-head">
          <h2 class="section-title">{i18n.t.studio.composerHeading}</h2>
          <div class="head-btn-row">
            <button
              type="button"
              class="btn btn-sm {templatesOpen ? 'btn-primary' : ''}"
              aria-expanded={templatesOpen}
              onclick={() => (templatesOpen = !templatesOpen)}
            >
              <Icon name="bookmark" size={14} />
              <span>{i18n.t.studio.templatesBtn}</span>
            </button>
            <button
              type="button"
              class="btn btn-sm"
              onclick={copyActivePlatformCopy}
              disabled={!hasActiveCopy}
            >
              <Icon name={copiedActive ? 'check' : 'copy'} size={14} />
              <span>{copiedActive ? i18n.t.studio.copiedActiveBtn : i18n.t.studio.copyActiveBtn}</span>
            </button>
            <button
              type="button"
              class="btn btn-sm"
              onclick={checkCompliance}
              disabled={!activeVideoPath || (activeTarget === 'threads' && !thAttachVideo) || Boolean(busyMessage)}
            >
              <Icon name="shield" size={14} />
              <span>{i18n.t.studio.checkSpecsBtn}</span>
            </button>
            <button
              type="button"
              class="btn btn-sm"
              onclick={runAiEnhance}
              disabled={!project || Boolean(busyMessage)}
            >
              {busyAction === 'ai'
                ? i18n.t.studio.enhancingAiBtn
                : aiEnhanced
                  ? i18n.t.studio.reEnhanceAiBtn
                  : i18n.t.studio.enhanceAiBtn}
            </button>
          </div>
        </div>

        {#if templatesOpen}
          <TemplateLibraryDrawer
            {templates}
            saving={savingTemplate}
            onSaveCurrent={handleSaveTemplate}
            onApply={handleApplyTemplate}
            onDelete={handleDeleteTemplate}
          />
        {/if}

        <div class="segmented-tabs" role="tablist" aria-label={i18n.t.studio.composerHeading}>
          {#each studioTargets as t}
            <button
              type="button"
              role="tab"
              aria-selected={activeTarget === t}
              aria-label={i18n.platformName(t)}
              class="seg-tab {activeTarget === t ? 'active' : ''}"
              onclick={() => {
                activeTarget = t;
                videoWarnings = [];
                specsCheckedClean = false;
              }}
            >
              {i18n.t.platformShort[t]}
            </button>
          {/each}
        </div>

        {#if specsCheckedClean}
          <div class="banner banner-accent" role="status">
            <div class="inline-row">
              <Icon name="check" size={15} />
              <span>{i18n.t.studio.specsOkMsg}</span>
            </div>
          </div>
        {/if}

        {#if videoWarnings.length > 0}
          <div class="banner banner-amber" role="alert">
            <div class="warn-list">
              {#each videoWarnings as w}
                <div>{w}</div>
              {/each}
            </div>
          </div>
        {/if}

        {#if activeTarget === 'youtube'}
          <div class="form">
            <div>
              <div class="label-row">
                <label class="field-label" for="yt-title">
                  {i18n.t.studio.ytTitleLabel} ({i18n.t.studio.ytTitleLimit})
                </label>
                <div class="inline-row">
                  <span class="mono counter {ytTitle.length > 100 ? 'over' : ''}">
                    {ytTitle.length}/100
                  </span>
                  {#if titleAudit}
                    <span
                      class="tag {titleAudit.score >= 80
                        ? 'tag-accent'
                        : titleAudit.score >= 65
                          ? 'tag-amber'
                          : 'tag-danger'} mono"
                    >
                      {i18n.t.studio.ctrScoreLabel}: {titleAudit.score}
                    </span>
                  {/if}
                </div>
              </div>
              <input
                id="yt-title"
                class="input"
                bind:value={ytTitle}
                oninput={runTitleLint}
                placeholder={i18n.t.studio.ytTitlePlaceholder}
              />
              {#if seo && seo.title_variants.length > 1}
                <div class="variant-pills">
                  {#each seo.title_variants as v}
                    <button
                      type="button"
                      class="variant-btn"
                      onclick={() => {
                        ytTitle = v.title;
                        titleAudit = v;
                      }}
                    >
                      <span class="mono variant-score">{v.score}</span>
                      <span>{v.title}</span>
                    </button>
                  {/each}
                </div>
              {/if}
              {#if titleAudit && titleAudit.warnings.length > 0}
                <div class="hint-warn">{titleAudit.warnings.join(' · ')}</div>
              {/if}
            </div>

            <div>
              <label class="field-label" for="yt-desc">{i18n.t.studio.ytDescLabel}</label>
              <textarea
                id="yt-desc"
                class="textarea"
                rows="6"
                placeholder={i18n.t.studio.ytDescPlaceholder}
                bind:value={ytDescription}
              ></textarea>
            </div>

            <div>
              <div class="label-row">
                <label class="field-label" for="yt-tags">{i18n.t.studio.ytTagsLabel}</label>
                <span class="mono counter {ytTagsText.length > 500 ? 'over' : ''}">
                  {ytTagsText.length}/500
                </span>
              </div>
              <input
                id="yt-tags"
                class="input"
                placeholder={i18n.t.studio.ytTagsPlaceholder}
                bind:value={ytTagsText}
              />
              <div class="budget-bar" aria-hidden="true">
                <div
                  class="budget-fill {ytTagsText.length > 500 ? 'over' : ''}"
                  style={`width: ${ytTagsUsagePct}%;`}
                ></div>
              </div>
            </div>

            <div>
              <label class="field-label" for="yt-first-comment">
                {i18n.t.studio.firstCommentLabel}
              </label>
              <input
                id="yt-first-comment"
                class="input"
                bind:value={ytFirstComment}
                placeholder={i18n.t.studio.firstCommentPlaceholder}
              />
            </div>

            <div class="grid-2">
              <div>
                <label class="field-label" for="yt-privacy">{i18n.t.studio.ytPrivacyLabel}</label>
                <select id="yt-privacy" class="select" bind:value={ytPrivacy}>
                  <option value="private">{i18n.t.studio.ytPrivacyPrivate}</option>
                  <option value="unlisted">{i18n.t.studio.ytPrivacyUnlisted}</option>
                  <option value="public">{i18n.t.studio.ytPrivacyPublic}</option>
                </select>
                {#if config?.youtube_audit_locked_private}
                  <div class="privacy-hint-row">
                    <span class="field-hint">{i18n.t.studio.ytPrivacyAuditHint}</span>
                    <button
                      type="button"
                      class="btn btn-sm"
                      disabled={unlockingPreAudit}
                      onclick={() => void disablePreAuditLock()}
                    >
                      {i18n.t.studio.ytPrivacyDisableLockBtn}
                    </button>
                  </div>
                {:else if ytPrivacy !== 'private'}
                  <div class="field-hint">{i18n.t.studio.ytPrivacyUnverifiedNote}</div>
                {/if}
              </div>
              <div>
                <label class="field-label" for="yt-playlist">{i18n.t.studio.ytPlaylistLabel}</label>
                <input
                  id="yt-playlist"
                  class="input mono"
                  bind:value={ytPlaylistId}
                  onblur={() => (ytPlaylistId = normalizePlaylistId(ytPlaylistId))}
                  placeholder={i18n.t.studio.ytPlaylistPlaceholder}
                />
              </div>
            </div>

            <div class="grid-2">
              <div>
                <label class="field-label" for="yt-thumb">{i18n.t.studio.ytThumbLabel}</label>
                <div class="input-with-btn">
                  <input
                    id="yt-thumb"
                    class="input mono"
                    bind:value={ytThumbPath}
                    onblur={() => void authorizeMediaPreview(ytThumbPath)}
                    placeholder="thumb.jpg"
                  />
                  <button type="button" class="btn btn-sm" onclick={browseThumb}>
                    {i18n.t.studio.pickThumbBtn}
                  </button>
                  {#if ytThumbPath.trim()}
                    <button
                      type="button"
                      class="btn btn-sm btn-ghost"
                      aria-label={i18n.t.studio.clearThumbAria}
                      onclick={() => (ytThumbPath = '')}
                    >
                      <Icon name="close" size={13} />
                    </button>
                  {/if}
                </div>
              </div>
              <div>
                <label class="field-label" for="yt-srt">{i18n.t.studio.ytSrtLabel}</label>
                <div class="input-with-btn">
                  <input
                    id="yt-srt"
                    class="input mono"
                    bind:value={ytSrtPath}
                    placeholder={i18n.t.studio.ytSrtPlaceholder}
                  />
                  <button type="button" class="btn btn-sm" onclick={browseSrt}>
                    {i18n.t.studio.pickSrtBtn}
                  </button>
                  {#if ytSrtPath.trim()}
                    <button
                      type="button"
                      class="btn btn-sm btn-ghost"
                      aria-label={i18n.t.studio.clearSrtAria}
                      onclick={() => (ytSrtPath = '')}
                    >
                      <Icon name="close" size={13} />
                    </button>
                  {/if}
                </div>
              </div>
            </div>

            <div class="yt-mobile-embedded">
              <div class="card-head mobile-prev-head">
                <span class="field-label">{i18n.t.studio.mobilePreviewHeading}</span>
                {#if ytTitle.length > 65}
                  <span class="tag tag-amber mono">{ytTitle.length}/65</span>
                {/if}
              </div>
              <div class="yt-mobile-card-row">
                <div class="yt-mobile-thumb-wrap yt-mobile-thumb-side">
                  {#if ytThumbPreviewUrl}
                    <img
                      src={ytThumbPreviewUrl}
                      alt="YouTube thumbnail preview"
                      width="320"
                      height="180"
                      class="yt-mobile-thumb"
                    />
                  {:else}
                    <div class="yt-mobile-empty">
                      <Icon name="frame" size={18} />
                      <span>{i18n.t.studio.mobilePreviewNoThumb}</span>
                    </div>
                  {/if}
                  {#if project?.probe?.duration_sec}
                    <span class="yt-mobile-dur mono">{formatDuration(project.probe.duration_sec)}</span>
                  {/if}
                </div>
                <div class="yt-mobile-meta">
                  <div class="yt-mobile-title {ytTitle.trim() ? '' : 'placeholder'}">
                    {ytTitle.trim() || i18n.t.studio.ytTitlePlaceholder}
                  </div>
                  {#if ytTitle.length > 65}
                    <div class="hint-warn">{i18n.t.studio.mobileTitleCutWarn}</div>
                  {/if}
                </div>
              </div>
            </div>
          </div>
        {:else if activeTarget === 'youtube_shorts'}
          <div class="form">
            <div class="info-note">{i18n.t.studio.shortsInfo}</div>

            <div>
              <div class="label-row">
                <label class="field-label" for="shorts-title">
                  {i18n.t.studio.shortsTitleLabel} ({i18n.t.studio.ytTitleLimit})
                </label>
                <span class="mono counter {shortsTitle.length > 100 ? 'over' : ''}">
                  {shortsTitle.length}/100
                </span>
              </div>
              <input
                id="shorts-title"
                class="input"
                bind:value={shortsTitle}
                placeholder={i18n.t.studio.ytTitlePlaceholder}
              />
            </div>

            <div>
              <label class="field-label" for="shorts-desc">{i18n.t.studio.ytDescLabel}</label>
              <textarea
                id="shorts-desc"
                class="textarea"
                rows="5"
                bind:value={shortsDescription}
                placeholder={i18n.t.studio.ytDescPlaceholder}
              ></textarea>
            </div>

            <div>
              <div class="label-row">
                <label class="field-label" for="shorts-tags">{i18n.t.studio.ytTagsLabel}</label>
                <span class="mono counter {shortsTagsText.length > 500 ? 'over' : ''}">
                  {shortsTagsText.length}/500
                </span>
              </div>
              <input
                id="shorts-tags"
                class="input"
                placeholder={i18n.t.studio.ytTagsPlaceholder}
                bind:value={shortsTagsText}
              />
              <div class="budget-bar" aria-hidden="true">
                <div
                  class="budget-fill {shortsTagsText.length > 500 ? 'over' : ''}"
                  style={`width: ${shortsTagsUsagePct}%;`}
                ></div>
              </div>
            </div>

            <div class="grid-2 shorts-meta-grid">
              <div>
                <label class="field-label" for="shorts-related">
                  {i18n.t.studio.shortsRelatedLabel}
                </label>
                <input
                  id="shorts-related"
                  class="input mono"
                  bind:value={shortsRelatedVideoId}
                  placeholder={i18n.t.studio.shortsRelatedPlaceholder}
                />
              </div>
              <div>
                <label class="field-label" for="shorts-privacy">{i18n.t.studio.ytPrivacyLabel}</label>
                <select id="shorts-privacy" class="select" bind:value={ytPrivacy}>
                  <option value="private">{i18n.t.studio.ytPrivacyPrivate}</option>
                  <option value="unlisted">{i18n.t.studio.ytPrivacyUnlisted}</option>
                  <option value="public">{i18n.t.studio.ytPrivacyPublic}</option>
                </select>
                {#if config?.youtube_audit_locked_private}
                  <div class="privacy-hint-row">
                    <span class="field-hint">{i18n.t.studio.ytPrivacyAuditHint}</span>
                    <button
                      type="button"
                      class="btn btn-sm"
                      disabled={unlockingPreAudit}
                      onclick={() => void disablePreAuditLock()}
                    >
                      {i18n.t.studio.ytPrivacyDisableLockBtn}
                    </button>
                  </div>
                {:else if ytPrivacy !== 'private'}
                  <div class="field-hint">{i18n.t.studio.ytPrivacyUnverifiedNote}</div>
                {/if}
              </div>
            </div>

            <div>
              <label class="field-label" for="shorts-first-comment">
                {i18n.t.studio.firstCommentLabel}
              </label>
              <input
                id="shorts-first-comment"
                class="input"
                bind:value={shortsFirstComment}
                placeholder={i18n.t.studio.firstCommentPlaceholder}
              />
            </div>

            {#if config?.youtube_advanced_features_enabled}
              {#if lastPublishedShortId}
                <div class="banner banner-accent">
                  <div class="inline-row">
                    <Icon name="external" size={14} />
                    <span>{i18n.t.studio.shortsRelatedStudioBtn}</span>
                  </div>
                  <button
                    type="button"
                    class="btn btn-sm btn-primary"
                    onclick={() =>
                      void openExternalUrl(
                        `https://studio.youtube.com/video/${encodeURIComponent(lastPublishedShortId ?? '')}/edit`,
                      )}
                  >
                    <Icon name="external" size={13} />
                    <span>YouTube Studio</span>
                  </button>
                </div>
              {/if}
            {:else}
              <div class="field-hint">{i18n.t.studio.shortsAdvancedMissingHint}</div>
            {/if}
          </div>
        {:else if activeTarget === 'instagram'}
          <div class="form">
            <div class="info-note">{i18n.t.studio.igInfo}</div>
            <div>
              <div class="label-row">
                <label class="field-label" for="ig-cap">{i18n.t.studio.igCaptionLabel}</label>
                <span class="mono counter {igCaption.length > 2200 ? 'over' : ''}">
                  {igCaption.length}/2200
                </span>
              </div>
              <textarea id="ig-cap" class="textarea" rows="7" bind:value={igCaption}></textarea>
            </div>
            <div>
              <label class="field-label" for="ig-first-comment">
                {i18n.t.studio.firstCommentLabel}
              </label>
              <input
                id="ig-first-comment"
                class="input"
                bind:value={igFirstComment}
                placeholder={i18n.t.studio.firstCommentPlaceholder}
              />
            </div>
          </div>
        {:else if activeTarget === 'tiktok'}
          <div class="form">
            <div class="info-note">
              <strong>{i18n.t.studio.ttModeLabel}</strong>
              <span class="mono">{config?.tiktok_post_mode ?? 'UPLOAD'}</span>.
              {i18n.t.studio.ttInfo}
            </div>
            <div>
              <div class="label-row">
                <label class="field-label" for="tt-cap">{i18n.t.studio.ttCaptionLabel}</label>
                <span class="mono counter {ttCaption.length > 2000 ? 'over' : ''}">
                  {ttCaption.length}/2000
                </span>
              </div>
              <textarea id="tt-cap" class="textarea" rows="7" bind:value={ttCaption}></textarea>
            </div>
          </div>
        {:else if activeTarget === 'facebook'}
          <div class="form">
            <div class="info-note">{i18n.t.studio.fbInfo}</div>
            <div>
              <label class="field-label" for="fb-title">{i18n.t.studio.fbTitleLabel}</label>
              <input id="fb-title" class="input" bind:value={fbTitle} />
            </div>
            <div>
              <label class="field-label" for="fb-cap">{i18n.t.studio.fbDescLabel}</label>
              <textarea id="fb-cap" class="textarea" rows="6" bind:value={fbCaption}></textarea>
            </div>
            <div>
              <label class="field-label" for="fb-first-comment">
                {i18n.t.studio.firstCommentLabel}
              </label>
              <input
                id="fb-first-comment"
                class="input"
                bind:value={fbFirstComment}
                placeholder={i18n.t.studio.firstCommentPlaceholder}
              />
            </div>
            <label class="studio-check">
              <input type="checkbox" bind:checked={fbAsReel} />
              <span>{i18n.t.studio.fbAsReel}</span>
            </label>
          </div>
        {:else}
          <div class="form">
            <div class="info-note">{i18n.t.studio.thInfo}</div>
            <div>
              <div class="label-row">
                <label class="field-label" for="th-text">{i18n.t.studio.thTextLabel}</label>
                <div class="inline-row">
                  {#if thParts.length > 1}
                    <span class="tag tag-accent mono">
                      {i18n.t.studio.thChainCountPrefix} {thParts.length} {i18n.t.studio.thChainCountUnit}
                    </span>
                    <span class="mono counter {thAnyOver500 ? 'over' : ''}">
                      max {thMaxPartLen}/500
                    </span>
                  {:else}
                    <span class="mono counter {thText.length > 500 ? 'over' : ''}">
                      {thText.length}/500
                    </span>
                  {/if}
                </div>
              </div>
              <textarea
                id="th-text"
                class="textarea"
                rows="6"
                placeholder={i18n.t.studio.thTextPlaceholder}
                bind:value={thText}
              ></textarea>
              <div class="th-chain-bar">
                <span class="field-hint">{i18n.t.studio.thChainHint}</span>
                <button type="button" class="btn btn-sm" onclick={appendThreadReply}>
                  {i18n.t.studio.thAddChainBtn}
                </button>
              </div>
            </div>
            <label class="studio-check">
              <input type="checkbox" bind:checked={thAttachVideo} />
              <span>{i18n.t.studio.thAttachVideo}</span>
            </label>
            <div class="grid-2">
              <div>
                <label class="field-label" for="th-topic">{i18n.t.studio.thTopicTagLabel}</label>
                <input
                  id="th-topic"
                  class="input"
                  placeholder={i18n.t.studio.thTopicTagPlaceholder}
                  bind:value={thTopicTag}
                />
              </div>
              <div>
                <label class="field-label" for="th-reply">{i18n.t.studio.thReplyControlLabel}</label>
                <select id="th-reply" class="select" bind:value={thReplyControl}>
                  <option value="everyone">{i18n.t.studio.thReplyEveryone}</option>
                  <option value="accounts_you_follow">{i18n.t.studio.thReplyFollowing}</option>
                  <option value="mentioned_only">{i18n.t.studio.thReplyMentioned}</option>
                </select>
              </div>
            </div>
          </div>
        {/if}

        {#if !(activeTarget === 'threads' && !thAttachVideo)}
          {@const masterPath = project?.master_video_path ?? project?.share_video_path ?? null}
          {@const masterName = masterPath ? (masterPath.split(/[\\/]/).pop() ?? masterPath) : null}
          {@const selectedSourceVal =
            activeMediaInfo.sourceKind === 'rendered_clip' && activeMediaInfo.clip
              ? activeMediaInfo.clip.output_path
              : activeMediaInfo.sourceKind === 'master_16x9'
                ? 'master'
                : ''}
          {@const activeFileName = activeMediaInfo.path
            ? (activeMediaInfo.path.split(/[\\/]/).pop() ?? activeMediaInfo.path)
            : null}
          <div class="publish-media-card">
            <div class="publish-media-head">
              <div class="inline-row">
                <Icon name="film" size={14} />
                <strong>{i18n.t.studio.publishMediaHeading}</strong>
              </div>
              <div class="publish-media-badges">
                {#if activeMediaInfo.path}
                  <span class="tag {activeMediaInfo.isVertical ? 'tag-accent' : 'tag-neutral'} mono">
                    {activeMediaInfo.isVertical
                      ? i18n.t.studio.publishMediaVerticalBadge
                      : i18n.t.studio.publishMediaMasterBadge}
                  </span>
                {/if}
                {#if activeMediaInfo.clip?.face_tracked}
                  <span class="tag tag-accent">Auto-Track</span>
                {/if}
                {#if activeMediaInfo.clip?.karaoke_burned}
                  <span class="tag tag-neutral">Karaoke</span>
                {/if}
              </div>
            </div>

            {#if activeFileName}
              <div class="publish-media-meta mono">
                <span class="publish-media-file">{activeFileName}</span>
                {#if activeMediaInfo.clip}
                  <span>
                    {activeMediaInfo.clip.width}x{activeMediaInfo.clip.height} · {activeMediaInfo.clip.duration_sec.toFixed(1)}s
                  </span>
                {:else if project?.probe}
                  <span>
                    {project.probe.width}x{project.probe.height} · {formatDuration(project.probe.duration_sec)}
                  </span>
                {/if}
              </div>
            {/if}

            {#if masterPath || renderedClips.length > 0}
              <div class="publish-media-select-wrap">
                <label class="field-label" for="publish-media-select">
                  {i18n.t.studio.publishMediaSourceLabel}
                </label>
                <select
                  id="publish-media-select"
                  class="select select-sm mono"
                  value={selectedSourceVal}
                  onchange={(e) => {
                    const nextVal = e.currentTarget.value;
                    publishMediaOverrides = { ...publishMediaOverrides, [activeTarget]: nextVal };
                    const pickedClip = renderedClips.find((c) => c.output_path === nextVal);
                    if (pickedClip) renderedClip = pickedClip;
                    videoWarnings = [];
                    specsCheckedClean = false;
                  }}
                >
                  {#if masterName}
                    <option value="master">
                      {i18n.t.studio.publishMediaMasterOption} ({masterName}{project?.probe
                        ? ` · ${project.probe.width}x${project.probe.height}`
                        : ''})
                    </option>
                  {/if}
                  {#each renderedClips as clip (clip.output_path)}
                    {@const cname = clip.output_path.split(/[\\/]/).pop() ?? clip.output_path}
                    <option value={clip.output_path}>
                      {i18n.t.studio.publishMediaClipOption}: {cname} ({clip.duration_sec.toFixed(1)}s{clip.face_tracked
                        ? ' · Auto-Track'
                        : ''})
                    </option>
                  {/each}
                </select>
              </div>
            {:else}
              <p class="publish-media-empty">{i18n.t.studio.publishMediaNoVideoWarn}</p>
            {/if}

            {#if activeMediaInfo.needsVerticalWarning}
              <div class="publish-media-warn" role="status">
                <span>{i18n.t.studio.publishMediaVerticalWarn}</span>
                <button
                  type="button"
                  class="btn btn-sm"
                  onclick={() => {
                    leftToolTab = 'clips';
                    previewStageMode = renderedClips.length > 0 ? 'clip' : 'source';
                  }}
                >
                  <Icon name="scissors" size={12} />
                  <span>{i18n.t.studio.publishMediaGoClipBtn}</span>
                </button>
              </div>
            {/if}
          </div>
        {/if}

        <div class="publish-bar">
          <div class="sched-field">
            <label class="field-label" for="sched-time">{i18n.t.studio.scheduleTimeLabel}</label>
            <input
              id="sched-time"
              class="input mono"
              type="datetime-local"
              bind:value={scheduleLocal}
              oninput={() => (activeSchedPreset = null)}
            />
            <div class="sched-presets">
              <button
                type="button"
                class="sched-chip {activeSchedPreset === 'plus2h' ? 'active' : ''}"
                aria-pressed={activeSchedPreset === 'plus2h'}
                onclick={() => applyQuickSchedule('plus2h')}
              >
                {i18n.t.studio.quickPlus2h}
              </button>
              <button
                type="button"
                class="sched-chip {activeSchedPreset === 'tomorrow19' ? 'active' : ''}"
                aria-pressed={activeSchedPreset === 'tomorrow19'}
                onclick={() => applyQuickSchedule('tomorrow19')}
              >
                {i18n.t.studio.quickTomorrow19}
              </button>
              <button
                type="button"
                class="sched-chip {activeSchedPreset === 'weekend19' ? 'active' : ''}"
                aria-pressed={activeSchedPreset === 'weekend19'}
                onclick={() => applyQuickSchedule('weekend19')}
              >
                {i18n.t.studio.quickWeekend19}
              </button>
            </div>
          </div>
          <div class="pub-btns">
            <button
              type="button"
              class="btn"
              aria-expanded={batchOpen}
              onclick={() => (batchOpen = !batchOpen)}
            >
              <span>{i18n.t.studio.batchToggleBtn}</span>
            </button>
            <button
              type="button"
              class="btn btn-amber"
              onclick={() => dispatchPublish(false)}
              disabled={!canPublish || Boolean(busyMessage)}
            >
              <Icon name="clock" size={14} />
              <span>{i18n.t.studio.scheduleBtn}</span>
            </button>
            <button
              type="button"
              class="btn btn-primary"
              onclick={() => dispatchPublish(true)}
              disabled={!canPublish || Boolean(busyMessage)}
            >
              <Icon name="send" size={14} />
              <span>{i18n.t.studio.publishNowBtn}</span>
            </button>
          </div>
        </div>

        {#if batchOpen}
          <StudioBatchDrawer
            targets={studioTargets}
            selected={batchTargets}
            staggerHours={batchStaggerHours}
            renderedClipCount={renderedClips.length}
            disabled={Boolean(busyMessage)}
            onToggleTarget={(t, checked) => {
              batchTargets[t] = checked;
            }}
            onStaggerChange={(h) => {
              batchStaggerHours = h;
            }}
            onApplyCampaignPreset={applyCampaignPreset}
            onDispatch={dispatchBatch}
            onDispatchDrip={dispatchDripCampaign}
          />
        {/if}
      </section>
    </div>
  </div>

  {#if toast}
    <FloatingToast
      kind={toast.kind}
      text={toast.text}
      actionLabel={toast.showAiLink ? i18n.t.studio.openAiSettingsBtn : undefined}
      actionIcon={toast.showAiLink ? 'sliders' : undefined}
      onAction={toast.showAiLink
        ? () => {
            toast = null;
            onOpenAiSettings();
          }
        : undefined}
      onDismiss={() => (toast = null)}
    />
  {/if}
</div>

<style>
  .studio {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  .import-panel {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .import-bar {
    display: flex;
    gap: 12px;
    align-items: flex-end;
    flex-wrap: wrap;
  }

  .path-input-row {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .path-input-row .input {
    flex: 1 1 auto;
    min-width: 0;
  }

  .load-path-btn {
    flex-shrink: 0;
    white-space: nowrap;
  }

  .auto-whisper-row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  .context-bar {
    padding-top: 10px;
    border-top: 1px solid var(--border);
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }

  .whisper-guide-banner {
    border-color: var(--amber-border);
    background: var(--amber-soft);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .whisper-guide-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .whisper-guide-body {
    margin: 0;
    font-size: 13px;
    color: var(--text-secondary);
    line-height: 1.45;
  }

  .whisper-guide-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .dl-stage {
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .busy-stack {
    display: flex;
    flex-direction: column;
    gap: 6px;
    width: 100%;
  }

  .render-prog-meta {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 8px;
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .sub-editor-wrap {
    margin-top: 10px;
  }

  .sched-presets {
    margin-top: 6px;
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .sched-chip {
    min-height: 28px;
    padding: 3px 9px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border);
    background: var(--bg-inset);
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 600;
  }

  .sched-chip:hover {
    border-color: var(--accent);
    color: var(--text);
  }

  .sched-chip.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent);
  }

  .recent-bar {
    padding-top: 10px;
    border-top: 1px solid var(--border);
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }

  .recent-label {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-muted);
    white-space: nowrap;
  }

  .recent-list {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    min-width: 0;
  }

  .recent-pill {
    display: inline-flex;
    align-items: stretch;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    overflow: hidden;
    max-width: 240px;
  }

  .recent-pill.active {
    border-color: var(--accent);
    background: var(--accent-soft);
  }

  .recent-open {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 5px 9px;
    border: none;
    background: transparent;
    color: var(--text);
    font-size: 12px;
    font-weight: 600;
    min-width: 0;
  }

  .recent-open:hover {
    background: var(--bg-hover);
  }

  .recent-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .recent-dur {
    font-size: 11px;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .recent-del {
    display: inline-grid;
    place-items: center;
    width: 26px;
    border: none;
    border-left: 1px solid var(--border);
    background: transparent;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .recent-del:hover {
    background: var(--bg-hover);
    color: var(--danger);
  }

  .import-left {
    flex: 1 1 320px;
    min-width: 0;
  }

  .import-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .inline-row {
    display: inline-flex;
    align-items: center;
    gap: 7px;
  }

  .studio-grid {
    display: grid;
    grid-template-columns: minmax(0, 1.06fr) minmax(0, 1fr);
    gap: 16px;
    align-items: start;
  }

  .col {
    display: flex;
    flex-direction: column;
    gap: 14px;
    min-width: 0;
  }

  .card-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    flex-wrap: wrap;
    gap: 10px;
    margin-bottom: 14px;
  }

  .head-btn-row {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .presets {
    margin-top: 14px;
    padding-top: 12px;
    border-top: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .embedded-section {
    margin-top: 0;
    padding-top: 0;
    border-top: none;
  }

  .save-badge {
    margin-left: auto;
  }

  .stage-head {
    gap: 10px;
  }

  .stage-title-group {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 10px;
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

  .stage-pane[hidden] {
    display: none;
  }

  .tools-deck-panel {
    padding: 0;
    overflow: hidden;
  }

  .tool-tabs {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    padding: 10px 12px 0;
    border-bottom: 1px solid var(--border);
    background: var(--bg-surface);
  }

  .tool-tab {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 36px;
    padding: 6px 11px;
    border: 1px solid transparent;
    border-bottom: none;
    border-radius: var(--radius-sm) var(--radius-sm) 0 0;
    background: transparent;
    color: var(--text-muted);
    font-size: 12px;
    font-weight: 600;
    transition: color 140ms ease, background-color 140ms ease;
  }

  .tool-tab:hover {
    color: var(--text);
  }

  .tool-tab.active {
    background: var(--bg-elevated);
    border-color: var(--border);
    color: var(--accent);
    font-weight: 700;
  }

  .tool-count {
    font-size: 10.5px;
    padding: 1px 6px;
  }

  .tab-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--accent);
  }

  .tool-body {
    padding: 14px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .deck-empty-hint {
    margin: 0;
    font-size: 12.5px;
    color: var(--text-muted);
    line-height: 1.5;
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

  .vision-select-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px;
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

  .auto-track-guide {
    font-size: 11.5px;
    color: var(--text-secondary);
    padding-top: 6px;
    border-top: 1px dashed var(--border);
    line-height: 1.45;
  }

  .chapters-deck {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .chapter-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
    max-height: 280px;
    overflow: auto;
  }

  .chapter-row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 12px;
    font-size: 13px;
    padding: 8px 10px;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: var(--bg-inset);
    color: var(--text);
    text-align: left;
    transition: border-color 140ms ease, background-color 140ms ease;
  }

  .chapter-row:hover {
    border-color: var(--accent-border);
    background: var(--bg-elevated);
  }

  .chap-time {
    color: var(--accent);
    min-width: 48px;
    font-weight: 600;
  }

  .chap-title {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .yt-mobile-embedded {
    padding-top: 8px;
    border-top: 1px solid var(--border);
  }

  .publish-media-card {
    padding: 12px 13px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border-strong);
    background: var(--bg-inset);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .publish-media-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
    font-size: 13px;
  }

  .publish-media-badges {
    display: inline-flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
  }

  .publish-media-meta {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .publish-media-file {
    color: var(--text);
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 100%;
  }

  .publish-media-select-wrap {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .publish-media-empty {
    margin: 0;
    font-size: 12px;
    color: var(--text-muted);
  }

  .publish-media-warn {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
    padding: 8px 10px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--amber-border);
    background: var(--amber-soft);
    color: var(--text);
    font-size: 12px;
    line-height: 1.45;
  }

  .composer-panel {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .composer-panel .card-head {
    margin-bottom: 0;
  }

  .segmented-tabs {
    display: grid;
    grid-template-columns: repeat(6, minmax(0, 1fr));
    gap: 4px;
    padding: 4px;
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    border: 1px solid var(--border);
  }

  .seg-tab {
    min-height: 36px;
    padding: 6px 6px;
    border: 1px solid transparent;
    background: transparent;
    border-radius: var(--radius-sm);
    font-size: 12px;
    font-weight: 600;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    transition: background-color 140ms ease, color 140ms ease, border-color 140ms ease;
  }

  .seg-tab:hover {
    color: var(--text);
  }

  .seg-tab.active {
    background: var(--accent);
    color: var(--accent-ink);
    font-weight: 700;
  }

  .form {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .counter {
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .counter.over {
    color: var(--danger);
    font-weight: 700;
  }

  .budget-bar {
    height: 4px;
    margin-top: 6px;
    border-radius: 999px;
    background: var(--bg-inset);
    overflow: hidden;
  }

  .budget-fill {
    height: 100%;
    background: var(--accent);
    border-radius: 999px;
    transition: width 140ms ease;
  }

  .budget-fill.over {
    background: var(--danger);
  }

  .variant-pills {
    display: flex;
    flex-direction: column;
    gap: 5px;
    margin-top: 7px;
  }

  .variant-btn {
    display: flex;
    align-items: center;
    gap: 8px;
    text-align: left;
    padding: 7px 10px;
    background: var(--bg-inset);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    font-size: 12.5px;
    color: var(--text-secondary);
    transition: border-color 140ms ease, color 140ms ease;
  }

  .variant-btn:hover {
    color: var(--text);
    border-color: var(--accent);
  }

  .variant-score {
    font-size: 11px;
    font-weight: 700;
    color: var(--accent);
    background: var(--accent-soft);
    padding: 2px 6px;
    border-radius: 4px;
  }

  .hint-warn {
    margin-top: 5px;
    font-size: 12px;
    color: var(--amber);
  }

  .mobile-prev-head {
    margin-bottom: 10px;
  }

  .yt-mobile-card-row {
    display: grid;
    grid-template-columns: 200px minmax(0, 1fr);
    gap: 12px;
    align-items: start;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    overflow: hidden;
  }

  .yt-mobile-thumb-side {
    width: 100%;
  }

  .yt-mobile-thumb-wrap {
    position: relative;
    width: 100%;
    aspect-ratio: 16 / 9;
    background: var(--bg-canvas);
    overflow: hidden;
  }

  .yt-mobile-thumb {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .yt-mobile-empty {
    width: 100%;
    height: 100%;
    padding: 12px;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 6px;
    text-align: center;
    font-size: 12px;
    color: var(--text-muted);
  }

  .yt-mobile-dur {
    position: absolute;
    right: 6px;
    bottom: 6px;
    padding: 2px 5px;
    border-radius: 4px;
    background: rgba(11, 13, 18, 0.86);
    color: #f4f6fa;
    font-size: 11px;
    font-weight: 600;
  }

  .yt-mobile-meta {
    padding: 9px 11px;
  }

  .yt-mobile-title {
    font-size: 13px;
    font-weight: 700;
    line-height: 1.35;
    color: var(--text);
    display: -webkit-box;
    line-clamp: 2;
    -webkit-line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    overflow-wrap: anywhere;
  }

  .yt-mobile-title.placeholder {
    color: var(--text-muted);
    font-weight: 500;
  }

  .th-chain-bar {
    margin-top: 6px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
  }

  .field-hint {
    margin-top: 6px;
    font-size: 12px;
    color: var(--text-muted);
    line-height: 1.45;
  }

  .privacy-hint-row {
    margin-top: 6px;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }

  .privacy-hint-row .field-hint {
    margin-top: 0;
    color: var(--amber);
    flex: 1 1 200px;
  }

  .info-note {
    padding: 10px 12px;
    background: var(--bg-inset);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    font-size: 12.5px;
    color: var(--text-secondary);
    line-height: 1.5;
  }

  .warn-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 12.5px;
  }

  .publish-bar {
    padding-top: 14px;
    border-top: 1px solid var(--border);
    display: flex;
    justify-content: space-between;
    align-items: flex-end;
    flex-wrap: wrap;
    gap: 12px;
  }

  .sched-field {
    flex: 1 1 200px;
    min-width: 0;
  }

  .pub-btns {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .shorts-meta-grid {
    align-items: end;
  }

  @media (max-width: 1480px) {
    .segmented-tabs {
      grid-template-columns: repeat(3, minmax(0, 1fr));
    }
  }

  @media (max-width: 1080px) {
    .studio-grid {
      grid-template-columns: minmax(0, 1fr);
    }
  }

  @media (max-width: 640px) {
    .segmented-tabs {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
    .seg-tab,
    .stage-mode-btn,
    .tool-tab,
    .recent-open,
    .recent-del,
    .sched-chip {
      min-height: 44px;
    }
    .recent-del {
      width: 38px;
    }
    .yt-mobile-card-row,
    .framing-grid,
    .vision-select-grid {
      grid-template-columns: 1fr;
    }
    .path-input-row {
      flex-wrap: wrap;
    }
    .preset-card {
      flex-direction: column;
      align-items: stretch;
    }
  }
</style>
