<script lang="ts">
  import { onDestroy, onMount, tick } from 'svelte';
  import {
    api,
    buildBrowserPreviewMontagePlans,
    buildBrowserPreviewVisionStatus,
    formatDuration,
    isTauriRuntime,
    mediaUrlFromPath,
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
  import StudioProDrawer from '../components/StudioProDrawer.svelte';
  import StudioWorkflowBar from '../components/StudioWorkflowBar.svelte';
  import SubtitleEditorDrawer from '../components/SubtitleEditorDrawer.svelte';
  import VerticalFeedPreview from '../components/VerticalFeedPreview.svelte';
  import VideoClipPreview from '../components/VideoClipPreview.svelte';
  import StudioChaptersTab from '../components/studio/StudioChaptersTab.svelte';
  import StudioClipsTab from '../components/studio/StudioClipsTab.svelte';
  import StudioFramingTab from '../components/studio/StudioFramingTab.svelte';
  import StudioImportBar from '../components/studio/StudioImportBar.svelte';
  import StudioSeoComposer from '../components/studio/StudioSeoComposer.svelte';
  import { i18n } from '../i18n/index.svelte';
  import {
    appendSavedAtToJson,
    applyPresetToFramingState,
    buildClipExclusionList,
    buildMontageExclusionList,
    buildStudioDirtyFingerprint,
    createManualClipPreset,
    createManualMontagePlan,
    hashStudioFingerprint,
    mergeVariationClips,
    mergeVariationMontages,
    mutateMontageSegments,
    removeClipPreset,
    removeMontagePlan,
    syncMontagePlanSegments,
    updateClipPreset,
    updateMontagePlanMeta,
  } from '../studioReducer';
  import {
    createStudioHistory,
    pushStudioHistory,
    redoStudioHistory,
    undoStudioHistory,
    type StudioEditSnapshot,
  } from '../studioHistory';
  import {
    computeMontageDurationSec,
    parseWorkspaceSnapshot,
    requiredVisionModelsFor,
    resolveTargetMediaChoice,
    upsertManualTrackKeyframe,
  } from '../studioWorkspace';
  import type {
    AppConfig,
    AudioPeak,
    AutoQcReport,
    ChapterMarker,
    ClipBuilderMode,
    ClipPreset,
    ClipResult,
    ContentTemplate,
    EncoderCapabilities,
    ExcludedMontageHint,
    ExcludedRange,
    FaceTrackKeyframe,
    MontagePlan,
    MontageSegment,
    Platform,
    PlatformPayload,
    PreflightReport,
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
    onIdleStateChange?: (canUnmount: boolean) => void;
    onOpenAiSettings: () => void;
    onOpenSettings?: (subTab: 'accounts' | 'advanced') => void;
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
    onIdleStateChange,
    onOpenAiSettings,
    onOpenSettings,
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
  let project = $state.raw<ProjectImport | null>(null);
  let recentProjects = $state.raw<ProjectImport[]>([]);
  let seo = $state.raw<SeoPackage | null>(null);
  let activeTarget = $state<StudioTarget>('youtube');
  let previewStageMode = $state<'split' | 'source' | 'clip'>('split');
  let leftToolTab = $state<StudioLeftToolTab>('clips');
  let selectedPresetId = $state<string | null>(null);
  let publishMediaOverrides = $state<Partial<Record<StudioTarget, string>>>({});
  let videoPreviewRef: VideoClipPreview | null = $state(null);
  let verticalPreviewRef: VerticalFeedPreview | null = $state(null);
  let scheduleLocal = $state('');
  let appliedSlotNotice = $state<string | null>(null);
  let pendingSlotForHydration = $state(false);
  let lastAppliedSeq = 0;
  let lastAppliedTrendSeq = 0;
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
  let whisperProgress = $state.raw<WhisperDownloadProgress | null>(null);
  let renderProgress = $state.raw<RenderProgressEvent | null>(null);
  let encoderCaps = $state.raw<EncoderCapabilities | null>(null);
  let wordCount = $state(0);
  let audioPeaks = $state.raw<AudioPeak[]>([]);
  let subtitleEditorOpen = $state(false);
  let studioMounted = true;
  let cancelBatchRenderRequested = false;
  let complianceSeq = 0;

  $effect(() => {
    if (suggestedScheduleLocal && suggestedScheduleSeq > lastAppliedSeq) {
      scheduleLocal = suggestedScheduleLocal;
      lastAppliedSeq = suggestedScheduleSeq;
      appliedSlotNotice = suggestedScheduleLocal.replace('T', ' ');
      pendingSlotForHydration = true;
      activeSchedPreset = null;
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
  let visionStatus = $state.raw<VisionStatus | null>(null);
  let visionSubjectMode = $state('auto');
  let visionModelTier = $state('light');
  let autoWhisperOnImport = $state(true);
  let downloadingVision = $state(false);
  let deletingVisionModel = $state<string | null>(null);
  let confirmDeleteVisionModel = $state<string | null>(null);
  let visionProgress = $state.raw<VisionDownloadProgress | null>(null);
  let manageVisionModels = $state(false);
  let retrackTimer: ReturnType<typeof setTimeout> | null = null;
  let syncedCfgVisionKey = '';

  let clipBuilderMode = $state<ClipBuilderMode>('standalone');
  let montagePlans = $state.raw<MontagePlan[]>([]);
  let selectedMontageId = $state<string | null>(null);
  let montageSegments = $state.raw<MontageSegment[]>([]);
  let montageTransition = $state<'cut' | 'crossfade'>('cut');
  let dismissedClipRanges = $state<ExcludedRange[]>([]);
  let dismissedMontages = $state<ExcludedMontageHint[]>([]);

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
  let renderedClip = $state.raw<ClipResult | null>(null);
  let renderedClips = $state.raw<ClipResult[]>([]);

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
      appliedSlotNotice = null;
      pendingSlotForHydration = false;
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
  let thIsMadeWithAi = $state(false);

  // Phase 1B/1D: Smart Preflight & Auto-QC state
  let preflightReport = $state.raw<PreflightReport | null>(null);
  let runningPreflight = $state(false);
  let autoQcReport = $state.raw<AutoQcReport | null>(null);
  let runningAutoQc = $state(false);
  let clipRangeVersion = 0;
  let faceTrackSeq = 0;
  let titleLintSeq = 0;
  let titleLintTimer: ReturnType<typeof setTimeout> | null = null;

  // Phase 1E: Undo/Redo history stack for clip/framing/montage edits
  let historyStack = $state.raw(createStudioHistory());
  let canUndo = $derived(historyStack.past.length > 0);
  let canRedo = $derived(historyStack.future.length > 0);

  function captureEditSnapshot(): StudioEditSnapshot {
    return {
      clipStart,
      clipEnd,
      clipPanX,
      clipCropMode,
      montageSegments,
      recommendedClips: project?.recommended_clips ?? [],
      montagePlans,
      selectedMontageId,
      selectedPresetId,
      montageTransition,
    };
  }

  function recordHistoryBeforeEdit() {
    if (hydratingWorkspace) return;
    historyStack = pushStudioHistory(historyStack, captureEditSnapshot());
  }

  function applyEditSnapshot(snap: StudioEditSnapshot) {
    clipStart = snap.clipStart;
    clipEnd = snap.clipEnd;
    clipPanX = snap.clipPanX;
    clipCropMode = snap.clipCropMode;
    montageSegments = snap.montageSegments;
    montagePlans = snap.montagePlans ?? montagePlans;
    selectedMontageId = snap.selectedMontageId ?? null;
    selectedPresetId = snap.selectedPresetId ?? null;
    montageTransition = snap.montageTransition ?? 'cut';
    if (project) {
      project = { ...project, recommended_clips: snap.recommendedClips };
    }
    clipRangeVersion += 1;
    trackKeyframes = [];
    manualFocusCount = 0;
  }

  function handleRangeChange(s: number, e: number) {
    const maxDur = Math.max(1, project?.probe?.duration_sec ?? Math.max(60, e));
    const clampedStart = Math.round(Math.max(0, Math.min(s, Math.max(0, maxDur - 0.5))) * 10) / 10;
    const clampedEnd = Math.round(Math.min(maxDur, Math.max(clampedStart + 0.5, e)) * 10) / 10;
    recordHistoryBeforeEdit();
    clipStart = clampedStart;
    clipEnd = clampedEnd;
    clipRangeVersion += 1;
    trackKeyframes = [];
    manualFocusCount = 0;
    if (autoTrackFace && isTauriRuntime()) {
      scheduleRetrackPreview();
    }
  }

  function handleUndo() {
    const res = undoStudioHistory(historyStack, captureEditSnapshot());
    if (!res.restored) return;
    historyStack = res.stack;
    applyEditSnapshot(res.restored);
  }

  function handleRedo() {
    const res = redoStudioHistory(historyStack, captureEditSnapshot());
    if (!res.restored) return;
    historyStack = res.stack;
    applyEditSnapshot(res.restored);
  }

  function handleStudioKeydown(e: KeyboardEvent) {
    if (!isActive || !project) return;
    if (typeof document !== 'undefined' && document.querySelector('[aria-modal="true"]') !== null) {
      return;
    }
    const target = e.target as HTMLElement | null;
    const tag = target?.tagName;
    if (
      tag === 'INPUT' ||
      tag === 'TEXTAREA' ||
      tag === 'SELECT' ||
      target?.isContentEditable
    ) {
      return;
    }

    const mod = e.ctrlKey || e.metaKey;
    if (mod && e.key.toLowerCase() === 'z' && !e.shiftKey) {
      e.preventDefault();
      handleUndo();
      return;
    }
    if (mod && (e.key.toLowerCase() === 'y' || (e.shiftKey && e.key.toLowerCase() === 'z'))) {
      e.preventDefault();
      handleRedo();
      return;
    }
    if (mod || e.altKey) return;

    const maxDur = project.probe?.duration_sec ?? 60;
    const lower = e.key.toLowerCase();
    if (e.code === 'Space') {
      e.preventDefault();
      if (previewStageMode === 'clip') {
        verticalPreviewRef?.togglePlay();
      } else {
        videoPreviewRef?.togglePlay();
      }
    } else if (lower === 'k') {
      e.preventDefault();
      videoPreviewRef?.pause();
      verticalPreviewRef?.pause();
    } else if (lower === 'j') {
      e.preventDefault();
      videoPreviewRef?.seekBy(-5);
    } else if (lower === 'l') {
      e.preventDefault();
      videoPreviewRef?.seekBy(5);
    } else if (e.key === 'ArrowLeft') {
      e.preventDefault();
      videoPreviewRef?.seekBy(-1);
    } else if (e.key === 'ArrowRight') {
      e.preventDefault();
      videoPreviewRef?.seekBy(1);
    } else if (lower === 'i') {
      e.preventDefault();
      const t = videoPreviewRef?.getCurrentTime() ?? clipStart;
      const nextStart = Math.max(0, Math.min(t, Math.max(0, clipEnd - 0.5)));
      handleRangeChange(nextStart, clipEnd);
    } else if (lower === 'o') {
      e.preventDefault();
      const t = videoPreviewRef?.getCurrentTime() ?? clipEnd;
      const nextEnd = Math.min(maxDur, Math.max(clipStart + 0.5, t));
      handleRangeChange(clipStart, nextEnd);
    }
  }

  // Reusable Hook / Template library
  let templatesOpen = $state(false);
  let templates = $state.raw<ContentTemplate[]>([]);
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
  let batchStaggerSeconds = $state(7200);
  let copiedActive = $state(false);
  let copiedTimer: ReturnType<typeof setTimeout> | null = null;
  let aiEnhanced = $state(false);
  let busyAction = $state<
    | 'import'
    | 'whisper'
    | 'ai'
    | 'ai_clips'
    | 'ai_clips_more'
    | 'ai_montage'
    | 'ai_montage_more'
    | 'render'
    | 'render_batch'
    | 'thumb'
    | 'publish'
    | null
  >(null);
  let activeSchedPreset = $state<'plus2h' | 'tomorrow19' | 'weekend19' | null>(null);

  let titleAudit = $state<TitleScore | null>(null);
  let videoWarnings = $state.raw<string[]>([]);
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
      subtitleEditorOpen = false;
    }
  });

  $effect(() => {
    const canUnmount =
      busyAction === null &&
      !downloadingWhisper &&
      !downloadingVision &&
      !trackingBusy &&
      !detectingChaptersBusy &&
      saveIndicator !== 'saving';
    onIdleStateChange?.(canUnmount);
  });

  function buildWorkspacePayload(): Omit<StudioWorkspaceSnapshot, 'saved_at'> | null {
    if (!project) return null;
    return {
      schema_version: 1,
      project_path_input: projectPathInput,
      project,
      seo,
      word_count: wordCount,
      audio_peaks: audioPeaks,
      narration_source: narrationSource,
      script_file_name: scriptFileName,
      ai_enhanced: aiEnhanced,
      rendered_clips: renderedClips.slice(0, 60),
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
      th_is_made_with_ai: thIsMadeWithAi,
    };
  }

  async function flushPendingAutosave(): Promise<void> {
    if (autoSaveTimer) {
      clearTimeout(autoSaveTimer);
      autoSaveTimer = null;
    }
    if (!isTauriRuntime() || hydratingWorkspace) return;
    const payload = buildWorkspacePayload();
    if (!payload) return;
    const serialized = buildStudioDirtyFingerprint(payload);
    const digest = hashStudioFingerprint(serialized);
    if (digest === lastSavedFingerprint) return;
    const projectId = payload.project.id;
    saveIndicator = 'saving';
    try {
      await api.saveStudioWorkspace(projectId, appendSavedAtToJson(serialized));
      if (project?.id === projectId) {
        lastSavedFingerprint = digest;
        saveIndicator = 'saved';
        recentProjects = [
          { ...payload.project, narration_text: '' },
          ...recentProjects.filter((rp) => rp.id !== payload.project.id),
        ];
      }
    } catch {
      if (project?.id === projectId) saveIndicator = 'idle';
    }
  }

  $effect(() => {
    if (!project || hydratingWorkspace || !isTauriRuntime()) return;
    // Track substantive workspace fields (excluding pure tab flips) without allocating the full
    // 80-field payload on every keystroke; payload is built lazily inside the 1800ms timer.
    void [
      project,
      seo,
      wordCount,
      narrationSource,
      scriptFileName,
      aiEnhanced,
      renderedClips,
      renderedClip,
      selectedPresetId,
      publishMediaOverrides,
      scheduleLocal,
      clipBuilderMode,
      montagePlans,
      selectedMontageId,
      montageSegments,
      montageTransition,
      clipStart,
      clipEnd,
      clipCropMode,
      clipPanX,
      autoTrackFace,
      trackKeyframes,
      burnSubtitles,
      karaokeSubtitles,
      subtitleStyle,
      subtitleFont,
      subtitlePosition,
      subtitleFontSize,
      subtitleMaxWords,
      hookBannerText,
      hookBannerSec,
      outroCtaText,
      removeSilence,
      silenceThresholdDb,
      silenceMinSec,
      voiceEnhance,
      bgmPath,
      bgmVolume,
      targetLufs,
      showProgressBar,
      watermarkPath,
      watermarkOpacity,
      watermarkPosition,
      splitFaceZoom,
      splitFaceX,
      splitFaceY,
      outputFps,
      hwEncoder,
      ytTitle,
      ytDescription,
      ytTagsText,
      ytPlaylistId,
      ytThumbPath,
      ytSrtPath,
      ytFirstComment,
      ytPrivacy,
      shortsTitle,
      shortsDescription,
      shortsTagsText,
      shortsRelatedVideoId,
      shortsFirstComment,
      igCaption,
      igFirstComment,
      ttCaption,
      fbTitle,
      fbCaption,
      fbAsReel,
      fbFirstComment,
      thText,
      thAttachVideo,
      thTopicTag,
      thReplyControl,
      thIsMadeWithAi,
    ];

    const projectId = project.id;
    autoSaveTimer = setTimeout(() => {
      autoSaveTimer = null;
      if (project?.id !== projectId) return;
      const payload = buildWorkspacePayload();
      if (!payload || payload.project.id !== projectId) return;
      const serialized = buildStudioDirtyFingerprint(payload);
      const digest = hashStudioFingerprint(serialized);
      if (digest === lastSavedFingerprint) return;
      saveIndicator = 'saving';
      const fullJson = appendSavedAtToJson(serialized);
      void api
        .saveStudioWorkspace(projectId, fullJson)
        .then(() => {
          if (project?.id !== projectId) return;
          lastSavedFingerprint = digest;
          saveIndicator = 'saved';
          recentProjects = [
            { ...payload.project, narration_text: '' },
            ...recentProjects.filter((rp) => rp.id !== payload.project.id),
          ];
        })
        .catch(() => {
          if (project?.id === projectId) {
            saveIndicator = 'idle';
          }
        });
    }, 1800);

    return () => {
      if (autoSaveTimer) {
        clearTimeout(autoSaveTimer);
        autoSaveTimer = null;
      }
    };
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

  // Clear stale Preflight & Auto-QC reports whenever target, media, schedule, or copy changes.
  $effect(() => {
    void project?.id;
    void activeTarget;
    void activeVideoPath;
    void scheduleLocal;
    void ytTitle;
    void ytDescription;
    void ytTagsText;
    void ytThumbPath;
    void ytSrtPath;
    void ytPrivacy;
    void shortsTitle;
    void shortsDescription;
    void shortsTagsText;
    void igCaption;
    void ttCaption;
    void fbTitle;
    void fbCaption;
    void fbAsReel;
    void thText;
    void thAttachVideo;
    void thTopicTag;
    void thReplyControl;
    void thIsMadeWithAi;
    preflightReport = null;
  });

  $effect(() => {
    void activeVideoPath;
    autoQcReport = null;
  });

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
    // Scan only the first 2 KB of the SRT rather than splitting a multi-hour transcript.
    const sample = raw.length > 2048 ? raw.slice(0, 2048) : raw;
    for (const block of sample.replace(/\r\n/g, '\n').split(/\n{2,}/)) {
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

  async function applyWorkspaceSnapshot(
    snap: StudioWorkspaceSnapshot,
    preservePendingSlot = false,
  ) {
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
      wordCount = snap.word_count ?? snap.word_timestamps?.length ?? 0;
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
        snap.preview_stage_mode === 'clip' && renderedClip
          ? 'clip'
          : snap.preview_stage_mode === 'source'
            ? 'source'
            : 'split';
      leftToolTab = snap.left_tool_tab ?? 'clips';
      if (preservePendingSlot && pendingSlotForHydration) {
        pendingSlotForHydration = false;
      } else {
        scheduleLocal = snap.schedule_local ?? '';
        appliedSlotNotice = null;
        pendingSlotForHydration = false;
      }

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
      dismissedClipRanges = [];
      dismissedMontages = [];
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
      thIsMadeWithAi = Boolean(snap.th_is_made_with_ai);

      subtitleEditorOpen = false;
      videoWarnings = [];
      specsCheckedClean = false;
      preflightReport = null;
      autoQcReport = null;
      historyStack = createStudioHistory();
      clipRangeVersion += 1;
      dismissedWhisperPrompt = narrationSource !== 'none';

      const freshPayload = buildWorkspacePayload();
      lastSavedFingerprint = freshPayload
        ? hashStudioFingerprint(buildStudioDirtyFingerprint(freshPayload))
        : '';
      saveIndicator = 'saved';
    } finally {
      hydratingWorkspace = false;
    }
    void runTitleLint();
    const snapMediaSrc = snap.project.master_video_path ?? snap.project.share_video_path;
    if (wordCount === 0 && snapMediaSrc && isTauriRuntime()) {
      const snapProjectId = snap.project.id;
      void api
        .readLocalSrtIfExists(snap.project.root_dir, snapMediaSrc)
        .then((localSrt) => {
          if (localSrt && localSrt.word_count > 0 && project?.id === snapProjectId) {
            wordCount = localSrt.word_count;
          }
        })
        .catch(() => {});
    }
  }

  onMount(async () => {
    void refreshRecentProjects();
    void refreshTemplates();
    void refreshEncoderCapabilities();

    if (isTauriRuntime()) {
      try {
        const st = await api.getVisionStatus();
        if (studioMounted) visionStatus = st;
      } catch {
        // Non-fatal if vision catalog status check fails on mount
      }
    } else {
      visionStatus = buildBrowserPreviewVisionStatus(visionSubjectMode, visionModelTier);
    }
    if (studioMounted && isTauriRuntime()) {
      try {
        const savedRaw = await api.loadStudioWorkspace(null);
        if (studioMounted && savedRaw && !project) {
          const snap = parseWorkspaceSnapshot(savedRaw);
          if (snap) {
            await applyWorkspaceSnapshot(snap, true);
          }
        }
      } catch {
        // Non-fatal if no previous workspace exists yet
      }
    }
  });

  onDestroy(() => {
    studioMounted = false;
    if (copiedTimer) clearTimeout(copiedTimer);
    if (autoSaveTimer) clearTimeout(autoSaveTimer);
    if (retrackTimer) clearTimeout(retrackTimer);
    if (titleLintTimer) clearTimeout(titleLintTimer);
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
      dismissedClipRanges = [];
      dismissedMontages = [];
      wordCount = 0;
      audioPeaks = [];
      subtitleEditorOpen = false;
      lastPublishedShortId = null;
      ytThumbPath = '';
      ytSrtPath = '';
      ytPlaylistId = '';
      ytFirstComment = '';
      shortsRelatedVideoId = '';
      shortsFirstComment = '';
      igFirstComment = '';
      fbAsReel = true;
      fbFirstComment = '';
      thAttachVideo = false;
      thTopicTag = '';
      thReplyControl = 'everyone';
      thIsMadeWithAi = false;
      appliedSlotNotice = null;
      activeSchedPreset = null;
      videoWarnings = [];
      specsCheckedClean = false;
      preflightReport = null;
      autoQcReport = null;
      historyStack = createStudioHistory();
      clipRangeVersion += 1;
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
      await api.downloadWhisperOffline(modelId, (p) => {
        if (studioMounted) whisperProgress = p;
      });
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
    appliedSlotNotice = null;
    pendingSlotForHydration = false;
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
    await flushPendingAutosave();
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
    if (
      importedProject &&
      project?.id === importedProject.id &&
      !importedProject.narration_text.trim() &&
      mediaSrc
    ) {
      const importedId = importedProject.id;
      let reusedLocal = false;
      try {
        const localSrt = await api.readLocalSrtIfExists(importedProject.root_dir, mediaSrc);
        if (!studioMounted || project?.id !== importedId) return;
        if (localSrt && localSrt.srt.trim()) {
          const plain = srtToPlainText(localSrt.srt);
          let updatedProject: ProjectImport = { ...importedProject, narration_text: plain };
          const regenerated = await api.generateSeo(updatedProject);
          if (!studioMounted || project?.id !== importedId) return;
          regenerated.srt_subtitles = localSrt.srt;
          project = updatedProject;
          wordCount = localSrt.word_count;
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
          if (!studioMounted || project?.id !== importedId) return;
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

      if (
        !reusedLocal &&
        studioMounted &&
        project?.id === importedId &&
        autoWhisperOnImport &&
        whisperStatus?.ready
      ) {
        await runWhisperTranscribe();
      }
    }
  }

  async function resumeProject(saved: ProjectImport) {
    if (!isTauriRuntime()) return;
    await flushPendingAutosave();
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
        const fullProj = (await api.getProject(saved.id).catch(() => null)) ?? saved;
        await activateProject(fullProj, i18n.t.studio.importSuccess);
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
      const serialized = buildStudioDirtyFingerprint(payload);
      const fullJson = appendSavedAtToJson(serialized);
      const savedPath = await api.saveProjectFile(outPath, fullJson);
      await api.saveStudioWorkspace(payload.project.id, fullJson);
      lastSavedFingerprint = hashStudioFingerprint(serialized);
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
      await flushPendingAutosave();
      const raw = await api.loadProjectFile(filePath);
      const snap = parseWorkspaceSnapshot(raw);
      if (!snap) {
        toast = { kind: 'err', text: i18n.t.studio.errInvalidProjectFile };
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

  function resetStudioWorkspaceState() {
    if (autoSaveTimer) {
      clearTimeout(autoSaveTimer);
      autoSaveTimer = null;
    }
    if (retrackTimer) {
      clearTimeout(retrackTimer);
      retrackTimer = null;
    }
    videoPreviewRef?.pause();
    verticalPreviewRef?.pause();
    hydratingWorkspace = true;
    try {
      project = null;
      projectPathInput = '';
      seo = null;
      wordCount = 0;
      audioPeaks = [];
      narrationSource = 'none';
      scriptFileName = null;
      aiEnhanced = false;
      renderedClip = null;
      renderedClips = [];
      selectedPresetId = null;
      publishMediaOverrides = {};
      trackKeyframes = [];
      trackEngineUsed = null;
      manualFocusCount = 0;
      montagePlans = [];
      selectedMontageId = null;
      montageSegments = [];
      dismissedClipRanges = [];
      dismissedMontages = [];
      subtitleEditorOpen = false;
      ytTitle = '';
      ytDescription = '';
      ytTagsText = '';
      ytThumbPath = '';
      ytSrtPath = '';
      ytPlaylistId = '';
      ytFirstComment = '';
      shortsTitle = '';
      shortsDescription = '';
      shortsTagsText = '';
      shortsRelatedVideoId = '';
      shortsFirstComment = '';
      lastPublishedShortId = null;
      igCaption = '';
      igFirstComment = '';
      ttCaption = '';
      fbTitle = '';
      fbCaption = '';
      fbFirstComment = '';
      thText = '';
      thTopicTag = '';
      videoWarnings = [];
      specsCheckedClean = false;
      preflightReport = null;
      autoQcReport = null;
      historyStack = createStudioHistory();
      lastSavedFingerprint = '';
      saveIndicator = 'idle';
    } finally {
      hydratingWorkspace = false;
    }
  }

  async function removeRecentProject(id: string) {
    if (!isTauriRuntime()) return;
    try {
      await api.deleteProject(id);
      recentProjects = recentProjects.filter((p) => p.id !== id);
      if (project?.id === id) {
        resetStudioWorkspaceState();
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
    shortsTitle = pkg.shorts_title?.trim()
      ? pkg.shorts_title.trim().slice(0, 100)
      : pkg.primary_title.includes('#Shorts')
        ? pkg.primary_title.slice(0, 100)
        : `${pkg.primary_title.slice(0, 91)} #Shorts`;
    shortsDescription = pkg.shorts_description?.trim()
      ? pkg.shorts_description.trim()
      : pkg.instagram_caption.includes('#Shorts')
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
    const maxDur = project?.probe?.duration_sec ?? Math.max(30, preset.end_sec);
    const nextFraming = applyPresetToFramingState(
      {
        selectedPresetId,
        clipStart,
        clipEnd,
        clipCropMode,
        clipPanX,
        autoTrackFace,
        burnSubtitles,
        karaokeSubtitles,
        subtitleStyle,
        hookBannerText,
      },
      preset,
      maxDur,
    );
    selectedPresetId = nextFraming.selectedPresetId;
    clipStart = nextFraming.clipStart;
    clipEnd = nextFraming.clipEnd;
    clipPanX = nextFraming.clipPanX;
    burnSubtitles = nextFraming.burnSubtitles;
    autoTrackFace = nextFraming.autoTrackFace;
    clipCropMode = nextFraming.clipCropMode;
    karaokeSubtitles = nextFraming.karaokeSubtitles;
    subtitleStyle = nextFraming.subtitleStyle;
    hookBannerText = nextFraming.hookBannerText;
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

  function handlePanStart() {
    recordHistoryBeforeEdit();
  }

  function handleCropChange(mode: VerticalCropMode, offset: number, recordHistory = true) {
    if (recordHistory) {
      recordHistoryBeforeEdit();
    }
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
    if (!studioMounted || project?.id !== targetProject.id) return targetProject;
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
    const targetProjectId = project?.id ?? null;
    const reqRangeVersion = clipRangeVersion;
    const reqSeq = ++faceTrackSeq;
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
      if (
        !studioMounted ||
        (project?.id ?? null) !== targetProjectId ||
        clipRangeVersion !== reqRangeVersion ||
        reqSeq !== faceTrackSeq
      ) {
        return;
      }
      trackKeyframes = res.keyframes;
      trackEngineUsed = res.engine_used ?? null;
      const engNote = res.engine_used ? ` [${res.engine_used}]` : '';
      toast = {
        kind: 'ok',
        text: `${i18n.t.studio.trackReadyMsg} ${res.keyframes.length} keyframe (${res.face_frames}/${res.frames_analyzed} frame)${engNote}.`,
      };
    } catch (err) {
      if (studioMounted && (project?.id ?? null) === targetProjectId && reqSeq === faceTrackSeq) {
        toast = { kind: 'err', text: String(err) };
      }
    } finally {
      if (reqSeq === faceTrackSeq) {
        trackingBusy = false;
      }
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
      visionStatus = await api.downloadVisionPack(visionSubjectMode, visionModelTier, (p) => {
        if (studioMounted) visionProgress = p;
      });
      await onJobCreated();
      appliedSlotNotice = null;
      pendingSlotForHydration = false;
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
    recordHistoryBeforeEdit();
    const nextSeg: MontageSegment = {
      start_sec: Math.round(clipStart * 10) / 10,
      end_sec: Math.round(clipEnd * 10) / 10,
      role: `${i18n.t.studio.montageCustomRole} ${montageSegments.length + 1}`,
      note: `${formatDuration(clipStart)} - ${formatDuration(clipEnd)}`,
    };
    const nextSegs = mutateMontageSegments(montageSegments, { type: 'add', segment: nextSeg });
    montageSegments = nextSegs;
    if (!selectedMontageId || !montagePlans.some((p) => p.id === selectedMontageId)) {
      const res = createManualMontagePlan(
        montagePlans,
        `${i18n.t.studio.montageNewPlanPrefix} ${montagePlans.length + 1}`,
        nextSegs,
        montageTransition,
      );
      montagePlans = res.plans;
      selectedMontageId = res.created.id;
    } else {
      montagePlans = syncMontagePlanSegments(
        montagePlans,
        selectedMontageId,
        nextSegs,
        montageTransition,
      );
    }
  }

  function moveMontageSegment(index: number, delta: number) {
    recordHistoryBeforeEdit();
    const nextSegs = mutateMontageSegments(
      montageSegments,
      delta < 0 ? { type: 'moveUp', index } : { type: 'moveDown', index },
    );
    montageSegments = nextSegs;
    montagePlans = syncMontagePlanSegments(
      montagePlans,
      selectedMontageId,
      nextSegs,
      montageTransition,
    );
  }

  function removeMontageSegment(index: number) {
    recordHistoryBeforeEdit();
    const nextSegs = mutateMontageSegments(montageSegments, { type: 'remove', index });
    montageSegments = nextSegs;
    montagePlans = syncMontagePlanSegments(
      montagePlans,
      selectedMontageId,
      nextSegs,
      montageTransition,
    );
  }

  function updateMontageSegment(index: number, patch: Partial<MontageSegment>) {
    recordHistoryBeforeEdit();
    const nextSegs = mutateMontageSegments(montageSegments, { type: 'update', index, patch });
    montageSegments = nextSegs;
    montagePlans = syncMontagePlanSegments(
      montagePlans,
      selectedMontageId,
      nextSegs,
      montageTransition,
    );
  }

  function handleMontageTransitionChange(nextTransition: 'cut' | 'crossfade') {
    recordHistoryBeforeEdit();
    montageTransition = nextTransition;
    montagePlans = syncMontagePlanSegments(
      montagePlans,
      selectedMontageId,
      montageSegments,
      nextTransition,
    );
  }

  function createManualMontage() {
    recordHistoryBeforeEdit();
    const initialSegs: MontageSegment[] =
      clipEnd > clipStart + 0.5
        ? [
            {
              start_sec: Math.round(clipStart * 10) / 10,
              end_sec: Math.round(clipEnd * 10) / 10,
              role: `${i18n.t.studio.montageCustomRole} 1`,
              note: `${formatDuration(clipStart)} - ${formatDuration(clipEnd)}`,
            },
          ]
        : [];
    const label = `${i18n.t.studio.montageNewPlanPrefix} ${montagePlans.length + 1}`;
    const res = createManualMontagePlan(montagePlans, label, initialSegs, montageTransition);
    montagePlans = res.plans;
    selectMontagePlan(res.created);
    toast = {
      kind: 'ok',
      text: `${i18n.t.studio.montageNewPlanCreatedMsg} ${res.created.label}`,
    };
  }

  function updateMontagePlan(
    id: string,
    patch: { label?: string; reason?: string; transition?: 'cut' | 'crossfade' },
  ) {
    recordHistoryBeforeEdit();
    montagePlans = updateMontagePlanMeta(montagePlans, id, patch);
  }

  function createManualClipFromRange() {
    if (!project) return;
    const maxDur = project.probe?.duration_sec ?? Math.max(30, clipEnd);
    const defaultLabel = `${i18n.t.studio.manualClipDefaultPrefix} ${project.recommended_clips.length + 1}`;
    const res = createManualClipPreset(
      project.recommended_clips,
      clipStart,
      clipEnd,
      maxDur,
      defaultLabel,
    );
    if (!res.created) return;
    recordHistoryBeforeEdit();
    project = { ...project, recommended_clips: res.clips };
    void selectPreset(res.created, false);
    toast = { kind: 'ok', text: `${i18n.t.studio.manualClipCreatedMsg} ${res.created.label}` };
  }

  function updateRecommendedClip(
    id: string,
    patch: {
      label?: string;
      start_sec?: number;
      end_sec?: number;
      hook_banner_text?: string | null;
      reason?: string;
    },
  ) {
    if (!project) return;
    const maxDur = project.probe?.duration_sec ?? Math.max(30, patch.end_sec ?? clipEnd);
    const res = updateClipPreset(project.recommended_clips, id, patch, maxDur);
    if (!res.updated) return;
    recordHistoryBeforeEdit();
    project = { ...project, recommended_clips: res.clips };
    if (selectedPresetId === id) {
      void selectPreset(res.updated, false);
    }
    toast = { kind: 'ok', text: i18n.t.studio.clipUpdatedMsg };
  }

  async function previewMontagePlayback() {
    if (montageSegments.length === 0) return;
    verticalPreviewRef?.pause();
    previewStageMode = 'source';
    await tick();
    videoPreviewRef?.playMontage(montageSegments);
  }

  function deleteMontagePlan(id: string) {
    const res = removeMontagePlan(montagePlans, id, selectedMontageId);
    if (!res.removed) return;
    recordHistoryBeforeEdit();
    dismissedMontages = [
      ...dismissedMontages,
      {
        label: res.removed.label,
        segments: res.removed.segments.map((s) => ({
          start_sec: s.start_sec,
          end_sec: s.end_sec,
          label: s.role,
        })),
      },
    ];
    montagePlans = res.plans;
    if (selectedMontageId === id) {
      if (res.nextSelected) {
        selectMontagePlan(res.nextSelected);
      } else {
        selectedMontageId = null;
        montageSegments = [];
      }
    }
  }

  function clearAllMontagePlans() {
    recordHistoryBeforeEdit();
    dismissedMontages = [];
    montagePlans = [];
    selectedMontageId = null;
    montageSegments = [];
    toast = { kind: 'ok', text: i18n.t.studio.montageClearedMsg };
  }

  function deleteRecommendedClip(id: string) {
    if (!project) return;
    const res = removeClipPreset(project.recommended_clips, id, selectedPresetId);
    if (!res.removed) return;
    recordHistoryBeforeEdit();
    dismissedClipRanges = [
      ...dismissedClipRanges,
      {
        start_sec: res.removed.start_sec,
        end_sec: res.removed.end_sec,
        label: res.removed.label,
      },
    ];
    project = { ...project, recommended_clips: res.clips };
    if (selectedPresetId === id) {
      if (res.nextSelected) {
        void selectPreset(res.nextSelected, false);
      } else {
        selectedPresetId = null;
      }
    }
  }

  function clearAllRecommendedClips() {
    if (!project) return;
    recordHistoryBeforeEdit();
    dismissedClipRanges = [];
    selectedPresetId = null;
    project = { ...project, recommended_clips: [] };
    toast = { kind: 'ok', text: i18n.t.studio.aiClipsClearedMsg };
  }

  async function runAiHighlightMontages(mode: 'fresh' | 'variation' = 'fresh') {
    if (!isTauriRuntime()) {
      if (mode === 'variation') {
        const variantStep = Math.max(1, montagePlans.length + dismissedMontages.length);
        const demoIncoming = buildBrowserPreviewMontagePlans(
          project?.probe?.duration_sec ?? 300,
          variantStep,
        );
        const { merged, added } = mergeVariationMontages(montagePlans, demoIncoming);
        if (added.length === 0) {
          toast = { kind: 'ok', text: i18n.t.studio.montageNoMoreVariations };
        } else {
          montagePlans = merged;
          selectMontagePlan(added[0]);
          toast = {
            kind: 'ok',
            text: `${i18n.t.studio.montageVariationSuccess} +${added.length}`,
          };
        }
        return;
      }
      dismissedMontages = [];
      const demoPlans = buildBrowserPreviewMontagePlans(project?.probe?.duration_sec ?? 300, 0);
      montagePlans = demoPlans;
      if (demoPlans.length > 0) {
        selectMontagePlan(demoPlans[0]);
      } else {
        selectedMontageId = null;
        montageSegments = [];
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
    const targetProjectId = project.id;
    busyAction = mode === 'variation' ? 'ai_montage_more' : 'ai_montage';
    toast = null;
    try {
      let currentProject = project;
      let currentSrt = seo?.srt_subtitles ?? '';
      const src = currentProject.master_video_path ?? currentProject.share_video_path;
      if (!hasTimedSrtCues(currentSrt) && whisperStatus?.ready && src) {
        busyMessage = i18n.t.studio.busyAiClipsWhisper;
        const srtPath = `${currentProject.root_dir || '.'}/kanalcast_exports/subtitles_whisper.srt`;
        const tr = await api.transcribeVideoDetailed(src, srtPath);
        if (!studioMounted || project?.id !== targetProjectId) return;
        currentSrt = tr.srt;
        wordCount = tr.word_count;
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
          if (!studioMounted || project?.id !== targetProjectId) return;
        }
      }
      busyMessage = i18n.t.studio.busyAiMontage;
      const excluded =
        mode === 'variation' ? buildMontageExclusionList(montagePlans, dismissedMontages) : [];
      const plans = await api.detectAiMontages(
        currentProject,
        currentSrt,
        ytSrtPath || null,
        excluded,
      );
      if (!studioMounted || project?.id !== targetProjectId) return;
      if (mode === 'variation') {
        const { merged, added } = mergeVariationMontages(montagePlans, plans);
        if (added.length === 0) {
          toast = { kind: 'ok', text: i18n.t.studio.montageNoMoreVariations };
        } else {
          montagePlans = merged;
          selectMontagePlan(added[0]);
          toast = {
            kind: 'ok',
            text: `${i18n.t.studio.montageVariationSuccess} +${added.length}`,
          };
        }
      } else {
        dismissedMontages = [];
        montagePlans = plans;
        if (plans.length > 0) {
          selectMontagePlan(plans[0]);
        } else {
          selectedMontageId = null;
          montageSegments = [];
        }
        toast = {
          kind: 'ok',
          text: `${i18n.t.studio.montagePlansSuccess} ${plans.length}`,
        };
      }
    } catch (err) {
      if (studioMounted && project?.id === targetProjectId) {
        toast = { kind: 'err', text: String(err), showAiLink: true };
      }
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

  async function runAiAutoClip(mode: 'fresh' | 'variation' = 'fresh') {
    if (!project) {
      toast = { kind: 'err', text: i18n.t.studio.errNoProject };
      return;
    }
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const targetProjectId = project.id;
    busyAction = mode === 'variation' ? 'ai_clips_more' : 'ai_clips';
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
        if (!studioMounted || project?.id !== targetProjectId) return;
        currentSrt = tr.srt;
        wordCount = tr.word_count;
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
          if (!studioMounted || project?.id !== targetProjectId) return;
        }
      }

      busyMessage = i18n.t.studio.busyAiClips;
      const excluded =
        mode === 'variation'
          ? buildClipExclusionList(currentProject.recommended_clips, dismissedClipRanges)
          : [];
      const clips = await api.detectAiViralClips(
        currentProject,
        currentSrt,
        ytSrtPath || null,
        excluded,
      );
      if (!studioMounted || project?.id !== targetProjectId) return;
      if (mode === 'variation') {
        const { merged, added } = mergeVariationClips(currentProject.recommended_clips, clips);
        if (added.length === 0) {
          toast = { kind: 'ok', text: i18n.t.studio.aiClipsNoMoreVariations };
        } else {
          project = { ...currentProject, recommended_clips: merged };
          void selectPreset(added[0], false);
          toast = {
            kind: 'ok',
            text: `${i18n.t.studio.aiClipsVariationSuccess} +${added.length} ${i18n.t.studio.clipsWord}.`,
          };
        }
      } else {
        dismissedClipRanges = [];
        project = { ...currentProject, recommended_clips: clips };
        if (clips.length > 0) {
          void selectPreset(clips[0], false);
        } else {
          selectedPresetId = null;
        }
        toast = {
          kind: 'ok',
          text: `${i18n.t.studio.aiClipsSuccess} ${clips.length} ${i18n.t.studio.clipsWord}.`,
        };
      }
    } catch (err) {
      if (studioMounted && project?.id === targetProjectId) {
        toast = { kind: 'err', text: String(err), showAiLink: true };
      }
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
    const targetProjectId = project?.id ?? null;
    busyAction = 'thumb';
    busyMessage = i18n.t.studio.busyThumb;
    toast = null;
    try {
      const stamp = Math.max(0, Math.floor(timestampSec));
      const outPath = `${project?.root_dir || '.'}/kanalcast_exports/thumb_${stamp}s.jpg`;
      const saved = await api.captureThumbnail(src, outPath, timestampSec);
      if (!studioMounted || (project?.id ?? null) !== targetProjectId) return;
      await authorizeMediaPreview(saved);
      if (!studioMounted || (project?.id ?? null) !== targetProjectId) return;
      ytThumbPath = saved;
      toast = { kind: 'ok', text: `${i18n.t.studio.thumbCapturedMsg} ${saved}` };
    } catch (err) {
      if (studioMounted && (project?.id ?? null) === targetProjectId) {
        toast = { kind: 'err', text: String(err) };
      }
    } finally {
      busyAction = null;
      busyMessage = null;
    }
  }

  async function runWhisperTranscribe() {
    if (!project) {
      toast = { kind: 'err', text: i18n.t.studio.errNoProject };
      return;
    }
    const src = project.master_video_path ?? project.share_video_path;
    if (!src) {
      toast = { kind: 'err', text: i18n.t.studio.errNoProject };
      return;
    }
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const targetProjectId = project.id;
    busyAction = 'whisper';
    busyMessage = i18n.t.studio.busyWhisper;
    toast = null;
    try {
      const srtPath = `${project.root_dir || '.'}/kanalcast_exports/subtitles_whisper.srt`;
      const tr = await api.transcribeVideoDetailed(src, srtPath);
      if (!studioMounted || project?.id !== targetProjectId) return;
      wordCount = tr.word_count;
      if (seo) {
        seo = { ...seo, srt_subtitles: tr.srt };
      }
      let latestProj = project;
      if (narrationSource !== 'script_file') {
        latestProj = { ...latestProj, narration_text: srtToPlainText(tr.srt) };
        project = latestProj;
        narrationSource = 'whisper_audio';
      }
      ytSrtPath = srtPath;
      let extraChapNote = '';
      if (latestProj.chapters.length <= 1) {
        try {
          const updated = await detectAndApplyChapters(latestProj, tr.srt, false);
          if (!studioMounted || project?.id !== targetProjectId) return;
          latestProj = updated;
          if (updated.chapters.length >= 2) {
            extraChapNote = ` · ${updated.chapters.length} ${i18n.t.studio.chaptersWord}`;
          }
        } catch {
          // Chapter auto-detect is non-fatal after Whisper completes
        }
      }
      if (!aiEnhanced) {
        try {
          const refreshedSeo = await api.generateSeo(latestProj);
          if (!studioMounted || project?.id !== targetProjectId) return;
          refreshedSeo.srt_subtitles = tr.srt;
          applySeo(refreshedSeo);
        } catch {
          // Non-fatal fallback if offline SEO refresh fails
        }
      }
      const wordNote = tr.word_count > 0 ? ` · ${tr.word_count} word-timestamps` : '';
      toast = {
        kind: 'ok',
        text: `${i18n.t.studio.whisperSuccess}${wordNote}${extraChapNote} (${srtPath})`,
      };
    } catch (err) {
      if (studioMounted && project?.id === targetProjectId) {
        toast = { kind: 'err', text: String(err), showAiLink: true };
      }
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
    // Clear stale word-level timings because manual edits invalid old .words.json indices.
    wordCount = 0;
    if (isTauriRuntime()) {
      const targetPath =
        ytSrtPath.trim() || `${project?.root_dir || '.'}/kanalcast_exports/subtitles_edited.srt`;
      try {
        await api.writeSrt(targetPath, nextSrt);
        ytSrtPath = targetPath;
      } catch (err) {
        toast = { kind: 'err', text: String(err) };
        return;
      }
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

  function runTitleLint() {
    if (titleLintTimer) {
      clearTimeout(titleLintTimer);
      titleLintTimer = null;
    }
    const candidate = ytTitle.trim();
    if (!candidate || !isTauriRuntime()) return;
    const seq = ++titleLintSeq;
    const targetProjectId = project?.id ?? null;
    titleLintTimer = setTimeout(() => {
      titleLintTimer = null;
      void api
        .lintTitle(candidate)
        .then((score) => {
          if (studioMounted && seq === titleLintSeq && (project?.id ?? null) === targetProjectId) {
            titleAudit = score;
          }
        })
        .catch(() => {
          // ignore transient lint error
        });
    }, 250);
  }

  async function runAiEnhance() {
    if (!project || !seo) return;
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }

    const targetProjectId = project.id;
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
        if (!studioMounted || project?.id !== targetProjectId) return;
        wordCount = tr.word_count;
        ytSrtPath = srtPath;
        currentSeo = { ...currentSeo, srt_subtitles: tr.srt };
        currentProject = { ...currentProject, narration_text: srtToPlainText(tr.srt) };
        project = currentProject;
        seo = currentSeo;
        narrationSource = 'whisper_audio';
      }

      busyMessage = i18n.t.studio.busyAi;
      const enhanced = await api.enhanceSeoAi(currentProject, currentSeo);
      if (!studioMounted || project?.id !== targetProjectId) return;
      if (enhanced.chapters && enhanced.chapters.length >= 2) {
        project = { ...currentProject, chapters: enhanced.chapters };
      }
      applySeo(enhanced);
      aiEnhanced = true;
      toast = { kind: 'ok', text: i18n.t.studio.aiSuccess };
    } catch (err) {
      if (studioMounted && project?.id === targetProjectId) {
        toast = { kind: 'err', text: String(err), showAiLink: true };
      }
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
    const targetProjectId = project?.id ?? null;
    busyAction = 'render';
    busyMessage = i18n.t.studio.busyRender;
    renderProgress = null;
    toast = null;
    try {
      const srtPath = await prepareSrtForClip();
      if (!studioMounted || (project?.id ?? null) !== targetProjectId) return;
      const sSec = presetOverride.start_sec ?? clipStart;
      const eSec = presetOverride.end_sec ?? clipEnd;
      const isMontage = Boolean(
        presetOverride.montage_segments && presetOverride.montage_segments.length >= 2,
      );
      const outPath = isMontage
        ? `${project?.root_dir || '.'}/kanalcast_exports/montage_9x16_${Math.floor(sSec)}_${presetOverride.montage_segments!.length}sc.mp4`
        : `${project?.root_dir || '.'}/kanalcast_exports/clip_9x16_${Math.floor(sSec)}_${Math.floor(eSec)}.mp4`;
      const preset = buildClipPresetPayload(presetOverride, srtPath);
      const res = await api.renderClip(src, outPath, preset, srtPath, (p) => {
        if (studioMounted && (project?.id ?? null) === targetProjectId) {
          renderProgress = p;
        }
      });
      if (!studioMounted || (project?.id ?? null) !== targetProjectId) return;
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
      if (studioMounted && (project?.id ?? null) === targetProjectId) {
        toast = { kind: 'err', text: String(err) };
      }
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

  async function cancelActiveRender() {
    cancelBatchRenderRequested = true;
    if (isTauriRuntime()) {
      try {
        await api.cancelRender();
      } catch {
        // Ignore IPC cancel error if process already exited
      }
    }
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
    const targetProjectId = project?.id ?? null;
    cancelBatchRenderRequested = false;
    busyAction = 'render_batch';
    busyMessage = i18n.t.studio.renderingAllClips;
    renderProgress = null;
    toast = null;
    let okCount = 0;
    try {
      const srtPath = await prepareSrtForClip();
      if (!studioMounted || (project?.id ?? null) !== targetProjectId) return;
      for (let idx = 0; idx < list.length; idx += 1) {
        if (cancelBatchRenderRequested || !studioMounted || (project?.id ?? null) !== targetProjectId) {
          break;
        }
        const presetItem = list[idx];
        busyMessage = `${i18n.t.studio.renderingAllClips} (${idx + 1}/${list.length})`;
        const outPath = `${project?.root_dir || '.'}/kanalcast_exports/clip_${idx + 1}_${Math.floor(presetItem.start_sec)}_${Math.floor(presetItem.end_sec)}.mp4`;
        const built = buildClipPresetPayload(presetItem, srtPath);
        const res = await api.renderClip(src, outPath, built, srtPath, (p) => {
          if (studioMounted && (project?.id ?? null) === targetProjectId) {
            renderProgress = p;
          }
        });
        if (!studioMounted || (project?.id ?? null) !== targetProjectId) return;
        registerRenderedClip(res);
        okCount += 1;
      }
      if (!studioMounted || (project?.id ?? null) !== targetProjectId) return;
      if (okCount > 0) {
        previewStageMode = 'clip';
      }
      toast = cancelBatchRenderRequested
        ? {
            kind: 'err',
            text: `${i18n.t.studio.renderCancelledMsg} (${okCount}/${list.length})`,
          }
        : {
            kind: 'ok',
            text: `${i18n.t.studio.clipReady}: ${okCount}/${list.length} ${i18n.t.studio.clipsWord}.`,
          };
    } catch (err) {
      if (studioMounted && (project?.id ?? null) === targetProjectId) {
        toast = cancelBatchRenderRequested
          ? { kind: 'err', text: i18n.t.studio.renderCancelledMsg }
          : { kind: 'err', text: String(err) };
      }
    } finally {
      cancelBatchRenderRequested = false;
      busyAction = null;
      busyMessage = null;
      renderProgress = null;
    }
  }

  async function checkCompliance() {
    const targetPath = activeVideoPath;
    if (!targetPath) return;
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const targetProjectId = project?.id ?? null;
    const targetTab = activeTarget;
    const seq = ++complianceSeq;
    specsCheckedClean = false;
    try {
      const warnings = await api.validateVideo(
        targetPath,
        targetToPlatform(targetTab),
        targetTab === 'youtube_shorts',
      );
      if (
        !studioMounted ||
        seq !== complianceSeq ||
        (project?.id ?? null) !== targetProjectId ||
        activeTarget !== targetTab ||
        activeVideoPath !== targetPath
      ) {
        return;
      }
      videoWarnings = warnings;
      if (warnings.length === 0) {
        specsCheckedClean = true;
      }
    } catch (err) {
      if (studioMounted && seq === complianceSeq) {
        videoWarnings = [String(err)];
      }
    }
  }

  async function handleSaveTemplate(name: string) {
    const hookByTarget =
      activeTarget === 'youtube_shorts'
        ? shortsTitle
        : activeTarget === 'youtube'
          ? ytTitle
          : activeTarget === 'facebook'
            ? fbTitle
            : '';
    const captionByTarget =
      activeTarget === 'youtube'
        ? ytDescription
        : activeTarget === 'youtube_shorts'
          ? shortsDescription
          : activeTarget === 'instagram'
            ? igCaption
            : activeTarget === 'tiktok'
              ? ttCaption
              : activeTarget === 'facebook'
                ? fbCaption
                : thText;
    const tagsByTarget =
      activeTarget === 'youtube_shorts'
        ? shortsTagsText
        : activeTarget === 'youtube'
          ? ytTagsText
          : '';
    const firstCommentByTarget =
      activeTarget === 'youtube_shorts'
        ? shortsFirstComment
        : activeTarget === 'youtube'
          ? ytFirstComment
          : activeTarget === 'instagram'
            ? igFirstComment
            : activeTarget === 'facebook'
              ? fbFirstComment
              : '';

    const newTpl: ContentTemplate = {
      id: `tpl-${Date.now()}`,
      name,
      category: activeTarget,
      hook_template: hookByTarget,
      caption_template: captionByTarget,
      hashtags: tagsByTarget,
      first_comment_template: firstCommentByTarget,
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

    const hasHook = tpl.hook_template.trim().length > 0;
    const hasCap = tpl.caption_template.trim().length > 0;
    const hasTags = tpl.hashtags.trim().length > 0;
    const hasComment = tpl.first_comment_template.trim().length > 0;

    if (activeTarget === 'youtube') {
      if (hasHook) ytTitle = tpl.hook_template;
      if (hasCap) ytDescription = tpl.caption_template;
      if (hasTags) ytTagsText = tpl.hashtags;
      if (hasComment) ytFirstComment = tpl.first_comment_template;
    } else if (activeTarget === 'youtube_shorts') {
      if (hasHook) shortsTitle = tpl.hook_template;
      if (hasCap) shortsDescription = tpl.caption_template;
      if (hasTags) shortsTagsText = tpl.hashtags;
      if (hasComment) shortsFirstComment = tpl.first_comment_template;
    } else if (activeTarget === 'instagram') {
      if (hasCap) igCaption = tpl.caption_template;
      if (hasComment) igFirstComment = tpl.first_comment_template;
    } else if (activeTarget === 'tiktok') {
      if (hasCap) ttCaption = tpl.caption_template;
    } else if (activeTarget === 'facebook') {
      if (hasHook) fbTitle = tpl.hook_template;
      if (hasCap) fbCaption = tpl.caption_template;
      if (hasComment) fbFirstComment = tpl.first_comment_template;
    } else if (activeTarget === 'threads') {
      if (hasCap) thText = tpl.caption_template;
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
    batchStaggerSeconds = 7200;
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
        is_made_with_ai: thIsMadeWithAi,
      },
    };
  }

  async function runStudioPreflight() {
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const built = buildTargetDispatch(activeTarget);
    if ('error' in built) {
      toast = { kind: 'err', text: built.error };
      return;
    }
    const targetProjectId = project?.id ?? null;
    const reqTarget = activeTarget;
    let scheduledIso = new Date().toISOString();
    if (scheduleLocal.trim()) {
      const parsedMs = new Date(scheduleLocal).getTime();
      if (Number.isFinite(parsedMs)) scheduledIso = new Date(parsedMs).toISOString();
    }
    runningPreflight = true;
    try {
      const rep = await api.runPreflight(
        {
          project_id: targetProjectId,
          local_video_path: built.localVideoPath,
          scheduled_for: scheduledIso,
          payload: built.payload,
          force_queue: false,
        },
        seo?.srt_subtitles || null,
      );
      if (studioMounted && (project?.id ?? null) === targetProjectId && activeTarget === reqTarget) {
        preflightReport = rep;
      }
    } catch (err) {
      toast = { kind: 'err', text: String(err) };
    } finally {
      runningPreflight = false;
    }
  }

  async function runStudioAutoQc() {
    if (!activeVideoPath) {
      toast = { kind: 'err', text: i18n.t.studio.errNoProject };
      return;
    }
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const targetPath = activeVideoPath;
    runningAutoQc = true;
    try {
      const rep = await api.runVideoAutoQc(targetPath);
      if (studioMounted && activeVideoPath === targetPath) {
        autoQcReport = rep;
      }
    } catch (err) {
      toast = { kind: 'err', text: String(err) };
    } finally {
      runningAutoQc = false;
    }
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

    let scheduledIso: string;
    if (immediate) {
      scheduledIso = new Date().toISOString();
    } else {
      const parsedMs = new Date(scheduleLocal).getTime();
      if (!Number.isFinite(parsedMs)) {
        toast = { kind: 'err', text: i18n.t.studio.errNoScheduleTime };
        return;
      }
      scheduledIso = new Date(parsedMs).toISOString();
    }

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
      appliedSlotNotice = null;
      pendingSlotForHydration = false;
      const localizedStatus =
        (i18n.t.calendar.statusLabels as Record<string, string>)[job.status] ?? job.status;
      toast = {
        kind: 'ok',
        text: `${i18n.platformName(activeTarget)}: ${localizedStatus}${job.release_url ? ` (${job.release_url})` : ''}`,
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

    const trimmedSched = scheduleLocal.trim();
    const baseMs = trimmedSched ? new Date(trimmedSched).getTime() : Date.now();
    if (trimmedSched && Number.isNaN(baseMs)) {
      toast = { kind: 'err', text: i18n.t.studio.errNoScheduleTime };
      return;
    }
    const safeBaseMs = baseMs;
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
        try {
          const safeStaggerSec = Number.isFinite(batchStaggerSeconds)
            ? Math.max(0, Math.min(36_000_000, Math.floor(batchStaggerSeconds)))
            : 0;
          const targetMs = safeBaseMs + idx * safeStaggerSec * 1000;
          const targetDate = new Date(targetMs);
          if (!Number.isFinite(targetMs) || Number.isNaN(targetDate.getTime())) {
            throw new Error(i18n.t.studio.errNoScheduleTime);
          }
          const targetIso = targetDate.toISOString();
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
      appliedSlotNotice = null;
      pendingSlotForHydration = false;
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
      appliedSlotNotice = null;
      pendingSlotForHydration = false;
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

<svelte:window onkeydown={handleStudioKeydown} />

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

  <StudioImportBar
    bind:projectPathInput
    {project}
    {recentProjects}
    {busyMessage}
    {autoWhisperOnImport}
    {narrationSource}
    {whisperStatus}
    {activeContextLabel}
    {saveIndicator}
    bind:appliedSlotNotice
    {showWhisperSetupBanner}
    {downloadingWhisper}
    bind:dismissedWhisperPrompt
    {whisperProgress}
    {activeOfflineModelSizeMb}
    {renderProgress}
    onImportPath={importFromPath}
    onBrowseVideo={browseVideo}
    onBrowseFolder={browseFolder}
    onAttachScript={attachScriptFile}
    onOpenProjectFile={openProjectFile}
    onSaveProjectFile={saveProjectFile}
    onToggleAutoWhisper={(checked) => persistStudioQuickConfig({ auto_whisper_on_import: checked })}
    onClearScript={clearAttachedScript}
    onResumeProject={resumeProject}
    onRemoveRecentProject={removeRecentProject}
    onQuickDownloadWhisper={quickDownloadWhisperOffline}
    {onOpenAiSettings}
    onCancelRender={busyAction === 'render' || busyAction === 'render_batch'
      ? cancelActiveRender
      : undefined}
  />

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
                aria-selected={previewStageMode === 'split'}
                class="stage-mode-btn {previewStageMode === 'split' ? 'active' : ''}"
                onclick={() => {
                  previewStageMode = 'split';
                }}
              >
                {i18n.t.studio.previewTabSplit}
              </button>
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
              class="btn btn-sm btn-ghost"
              onclick={handleUndo}
              disabled={!canUndo}
              title={`${i18n.t.studio.undoBtn} (Ctrl+Z) · ${i18n.t.studio.shortcutsHint}`}
            >
              {i18n.t.studio.undoBtn}
            </button>
            <button
              type="button"
              class="btn btn-sm btn-ghost"
              onclick={handleRedo}
              disabled={!canRedo}
              title={`${i18n.t.studio.redoBtn} (Ctrl+Y)`}
            >
              {i18n.t.studio.redoBtn}
            </button>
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

        <div class="stage-monitors {previewStageMode === 'split' ? 'is-split' : ''}">
          <div class="stage-pane stage-pane-source" hidden={previewStageMode === 'clip'}>
            <VideoClipPreview
              bind:this={videoPreviewRef}
              isActive={isActive && previewStageMode !== 'clip'}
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
              onRangeChange={handleRangeChange}
              onCropChange={handleCropChange}
              onPanStart={handlePanStart}
              onToggleAutoTrack={handleToggleAutoTrack}
              onAnalyzeTrack={runFaceTrackPreview}
              onManualFocusClick={handleManualFocusClick}
              onResetManualFocus={handleResetManualFocus}
              onCaptureFrame={captureFrameAsThumbnail}
              onPlay={() => verticalPreviewRef?.pause()}
              onPickVideo={browseVideo}
              onPickFolder={browseFolder}
            />
          </div>
          <div class="stage-pane stage-pane-clip" hidden={previewStageMode === 'source'}>
            <VerticalFeedPreview
              bind:this={verticalPreviewRef}
              embedded={true}
              isActive={isActive && previewStageMode !== 'source'}
              lazyPreload={previewStageMode === 'split'}
              onPlay={() => videoPreviewRef?.pause()}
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
            <StudioClipsTab
              {project}
              bind:clipBuilderMode
              {clipStart}
              {clipEnd}
              {selectedPresetId}
              {busyAction}
              {busyMessage}
              {montagePlans}
              {selectedMontageId}
              {montageSegments}
              bind:montageTransition
              {montageTotalSec}
              {renderedClip}
              {renderedClips}
              {publishMediaOverrides}
              onRunAiAutoClip={runAiAutoClip}
              onCreateManualClip={createManualClipFromRange}
              onUpdatePreset={updateRecommendedClip}
              onDeletePreset={deleteRecommendedClip}
              onClearPresets={clearAllRecommendedClips}
              onRenderAllRecommended={renderAllRecommendedClips}
              onSelectPreset={selectPreset}
              onRenderPreset={renderSpecificPreset}
              onRunAiMontages={runAiHighlightMontages}
              onCreateManualMontage={createManualMontage}
              onUpdateMontagePlan={updateMontagePlan}
              onDeleteMontagePlan={deleteMontagePlan}
              onClearMontages={clearAllMontagePlans}
              onAddCurrentRangeToMontage={addCurrentRangeToMontage}
              onSelectMontagePlan={selectMontagePlan}
              onPreviewMontageSegment={(startSec, endSec) => {
                verticalPreviewRef?.pause();
                previewStageMode = 'source';
                videoPreviewRef?.playSegment(startSec, endSec);
              }}
              onMoveMontageSegment={moveMontageSegment}
              onUpdateMontageSegment={updateMontageSegment}
              onRemoveMontageSegment={removeMontageSegment}
              onMontageTransitionChange={handleMontageTransitionChange}
              onPreviewMontagePlayback={previewMontagePlayback}
              onRenderHighlightMontage={renderHighlightMontage}
              onOpenRenderedFolder={openRenderedFolder}
              onOpenRenderedClipInPreview={openRenderedClipInPreview}
              onUseClipForShortPlatforms={useClipForShortPlatforms}
            />
          {:else if leftToolTab === 'framing'}
            <StudioFramingTab
              {project}
              {clipCropMode}
              {clipPanX}
              {clipStart}
              {clipEnd}
              {autoTrackFace}
              {trackKeyframes}
              {trackEngineUsed}
              {trackingBusy}
              {manualFocusCount}
              {visionStatus}
              {visionSubjectMode}
              {visionModelTier}
              {activeVisionReady}
              {activeVisionMissingMb}
              {downloadingVision}
              {visionProgress}
              bind:manageVisionModels
              {confirmDeleteVisionModel}
              {deletingVisionModel}
              onCropChange={handleCropChange}
              onPanStart={handlePanStart}
              onRangeChange={handleRangeChange}
              onScheduleRetrackPreview={scheduleRetrackPreview}
              onToggleAutoTrack={handleToggleAutoTrack}
              onResetManualFocus={handleResetManualFocus}
              onRunFaceTrackPreview={runFaceTrackPreview}
              onPersistVisionPatch={persistStudioQuickConfig}
              onDownloadVisionPack={handleStudioDownloadVisionPack}
              onDeleteVisionModel={handleStudioDeleteVisionModel}
            />
          {:else if leftToolTab === 'subtitles' || leftToolTab === 'audio_brand'}
            <StudioProDrawer
              mode={leftToolTab === 'subtitles' ? 'subtitles' : 'audio_brand_export'}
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
              {wordCount}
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

            {#if leftToolTab === 'subtitles' && subtitleEditorOpen}
              <div class="sub-editor-wrap">
                <SubtitleEditorDrawer
                  srtContent={seo?.srt_subtitles ?? ''}
                  {clipStart}
                  {clipEnd}
                  {wordCount}
                  onSave={saveEditedSrt}
                  onClose={() => (subtitleEditorOpen = false)}
                />
              </div>
            {/if}
          {:else}
            <StudioChaptersTab
              {project}
              {detectingChaptersBusy}
              {busyMessage}
              onDetectChapters={runDetectChapters}
              onSyncChaptersToDescription={(chapters) => syncChaptersIntoDescription(chapters, true)}
              onSeekChapter={(startSec) => {
                verticalPreviewRef?.pause();
                previewStageMode = 'source';
                videoPreviewRef?.seekTo(startSec);
              }}
            />
          {/if}
        </div>
      </section>
    </div>

    <StudioSeoComposer
      {project}
      {config}
      {seo}
      {studioTargets}
      bind:activeTarget
      bind:templatesOpen
      {templates}
      {savingTemplate}
      {copiedActive}
      {hasActiveCopy}
      {activeVideoPath}
      {activeMediaInfo}
      bind:specsCheckedClean
      bind:videoWarnings
      {busyAction}
      {busyMessage}
      {aiEnhanced}
      bind:ytTitle
      bind:ytDescription
      bind:ytTagsText
      {ytTagsUsagePct}
      bind:ytPlaylistId
      bind:ytThumbPath
      {ytThumbPreviewUrl}
      bind:ytSrtPath
      bind:ytFirstComment
      bind:ytPrivacy
      {unlockingPreAudit}
      bind:titleAudit
      bind:shortsTitle
      bind:shortsDescription
      bind:shortsTagsText
      {shortsTagsUsagePct}
      bind:shortsRelatedVideoId
      bind:shortsFirstComment
      {lastPublishedShortId}
      bind:igCaption
      bind:igFirstComment
      bind:ttCaption
      bind:fbTitle
      bind:fbCaption
      bind:fbAsReel
      bind:fbFirstComment
      bind:thText
      {thParts}
      {thMaxPartLen}
      {thAnyOver500}
      bind:thAttachVideo
      bind:thTopicTag
      bind:thReplyControl
      bind:thIsMadeWithAi
      {preflightReport}
      {runningPreflight}
      {autoQcReport}
      {runningAutoQc}
      {renderedClips}
      bind:renderedClip
      bind:publishMediaOverrides
      bind:scheduleLocal
      bind:appliedSlotNotice
      bind:activeSchedPreset
      bind:batchOpen
      bind:batchTargets
      bind:batchStaggerSeconds
      {canPublish}
      onCopyActive={copyActivePlatformCopy}
      onCheckCompliance={checkCompliance}
      onRunAiEnhance={runAiEnhance}
      onSaveTemplate={handleSaveTemplate}
      onApplyTemplate={handleApplyTemplate}
      onDeleteTemplate={handleDeleteTemplate}
      onRunTitleLint={runTitleLint}
      onDisablePreAuditLock={disablePreAuditLock}
      onNormalizePlaylistId={normalizePlaylistId}
      onAuthorizeMediaPreview={authorizeMediaPreview}
      onBrowseThumb={browseThumb}
      onBrowseSrt={browseSrt}
      onOpenExternalUrl={openExternalUrl}
      onAppendThreadReply={appendThreadReply}
      onGoToClipBuilder={() => {
        leftToolTab = 'clips';
        previewStageMode = renderedClips.length > 0 ? 'clip' : 'source';
      }}
      onApplyQuickSchedule={applyQuickSchedule}
      onDispatchPublish={dispatchPublish}
      onApplyCampaignPreset={applyCampaignPreset}
      onDispatchBatch={dispatchBatch}
      onDispatchDripCampaign={dispatchDripCampaign}
      onRunPreflight={runStudioPreflight}
      onRunAutoQc={runStudioAutoQc}
      {onOpenSettings}
    />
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

  .studio-grid {
    display: grid;
    grid-template-columns: minmax(0, 1.55fr) minmax(360px, 0.95fr);
    gap: 18px;
    align-items: start;
  }

  .col {
    display: flex;
    flex-direction: column;
    gap: 16px;
    min-width: 0;
  }

  .stage-monitors {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 14px;
    align-items: start;
  }

  .stage-monitors.is-split {
    grid-template-columns: minmax(0, 1.55fr) minmax(220px, 0.85fr);
    padding: 12px;
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    border: 1px solid var(--border);
  }

  .stage-pane {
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
    flex-wrap: wrap;
    max-width: 100%;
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
    padding: 16px 18px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .tool-tabs {
    display: inline-flex;
    flex-wrap: wrap;
    align-self: flex-start;
    gap: 4px;
    padding: 4px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border);
    background: var(--bg-inset);
  }

  .tool-tab {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 34px;
    padding: 5px 11px;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    font-size: 12px;
    font-weight: 600;
    transition: color 140ms ease, background-color 140ms ease, box-shadow 140ms ease;
  }

  .tool-tab:hover {
    color: var(--text);
  }

  .tool-tab.active {
    background: var(--bg-surface);
    border-color: var(--border);
    color: var(--text);
    font-weight: 700;
    box-shadow: var(--shadow-card);
  }

  .tool-count {
    font-size: 10.5px;
    padding: 1px 6px;
  }

  .tab-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--emerald);
  }

  .tool-body {
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .sub-editor-wrap {
    margin-top: 10px;
  }

  @media (max-width: 1240px) {
    .studio-grid {
      grid-template-columns: minmax(0, 1fr);
    }
  }

  @media (max-width: 1120px) {
    .stage-monitors.is-split {
      grid-template-columns: minmax(0, 1fr);
    }
  }

  @media (max-width: 640px) {
    .stage-mode-btn,
    .tool-tab {
      min-height: 44px;
    }
  }
</style>
