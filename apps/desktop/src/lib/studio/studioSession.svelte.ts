import {
  api,
  buildBrowserPreviewMontagePlans,
  buildBrowserPreviewVisionStatus,
  isTauriRuntime,
  pickAudioFile,
  pickImage,
  pickPath,
  pickProjectFile,
  pickSrtFile,
  pickTextFile,
  saveProjectFileDialog,
  srtToPlainText,
} from '../api';
import { i18n } from '../i18n/index.svelte';
import { extractFirstSrtCue } from '../srt';
import {
  buildStudioClipPresetPayload,
  buildStudioTargetDispatch,
  extractTemplateFromStudio,
  formatActivePlatformCopy,
  upsertChaptersInDescription,
} from '../studioPayloads';
import { buildBatchSchedulePlan, buildDripSchedulePlan } from '../studioPublish';
import {
  appendSavedAtToJson,
  buildClipExclusionList,
  buildMontageExclusionList,
  buildStudioDirtyFingerprint,
  hashStudioFingerprint,
  mergeVariationClips,
  mergeVariationMontages,
} from '../studioReducer';
import {
  collectSnapshotMediaPaths,
  extractHydrationSlices,
  serializeWorkspaceState,
  type LeftToolTab,
  type NarrationSource,
  type PreviewStageMode,
} from '../studioSnapshot';
import {
  parseWorkspaceSnapshot,
  resolveTargetMediaChoice,
  upsertManualTrackKeyframe,
} from '../studioWorkspace';
import type {
  AppConfig,
  AudioPeak,
  ChapterMarker,
  ClipPreset,
  ClipResult,
  ContentTemplate,
  EncoderCapabilities,
  MontageSegment,
  Platform,
  PlatformPayload,
  ProjectImport,
  RenderProgressEvent,
  SeoPackage,
  StudioTarget,
  StudioWorkspaceSnapshot,
  VerticalCropMode,
  WhisperDownloadProgress,
  WhisperStatus,
} from '../types';
import { StudioClipsState } from './clipsState.svelte';
import { STUDIO_TARGETS, StudioComposerState } from './composerState.svelte';
import { StudioProState } from './proState.svelte';

export type StudioBusyAction =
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
  | null;

export interface StudioToast {
  kind: 'ok' | 'err';
  text: string;
  showAiLink?: boolean;
}

export interface StudioSessionHost {
  config: AppConfig | null;
  whisperStatus: WhisperStatus | null;
  onJobCreated: () => Promise<void> | void;
  onRefreshStatus?: () => Promise<void> | void;
  onPausePlayers: () => void;
  onPlaySourceSegment: (startSec: number, endSec: number) => Promise<void>;
  onSeekSource: (sec: number) => Promise<void>;
  onPlayMontage: (segments: MontageSegment[]) => Promise<void>;
  onPlayVerticalClip: () => Promise<void>;
}

export function targetToPlatform(target: StudioTarget): Platform {
  return target === 'youtube_shorts' ? 'youtube' : target;
}

/**
 * Component-scoped Svelte 5 session controller for StudioView.
 * Instantiated inside StudioView (never a global singleton) and cleaned up in onDestroy()
 * so Studio 90s idle unmount reclaims 100% of RAM cleanly.
 */
export class StudioSession {
  readonly pro = new StudioProState();
  readonly composer = new StudioComposerState();
  readonly clips = new StudioClipsState();

  private readonly getHost: () => StudioSessionHost;

  project = $state.raw<ProjectImport | null>(null);
  recentProjects = $state.raw<ProjectImport[]>([]);
  seo = $state.raw<SeoPackage | null>(null);
  audioPeaks = $state.raw<AudioPeak[]>([]);
  templates = $state.raw<ContentTemplate[]>([]);
  encoderCaps = $state.raw<EncoderCapabilities | null>(null);
  whisperProgress = $state.raw<WhisperDownloadProgress | null>(null);
  renderProgress = $state.raw<RenderProgressEvent | null>(null);

  projectPathInput = $state<string>('');
  previewStageMode = $state<PreviewStageMode>('split');
  leftToolTab = $state<LeftToolTab>('clips');
  narrationSource = $state<NarrationSource>('none');
  scriptFileName = $state<string | null>(null);
  wordCount = $state<number>(0);
  aiEnhanced = $state<boolean>(false);

  busyAction = $state<StudioBusyAction>(null);
  busyMessage = $state<string | null>(null);
  toast = $state<StudioToast | null>(null);
  saveIndicator = $state<'idle' | 'saving' | 'saved'>('idle');
  hydratingWorkspace = $state<boolean>(false);
  autoWhisperOnImport = $state<boolean>(true);
  downloadingWhisper = $state<boolean>(false);
  dismissedWhisperPrompt = $state<boolean>(false);
  detectingChaptersBusy = $state<boolean>(false);
  subtitleEditorOpen = $state<boolean>(false);
  savingTemplate = $state<boolean>(false);
  hasPendingAutosave = $state<boolean>(false);

  private disposed = false;
  private lastSavedFingerprint = '';
  private autoSaveTimer: ReturnType<typeof setTimeout> | null = null;
  private retrackTimer: ReturnType<typeof setTimeout> | null = null;
  private titleLintTimer: ReturnType<typeof setTimeout> | null = null;
  private copiedTimer: ReturnType<typeof setTimeout> | null = null;
  private cancelBatchRenderRequested = false;

  private workspaceLoadSeq = 0;
  private faceTrackSeq = 0;
  private titleLintSeq = 0;
  private complianceSeq = 0;
  private preflightSeq = 0;
  private autoQcSeq = 0;
  private quickConfigSeq = 0;
  private busySeq = 0;

  private beginBusy(action: StudioBusyAction, message: string | null = null): number {
    const token = ++this.busySeq;
    this.busyAction = action;
    if (message !== null) {
      this.busyMessage = message;
    }
    return token;
  }

  private endBusy(token: number, clearRenderProgress = false) {
    if (!this.disposed && token === this.busySeq) {
      this.busyAction = null;
      this.busyMessage = null;
      if (clearRenderProgress) {
        this.renderProgress = null;
      }
    }
  }

  constructor(getHost: () => StudioSessionHost) {
    this.getHost = getHost;
  }

  readonly activeMediaInfo = $derived(this.resolvedMediaForTarget(this.composer.activeTarget));
  readonly activeVideoPath = $derived(this.activeMediaInfo.path);
  readonly activeSampleSubtitleLine = $derived(extractFirstSrtCue(this.seo?.srt_subtitles ?? ''));

  private lastRenderedSignature = $state<string | null>(null);
  readonly renderSettingsSignature = $derived(
    JSON.stringify([
      this.pro.burnSubtitles,
      this.pro.karaokeSubtitles,
      this.pro.subtitleStyle,
      this.pro.subtitleFont,
      this.pro.subtitlePosition,
      this.pro.subtitleFontSize,
      this.pro.subtitleMaxWords,
      this.pro.hookBannerText,
      this.pro.hookBannerSec,
      this.pro.outroCtaText,
      this.pro.removeSilence,
      this.pro.voiceEnhance,
      this.pro.showProgressBar,
      this.pro.watermarkPath,
      this.pro.watermarkOpacity,
      this.pro.watermarkPosition,
      this.clips.clipCropMode,
      this.clips.clipPanX,
      this.clips.autoTrackFace,
      this.clips.clipBuilderMode,
      Math.round(this.clips.clipStart * 10),
      Math.round(this.clips.clipEnd * 10),
      this.clips.montageTransition,
      this.clips.montageSegments.map(
        (s) => `${Math.round(s.start_sec * 10)}-${Math.round(s.end_sec * 10)}`,
      ),
    ]),
  );
  readonly renderSettingsDirty = $derived(
    Boolean(
      this.clips.renderedClip &&
        this.lastRenderedSignature !== null &&
        this.lastRenderedSignature !== this.renderSettingsSignature,
    ),
  );

  readonly canPublish = $derived(
    this.composer.activeTarget === 'threads'
      ? this.composer.thAttachVideo
        ? Boolean(this.activeVideoPath)
        : this.composer.thParts.length > 0
      : Boolean(this.activeVideoPath),
  );

  readonly hasPreparedAssets = $derived(
    Boolean(
      this.clips.renderedClip ||
        this.aiEnhanced ||
        this.composer.ytSrtPath.trim() ||
        this.composer.hasActiveCopy,
    ),
  );

  get showWhisperSetupBanner(): boolean {
    return (
      this.project !== null &&
      this.narrationSource === 'none' &&
      !this.getHost().whisperStatus?.ready &&
      !this.dismissedWhisperPrompt
    );
  }

  get activeOfflineModelSizeMb(): number {
    const host = this.getHost();
    const models = host.whisperStatus?.models ?? [];
    const targetId =
      host.config?.whisper_offline_model ||
      host.whisperStatus?.active_model_id ||
      'large-v3-turbo-q5_0';
    return models.find((m) => m.id === targetId)?.size_mb ?? 547;
  }

  get activeContextLabel(): string {
    const host = this.getHost();
    if (this.narrationSource === 'script_file') {
      return this.scriptFileName
        ? `${i18n.t.studio.contextScriptTxt} (${this.scriptFileName})`
        : i18n.t.studio.contextScriptTxt;
    }
    if (this.narrationSource === 'whisper_audio') return i18n.t.studio.contextWhisperDone;
    if (host.whisperStatus?.ready) return i18n.t.studio.contextWhisperAuto;
    return i18n.t.studio.contextMetadataOnly;
  }

  readonly canUnmountWhenIdle = $derived(
    this.busyAction === null &&
      !this.downloadingWhisper &&
      !this.clips.downloadingVision &&
      !this.clips.trackingBusy &&
      !this.detectingChaptersBusy &&
      !this.composer.runningAutoQc &&
      !this.composer.runningPreflight &&
      !this.savingTemplate &&
      !this.composer.unlockingPreAudit &&
      !this.hasPendingAutosave &&
      this.saveIndicator !== 'saving',
  );

  isActiveProject(projectId: string | null): boolean {
    return !this.disposed && (this.project?.id ?? null) === projectId;
  }

  syncConfigDefaults(cfg: AppConfig | null) {
    if (!cfg) return;
    if (cfg.vision_subject_mode) {
      this.clips.visionSubjectMode = cfg.vision_subject_mode;
    }
    if (cfg.vision_model_tier) {
      this.clips.visionModelTier = cfg.vision_model_tier;
    }
    if (typeof cfg.auto_whisper_on_import === 'boolean') {
      this.autoWhisperOnImport = cfg.auto_whisper_on_import;
    }
  }

  resolvedMediaForTarget(target: StudioTarget) {
    return resolveTargetMediaChoice({
      target,
      fbAsReel: this.composer.fbAsReel,
      thAttachVideo: this.composer.thAttachVideo,
      project: this.project,
      renderedClips: this.clips.renderedClips,
      activeClip: this.clips.renderedClip,
      overrides: this.composer.publishMediaOverrides,
    });
  }

  buildWorkspacePayload(): Omit<StudioWorkspaceSnapshot, 'saved_at'> | null {
    if (!this.project) return null;
    return serializeWorkspaceState(
      {
        projectPathInput: this.projectPathInput,
        project: this.project,
        seo: this.seo,
        wordCount: this.wordCount,
        audioPeaks: this.audioPeaks,
        narrationSource: this.narrationSource,
        scriptFileName: this.scriptFileName,
        aiEnhanced: this.aiEnhanced,
        previewStageMode: this.previewStageMode,
        leftToolTab: this.leftToolTab,
      },
      this.pro.toSnapshotFields(),
      this.composer.toPersistedFields(),
      this.clips.toPersistedFields(),
    );
  }

  /**
   * Subscribes Svelte 5 reactively to EVERY persisted workspace field (excluding pure tab flips)
   * without running JSON.stringify on every keystroke. Uses the exact same slice projections as
   * `buildWorkspacePayload()` so autosave dependencies can never drift out of sync.
   */
  trackPersistedDependencies(): string | null {
    if (!this.project || this.hydratingWorkspace) return null;
    void this.project;
    void this.projectPathInput;
    void this.seo;
    void this.wordCount;
    void this.audioPeaks;
    void this.narrationSource;
    void this.scriptFileName;
    void this.aiEnhanced;
    void this.pro.toSnapshotFields();
    const comp = this.composer.toPersistedFields();
    void comp;
    void this.clips.toPersistedFields();
    return this.project.id;
  }

  /**
   * Subscribes Svelte 5 reactively to ALL 31 preflight dispatch inputs so stale preflight
   * badges are always cleared immediately on any edit.
   */
  trackPreflightDependencies(cfg: AppConfig | null) {
    void this.project?.id;
    void this.composer.activeTarget;
    void this.activeVideoPath;
    void this.composer.scheduleLocal;
    void this.seo?.srt_subtitles;
    void cfg?.youtube_default_category_id;
    void cfg?.youtube_audit_locked_private;
    void cfg?.tiktok_post_mode;
    void cfg?.meta_page_id;
    void cfg?.meta_ig_user_id;
    void cfg?.threads_user_id;
    void cfg?.tiktok_open_id;
    void cfg?.r2_account_id;
    void cfg?.r2_bucket;
    void this.composer.toComposerFields();
  }

  scheduleDebouncedAutosave(projectId: string): () => void {
    if (this.autoSaveTimer) {
      clearTimeout(this.autoSaveTimer);
      this.autoSaveTimer = null;
    }
    this.hasPendingAutosave = true;
    this.autoSaveTimer = setTimeout(() => {
      this.autoSaveTimer = null;
      this.hasPendingAutosave = false;
      if (!this.isActiveProject(projectId)) return;
      const payload = this.buildWorkspacePayload();
      if (!payload || payload.project.id !== projectId) return;
      const serialized = buildStudioDirtyFingerprint(payload);
      const digest = hashStudioFingerprint(serialized);
      if (digest === this.lastSavedFingerprint) return;
      this.saveIndicator = 'saving';
      const fullJson = appendSavedAtToJson(serialized);
      void api
        .saveStudioWorkspace(projectId, fullJson)
        .then(() => {
          if (!this.isActiveProject(projectId)) return;
          this.lastSavedFingerprint = digest;
          this.saveIndicator = 'saved';
          this.recentProjects = [
            { ...payload.project, narration_text: '' },
            ...this.recentProjects.filter((rp) => rp.id !== payload.project.id),
          ];
        })
        .catch(() => {
          if (this.isActiveProject(projectId)) {
            this.saveIndicator = 'idle';
          }
        });
    }, 1800);

    return () => {
      if (this.autoSaveTimer) {
        clearTimeout(this.autoSaveTimer);
        this.autoSaveTimer = null;
        this.hasPendingAutosave = false;
      }
    };
  }

  async flushPendingAutosave(): Promise<void> {
    if (this.autoSaveTimer) {
      clearTimeout(this.autoSaveTimer);
      this.autoSaveTimer = null;
      this.hasPendingAutosave = false;
    }
    if (!isTauriRuntime() || this.hydratingWorkspace || this.disposed) return;
    const payload = this.buildWorkspacePayload();
    if (!payload) return;
    const serialized = buildStudioDirtyFingerprint(payload);
    const digest = hashStudioFingerprint(serialized);
    if (digest === this.lastSavedFingerprint) return;
    const projectId = payload.project.id;
    this.saveIndicator = 'saving';
    try {
      await api.saveStudioWorkspace(projectId, appendSavedAtToJson(serialized));
      if (this.isActiveProject(projectId)) {
        this.lastSavedFingerprint = digest;
        this.saveIndicator = 'saved';
        this.recentProjects = [
          { ...payload.project, narration_text: '' },
          ...this.recentProjects.filter((rp) => rp.id !== payload.project.id),
        ];
      }
    } catch {
      if (this.isActiveProject(projectId)) {
        this.saveIndicator = 'idle';
      }
    }
  }

  private clearAllTimers() {
    if (this.autoSaveTimer) {
      clearTimeout(this.autoSaveTimer);
      this.autoSaveTimer = null;
      this.hasPendingAutosave = false;
    }
    if (this.retrackTimer) {
      clearTimeout(this.retrackTimer);
      this.retrackTimer = null;
    }
    if (this.titleLintTimer) {
      clearTimeout(this.titleLintTimer);
      this.titleLintTimer = null;
    }
    if (this.copiedTimer) {
      clearTimeout(this.copiedTimer);
      this.copiedTimer = null;
    }
  }

  /**
   * Flushes any dirty pending workspace edits before teardown, cancels all timers,
   * and clears heavy `$state.raw` buffers so 90s idle unmount frees RAM cleanly.
   */
  dispose() {
    if (this.disposed) return;
    if (isTauriRuntime() && !this.hydratingWorkspace && this.project) {
      const payload = this.buildWorkspacePayload();
      if (payload) {
        const serialized = buildStudioDirtyFingerprint(payload);
        const digest = hashStudioFingerprint(serialized);
        if (digest !== this.lastSavedFingerprint) {
          this.lastSavedFingerprint = digest;
          void api
            .saveStudioWorkspace(payload.project.id, appendSavedAtToJson(serialized))
            .catch(() => {});
        }
      }
    }
    if (this.composer.runningAutoQc && isTauriRuntime()) {
      void api.cancelAutoQc().catch(() => {});
    }
    this.disposed = true;
    this.clearAllTimers();
    this.project = null;
    this.recentProjects = [];
    this.seo = null;
    this.audioPeaks = [];
    this.templates = [];
    this.encoderCaps = null;
    this.whisperProgress = null;
    this.renderProgress = null;
    this.composer.clearHeavyRefs();
    this.clips.clearHeavyRefs();
  }

  async init() {
    void this.refreshRecentProjects();
    void this.refreshTemplates();
    void this.refreshEncoderCapabilities();

    if (isTauriRuntime()) {
      try {
        const st = await api.getVisionStatus();
        if (!this.disposed) this.clips.visionStatus = st;
      } catch {
        // Non-fatal
      }
    } else {
      this.clips.visionStatus = buildBrowserPreviewVisionStatus(
        this.clips.visionSubjectMode,
        this.clips.visionModelTier,
      );
    }

    if (!this.disposed && isTauriRuntime()) {
      const loadSeq = ++this.workspaceLoadSeq;
      try {
        const savedRaw = await api.loadStudioWorkspace(null);
        if (this.disposed || loadSeq !== this.workspaceLoadSeq || this.project) return;
        if (savedRaw) {
          const snap = parseWorkspaceSnapshot(savedRaw);
          if (snap) {
            await this.applyWorkspaceSnapshot(snap, true, loadSeq);
          }
        }
      } catch {
        // Non-fatal
      }
    }
  }

  async authorizeMediaPreview(path?: string | null) {
    const trimmed = path?.trim();
    if (!trimmed || !isTauriRuntime()) return;
    try {
      await api.allowMediaPreview(trimmed);
    } catch {
      // Ignore if file no longer exists or is outside allowed media extensions
    }
  }

  async refreshRecentProjects() {
    if (!isTauriRuntime()) return;
    try {
      const list = await api.listProjects();
      if (!this.disposed) this.recentProjects = list;
    } catch {
      // Keep current list on transient SQLite read error
    }
  }

  async refreshTemplates() {
    if (!isTauriRuntime()) return;
    try {
      const list = await api.listTemplates();
      if (!this.disposed) this.templates = list;
    } catch {
      // Keep current templates on transient error
    }
  }

  async refreshEncoderCapabilities() {
    if (!isTauriRuntime()) return;
    try {
      const caps = await api.detectEncoders();
      if (!this.disposed) this.encoderCaps = caps;
    } catch {
      // Fall back silently to CPU default
    }
  }

  async applyWorkspaceSnapshot(
    snap: StudioWorkspaceSnapshot,
    preservePendingSlot = false,
    existingLoadSeq?: number,
  ): Promise<boolean> {
    const loadSeq = existingLoadSeq ?? ++this.workspaceLoadSeq;
    const mediaPaths = collectSnapshotMediaPaths(snap);
    await Promise.all(mediaPaths.map((p) => this.authorizeMediaPreview(p)));
    if (this.disposed || loadSeq !== this.workspaceLoadSeq) {
      return false;
    }

    this.hydratingWorkspace = true;
    try {
      const slices = extractHydrationSlices(snap);
      this.project = slices.core.project;
      this.projectPathInput = slices.core.projectPathInput;
      this.seo = slices.core.seo;
      this.wordCount = slices.core.wordCount;
      this.audioPeaks = slices.core.audioPeaks;
      this.narrationSource = slices.core.narrationSource;
      this.scriptFileName = slices.core.scriptFileName;
      this.aiEnhanced = slices.core.aiEnhanced;
      this.previewStageMode = slices.core.previewStageMode;
      this.leftToolTab = slices.core.leftToolTab;

      this.pro.hydrate(slices.pro);
      this.composer.hydrate(slices.composer, preservePendingSlot);
      this.clips.hydrate(slices.clips);

      this.subtitleEditorOpen = false;
      this.dismissedWhisperPrompt = this.narrationSource !== 'none';

      const freshPayload = this.buildWorkspacePayload();
      this.lastSavedFingerprint = freshPayload
        ? hashStudioFingerprint(buildStudioDirtyFingerprint(freshPayload))
        : '';
      this.lastRenderedSignature = this.clips.renderedClip ? this.renderSettingsSignature : null;
      this.saveIndicator = 'saved';
    } finally {
      this.hydratingWorkspace = false;
    }

    this.runTitleLint();
    const snapMediaSrc = snap.project.master_video_path ?? snap.project.share_video_path;
    if (this.wordCount === 0 && snapMediaSrc && isTauriRuntime()) {
      const snapProjectId = snap.project.id;
      void api
        .readLocalSrtIfExists(snap.project.root_dir, snapMediaSrc)
        .then((localSrt) => {
          if (localSrt && localSrt.word_count > 0 && this.isActiveProject(snapProjectId)) {
            this.wordCount = localSrt.word_count;
          }
        })
        .catch(() => {});
    }
    return true;
  }

  async activateProject(
    imported: ProjectImport,
    noticePrefix: string,
    existingLoadSeq?: number,
  ): Promise<boolean> {
    const loadSeq = existingLoadSeq ?? ++this.workspaceLoadSeq;
    await Promise.all([
      this.authorizeMediaPreview(imported.master_video_path),
      this.authorizeMediaPreview(imported.share_video_path),
    ]);
    if (this.disposed || loadSeq !== this.workspaceLoadSeq) {
      return false;
    }

    const generated = await api.generateSeo(imported);
    if (this.disposed || loadSeq !== this.workspaceLoadSeq) {
      return false;
    }

    this.hydratingWorkspace = true;
    try {
      this.project = imported;
      this.projectPathInput = imported.root_dir;
      this.previewStageMode = 'source';
      this.leftToolTab = 'clips';
      this.wordCount = 0;
      this.audioPeaks = [];
      this.subtitleEditorOpen = false;
      this.dismissedWhisperPrompt = false;
      this.aiEnhanced = false;
      this.narrationSource = imported.narration_text.trim().length > 0 ? 'script_file' : 'none';
      this.scriptFileName = null;

      this.pro.reset();
      this.clips.reset();
      this.composer.reset();
      this.seo = generated;
      this.composer.applySeo(generated);

      if (imported.recommended_clips.length > 0) {
        const maxDur = imported.probe?.duration_sec ?? Math.max(30, imported.recommended_clips[0].end_sec);
        this.clips.applyPreset(imported.recommended_clips[0], maxDur, this.pro);
      } else if (imported.probe) {
        this.clips.clipStart = 0;
        this.clips.clipEnd = Math.min(45, imported.probe.duration_sec);
      }
      this.lastSavedFingerprint = '';
      this.lastRenderedSignature = null;
      this.saveIndicator = 'idle';
    } finally {
      this.hydratingWorkspace = false;
    }

    this.toast = {
      kind: 'ok',
      text: `${noticePrefix} '${imported.name}' (${imported.chapters.length} ${i18n.t.studio.chaptersWord}, ${imported.recommended_clips.length} ${i18n.t.studio.clipsWord}).`,
    };

    const mediaSrc = imported.master_video_path ?? imported.share_video_path;
    if (mediaSrc && isTauriRuntime()) {
      void api
        .detectAudioPeaks(mediaSrc)
        .then((peaks) => {
          if (this.isActiveProject(imported.id)) {
            this.audioPeaks = peaks;
          }
        })
        .catch(() => {});
    }
    return true;
  }

  resetWorkspaceState() {
    this.workspaceLoadSeq += 1;
    this.clearAllTimers();
    this.getHost().onPausePlayers();
    this.hydratingWorkspace = true;
    try {
      this.project = null;
      this.projectPathInput = '';
      this.seo = null;
      this.wordCount = 0;
      this.audioPeaks = [];
      this.narrationSource = 'none';
      this.scriptFileName = null;
      this.aiEnhanced = false;
      this.previewStageMode = 'split';
      this.leftToolTab = 'clips';
      this.subtitleEditorOpen = false;
      this.dismissedWhisperPrompt = false;
      this.pro.reset();
      this.composer.reset();
      this.clips.reset();
      this.lastSavedFingerprint = '';
      this.lastRenderedSignature = null;
      this.saveIndicator = 'idle';
    } finally {
      this.hydratingWorkspace = false;
    }
  }

  applyExternalSlot(slotLocal: string) {
    this.composer.scheduleLocal = slotLocal;
    this.composer.appliedSlotNotice = slotLocal;
    this.composer.pendingSlotForHydration = true;
    this.composer.activeSchedPreset = null;
  }

  applyExternalTrendIdea(titleHint: string, isShort: boolean) {
    this.composer.pendingTrendIdeaForHydration = true;
    if (isShort) {
      this.composer.activeTarget = 'youtube_shorts';
      this.composer.shortsTitle = titleHint.slice(0, 100);
      if (!this.composer.ytTitle.trim()) {
        this.composer.ytTitle = titleHint.slice(0, 100);
      }
    } else {
      this.composer.activeTarget = 'youtube';
      this.composer.ytTitle = titleHint.slice(0, 100);
      this.runTitleLint();
    }
    this.toast = {
      kind: 'ok',
      text: `${i18n.t.trends.useIdeaBtn}: ${titleHint}`,
    };
  }

  syncChaptersIntoDescription(chapters: ChapterMarker[], notify = false) {
    if (chapters.length === 0) return;
    const cfg = this.getHost().config;
    const header =
      cfg?.default_language?.toLowerCase() === 'en' || i18n.locale === 'en'
        ? 'Chapters:'
        : 'Daftar Bab:';
    this.composer.ytDescription = upsertChaptersInDescription(
      this.composer.ytDescription,
      chapters,
      header,
    );
    if (notify) {
      this.toast = { kind: 'ok', text: i18n.t.studio.chaptersSyncedMsg };
    }
  }

  async disablePreAuditLock() {
    const host = this.getHost();
    if (!host.config || !isTauriRuntime() || this.composer.unlockingPreAudit) return;
    this.composer.unlockingPreAudit = true;
    try {
      await api.saveConfig({ ...host.config, youtube_audit_locked_private: false });
      if (this.disposed) return;
      this.composer.ytPrivacy = 'public';
      await (host.onRefreshStatus ? host.onRefreshStatus() : host.onJobCreated());
      if (this.disposed) return;
      this.toast = { kind: 'ok', text: i18n.t.studio.ytPrivacyLockDisabledMsg };
    } catch (err) {
      if (!this.disposed) this.toast = { kind: 'err', text: String(err) };
    } finally {
      if (!this.disposed) this.composer.unlockingPreAudit = false;
    }
  }

  persistStudioQuickConfig(patch: Partial<AppConfig>) {
    if (patch.vision_subject_mode !== undefined) {
      this.clips.visionSubjectMode = patch.vision_subject_mode;
    }
    if (patch.vision_model_tier !== undefined) {
      this.clips.visionModelTier = patch.vision_model_tier;
    }
    if (patch.auto_whisper_on_import !== undefined) {
      this.autoWhisperOnImport = patch.auto_whisper_on_import;
    }
    if (!isTauriRuntime()) {
      this.clips.visionStatus = buildBrowserPreviewVisionStatus(
        this.clips.visionSubjectMode,
        this.clips.visionModelTier,
      );
      return;
    }
    const host = this.getHost();
    if (!host.config) return;
    const seq = ++this.quickConfigSeq;
    const nextCfg: AppConfig = {
      ...host.config,
      vision_subject_mode: this.clips.visionSubjectMode,
      vision_model_tier: this.clips.visionModelTier,
      auto_whisper_on_import: this.autoWhisperOnImport,
      ...patch,
    };
    void api
      .saveConfig(nextCfg)
      .then(async () => {
        if (this.disposed || seq !== this.quickConfigSeq) return;
        try {
          const vs = await api.getVisionStatus();
          if (!this.disposed && seq === this.quickConfigSeq) {
            this.clips.visionStatus = vs;
          }
        } catch {
          // Non-fatal
        }
        if (!this.disposed && seq === this.quickConfigSeq) {
          await (host.onRefreshStatus ? host.onRefreshStatus() : host.onJobCreated());
        }
      })
      .catch(() => {});
  }

  // --- History & Framing ---
  private setRecommendedClips = (next: ClipPreset[]) => {
    if (this.project) {
      this.project = { ...this.project, recommended_clips: next };
    }
  };

  recordHistoryBeforeEdit() {
    this.clips.recordHistoryBeforeEdit(this.project?.recommended_clips ?? []);
  }

  handleUndo() {
    this.clips.undo(this.project?.recommended_clips ?? [], this.setRecommendedClips);
  }

  handleRedo() {
    this.clips.redo(this.project?.recommended_clips ?? [], this.setRecommendedClips);
  }

  handleRangeChange(nextStart: number, nextEnd: number, recordHistory = true) {
    const maxDur = Math.max(1, this.project?.probe?.duration_sec ?? Math.max(60, nextEnd));
    const clampedStart =
      Math.round(Math.max(0, Math.min(nextStart, Math.max(0, maxDur - 0.5))) * 10) / 10;
    const clampedEnd =
      Math.round(Math.min(maxDur, Math.max(clampedStart + 0.5, nextEnd)) * 10) / 10;
    if (recordHistory) {
      this.recordHistoryBeforeEdit();
    }
    this.clips.clipStart = clampedStart;
    this.clips.clipEnd = clampedEnd;
    this.clips.clipRangeVersion += 1;
    this.clips.trackKeyframes = [];
    this.clips.manualFocusCount = 0;
    this.scheduleRetrackPreview();
  }

  scheduleRetrackPreview() {
    if (!this.clips.autoTrackFace || !isTauriRuntime()) return;
    if (!(this.project?.master_video_path || this.project?.share_video_path)) return;
    if (this.retrackTimer) clearTimeout(this.retrackTimer);
    this.retrackTimer = setTimeout(() => {
      this.retrackTimer = null;
      if (!this.disposed && this.clips.autoTrackFace && !this.clips.trackingBusy) {
        void this.runFaceTrackPreview();
      }
    }, 450);
  }

  handleCropChange(mode: VerticalCropMode, offset: number, recordHistory = true) {
    if (recordHistory) {
      this.recordHistoryBeforeEdit();
    }
    this.clips.clipCropMode = mode;
    this.clips.clipPanX = offset;
    if (mode !== 'crop' && this.clips.autoTrackFace) {
      this.clips.autoTrackFace = false;
      this.clips.trackKeyframes = [];
      this.clips.trackEngineUsed = null;
      this.clips.manualFocusCount = 0;
    }
  }

  handleToggleAutoTrack(enabled: boolean) {
    this.clips.autoTrackFace = enabled;
    this.clips.manualFocusCount = 0;
    if (enabled) {
      this.clips.clipCropMode = 'crop';
      this.previewStageMode = 'source';
      void this.getHost().onSeekSource(this.clips.clipStart);
      if (
        isTauriRuntime() &&
        (this.project?.master_video_path || this.project?.share_video_path)
      ) {
        void this.runFaceTrackPreview();
      }
    } else {
      this.clips.trackKeyframes = [];
      this.clips.trackEngineUsed = null;
    }
  }

  handleManualFocusClick(clipRelSec: number, centerXNorm: number) {
    this.clips.trackKeyframes = upsertManualTrackKeyframe(
      this.clips.trackKeyframes,
      clipRelSec,
      centerXNorm,
      Math.max(1, this.clips.clipEnd - this.clips.clipStart),
    );
    this.clips.manualFocusCount += 1;
  }

  handleResetManualFocus() {
    this.clips.manualFocusCount = 0;
    this.clips.trackKeyframes = [];
    if (this.clips.autoTrackFace && isTauriRuntime()) {
      void this.runFaceTrackPreview();
    }
  }

  async selectPreset(preset: ClipPreset, autoPlay = false) {
    const maxDur = this.project?.probe?.duration_sec ?? Math.max(30, preset.end_sec);
    this.clips.applyPreset(preset, maxDur, this.pro);
    if (autoPlay) {
      this.previewStageMode = 'source';
      await this.getHost().onPlaySourceSegment(this.clips.clipStart, this.clips.clipEnd);
      if (
        !this.disposed &&
        this.clips.autoTrackFace &&
        isTauriRuntime() &&
        (this.project?.master_video_path || this.project?.share_video_path)
      ) {
        void this.runFaceTrackPreview();
      }
    }
  }

  // --- Clip & Montage CRUD wrappers ---
  addCurrentRangeToMontage() {
    this.clips.addCurrentRangeToMontage(
      this.project?.recommended_clips ?? [],
      i18n.t.studio.montageCustomRole,
      i18n.t.studio.montageNewPlanPrefix,
    );
  }

  moveMontageSegment(index: number, delta: number) {
    this.clips.moveMontageSegment(this.project?.recommended_clips ?? [], index, delta);
  }

  removeMontageSegment(index: number) {
    this.clips.removeMontageSegment(this.project?.recommended_clips ?? [], index);
  }

  updateMontageSegment(index: number, patch: Partial<MontageSegment>) {
    this.clips.updateMontageSegment(this.project?.recommended_clips ?? [], index, patch);
  }

  handleMontageTransitionChange(nextTransition: 'cut' | 'crossfade') {
    this.clips.setMontageTransition(this.project?.recommended_clips ?? [], nextTransition);
  }

  createManualMontage() {
    const created = this.clips.createManualMontage(
      this.project?.recommended_clips ?? [],
      i18n.t.studio.montageCustomRole,
      i18n.t.studio.montageNewPlanPrefix,
    );
    this.toast = {
      kind: 'ok',
      text: `${i18n.t.studio.montageNewPlanCreatedMsg} ${created.label}`,
    };
  }

  updateMontagePlan(
    id: string,
    patch: { label?: string; reason?: string; transition?: 'cut' | 'crossfade' },
  ) {
    this.clips.updateMontagePlan(this.project?.recommended_clips ?? [], id, patch);
  }

  deleteMontagePlan(id: string) {
    this.clips.deleteMontagePlan(this.project?.recommended_clips ?? [], id);
  }

  clearAllMontagePlans() {
    this.clips.clearAllMontagePlans(this.project?.recommended_clips ?? []);
    this.toast = { kind: 'ok', text: i18n.t.studio.montageClearedMsg };
  }

  createManualClipFromRange() {
    if (!this.project) return;
    const maxDur = this.project.probe?.duration_sec ?? Math.max(30, this.clips.clipEnd);
    const res = this.clips.createManualClip(
      this.project.recommended_clips,
      maxDur,
      i18n.t.studio.manualClipDefaultPrefix,
      this.pro,
    );
    if (!res) return;
    this.project = { ...this.project, recommended_clips: res.clips };
    this.toast = {
      kind: 'ok',
      text: `${i18n.t.studio.manualClipCreatedMsg} ${res.created.label}`,
    };
  }

  updateRecommendedClip(
    id: string,
    patch: {
      label?: string;
      start_sec?: number;
      end_sec?: number;
      hook_banner_text?: string | null;
      reason?: string;
    },
  ) {
    if (!this.project) return;
    const maxDur =
      this.project.probe?.duration_sec ?? Math.max(30, patch.end_sec ?? this.clips.clipEnd);
    const nextClips = this.clips.updateClip(
      this.project.recommended_clips,
      id,
      patch,
      maxDur,
      this.pro,
    );
    if (!nextClips) return;
    this.project = { ...this.project, recommended_clips: nextClips };
    this.toast = { kind: 'ok', text: i18n.t.studio.clipUpdatedMsg };
  }

  deleteRecommendedClip(id: string) {
    if (!this.project) return;
    const maxDur = this.project.probe?.duration_sec ?? Math.max(30, this.clips.clipEnd);
    const nextClips = this.clips.deleteClip(
      this.project.recommended_clips,
      id,
      maxDur,
      this.pro,
    );
    if (!nextClips) return;
    this.project = { ...this.project, recommended_clips: nextClips };
  }

  clearAllRecommendedClips() {
    if (!this.project) return;
    this.clips.clearAllClips(this.project.recommended_clips);
    this.project = { ...this.project, recommended_clips: [] };
    this.toast = { kind: 'ok', text: i18n.t.studio.aiClipsClearedMsg };
  }

  async previewMontagePlayback() {
    if (this.clips.montageSegments.length === 0) return;
    this.previewStageMode = 'source';
    await this.getHost().onPlayMontage(this.clips.montageSegments);
  }

  async previewMontageSegment(startSec: number, endSec: number) {
    this.previewStageMode = 'source';
    await this.getHost().onPlaySourceSegment(startSec, endSec);
  }

  async seekChapter(sec: number) {
    this.previewStageMode = 'source';
    await this.getHost().onSeekSource(sec);
  }

  // --- Project Import, Script & File I/O ---
  async importFromPath(path: string) {
    if (!path.trim()) {
      this.toast = { kind: 'err', text: i18n.t.studio.errNoProject };
      return;
    }
    if (!isTauriRuntime()) {
      this.toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    await this.flushPendingAutosave();
    if (this.disposed) return;
    const loadSeq = ++this.workspaceLoadSeq;
    const busyToken = this.beginBusy('import', i18n.t.studio.busyImport);
    this.toast = null;
    let importedProject: ProjectImport | null = null;
    try {
      const imported = await api.importProject(path.trim());
      if (this.disposed || loadSeq !== this.workspaceLoadSeq) return;
      importedProject = imported;
      const applied = await this.activateProject(imported, i18n.t.studio.importSuccess, loadSeq);
      if (!applied) return;
      await this.refreshRecentProjects();
    } catch (err) {
      if (!this.disposed && loadSeq === this.workspaceLoadSeq) {
        this.toast = { kind: 'err', text: String(err) };
      }
    } finally {
      if (loadSeq === this.workspaceLoadSeq) {
        this.endBusy(busyToken);
      }
    }

    const mediaSrc = importedProject?.master_video_path ?? importedProject?.share_video_path;
    if (
      importedProject &&
      this.isActiveProject(importedProject.id) &&
      !importedProject.narration_text.trim() &&
      mediaSrc
    ) {
      const importedId = importedProject.id;
      let reusedLocal = false;
      try {
        const localSrt = await api.readLocalSrtIfExists(importedProject.root_dir, mediaSrc);
        if (!this.isActiveProject(importedId)) return;
        if (localSrt && localSrt.srt.trim()) {
          const plain = srtToPlainText(localSrt.srt);
          let updatedProject: ProjectImport = { ...importedProject, narration_text: plain };
          const regenerated = await api.generateSeo(updatedProject);
          if (!this.isActiveProject(importedId)) return;
          regenerated.srt_subtitles = localSrt.srt;
          this.project = updatedProject;
          this.wordCount = localSrt.word_count;
          this.composer.ytSrtPath = localSrt.path;
          this.narrationSource = 'whisper_audio';
          this.dismissedWhisperPrompt = true;
          this.seo = regenerated;
          this.composer.applySeo(regenerated);
          if (updatedProject.chapters.length <= 1) {
            try {
              updatedProject = await this.detectAndApplyChapters(
                updatedProject,
                localSrt.srt,
                false,
              );
            } catch {
              // Non-fatal
            }
          }
          if (!this.isActiveProject(importedId)) return;
          const baseName = localSrt.path.split(/[\\/]/).pop() ?? localSrt.path;
          this.toast = {
            kind: 'ok',
            text: `${i18n.t.studio.autoWhisperReusedSrtMsg} ${baseName}`,
          };
          reusedLocal = true;
        }
      } catch {
        // Fall through
      }

      if (
        !reusedLocal &&
        this.isActiveProject(importedId) &&
        this.autoWhisperOnImport &&
        this.getHost().whisperStatus?.ready
      ) {
        await this.runWhisperTranscribe();
      }
    }
  }

  async resumeProject(saved: ProjectImport) {
    if (!isTauriRuntime()) return;
    await this.flushPendingAutosave();
    if (this.disposed) return;
    const loadSeq = ++this.workspaceLoadSeq;
    const busyToken = this.beginBusy('import', i18n.t.studio.busyImport);
    this.toast = null;
    try {
      const savedRaw = await api.loadStudioWorkspace(saved.id).catch(() => null);
      if (this.disposed || loadSeq !== this.workspaceLoadSeq) return;
      const snap = savedRaw ? parseWorkspaceSnapshot(savedRaw) : null;
      if (snap) {
        const applied = await this.applyWorkspaceSnapshot(snap, false, loadSeq);
        if (applied) {
          this.toast = {
            kind: 'ok',
            text: `${i18n.t.studio.projectFileLoadedMsg} '${snap.project.name}' (${snap.project.chapters.length} ${i18n.t.studio.chaptersWord}, ${snap.rendered_clips?.length ?? 0} MP4).`,
          };
        }
      } else {
        const fullProj = (await api.getProject(saved.id).catch(() => null)) ?? saved;
        if (this.disposed || loadSeq !== this.workspaceLoadSeq) return;
        await this.activateProject(fullProj, i18n.t.studio.importSuccess, loadSeq);
      }
    } catch (err) {
      if (!this.disposed && loadSeq === this.workspaceLoadSeq) {
        this.toast = { kind: 'err', text: String(err) };
      }
    } finally {
      if (loadSeq === this.workspaceLoadSeq) {
        this.endBusy(busyToken);
      }
    }
  }

  async saveProjectFile() {
    const payload = this.buildWorkspacePayload();
    if (!payload) {
      this.toast = { kind: 'err', text: i18n.t.studio.errNoProject };
      return;
    }
    if (!isTauriRuntime()) {
      this.toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const targetProjectId = payload.project.id;
    try {
      const outPath = await saveProjectFileDialog(payload.project.name);
      if (!outPath || !this.isActiveProject(targetProjectId)) return;
      const serialized = buildStudioDirtyFingerprint(payload);
      const fullJson = appendSavedAtToJson(serialized);
      const savedPath = await api.saveProjectFile(outPath, fullJson);
      if (this.disposed) return;
      await api.saveStudioWorkspace(targetProjectId, fullJson);
      if (this.isActiveProject(targetProjectId)) {
        this.lastSavedFingerprint = hashStudioFingerprint(serialized);
        this.saveIndicator = 'saved';
        this.toast = { kind: 'ok', text: `${i18n.t.studio.projectFileSavedMsg} ${savedPath}` };
      }
    } catch (err) {
      if (!this.disposed) this.toast = { kind: 'err', text: String(err) };
    }
  }

  async openProjectFile() {
    if (!isTauriRuntime()) {
      this.toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    try {
      const filePath = await pickProjectFile();
      if (!filePath || this.disposed) return;
      await this.flushPendingAutosave();
      if (this.disposed) return;
      const loadSeq = ++this.workspaceLoadSeq;
      const raw = await api.loadProjectFile(filePath);
      if (this.disposed || loadSeq !== this.workspaceLoadSeq) return;
      const snap = parseWorkspaceSnapshot(raw);
      if (!snap) {
        this.toast = { kind: 'err', text: i18n.t.studio.errInvalidProjectFile };
        return;
      }
      const applied = await this.applyWorkspaceSnapshot(snap, false, loadSeq);
      if (!applied) return;
      await this.refreshRecentProjects();
      if (!this.disposed && loadSeq === this.workspaceLoadSeq) {
        this.toast = {
          kind: 'ok',
          text: `${i18n.t.studio.projectFileLoadedMsg} '${snap.project.name}'`,
        };
      }
    } catch (err) {
      if (!this.disposed) this.toast = { kind: 'err', text: String(err) };
    }
  }

  async removeRecentProject(id: string) {
    if (!isTauriRuntime()) return;
    try {
      await api.deleteProject(id);
      if (this.disposed) return;
      this.recentProjects = this.recentProjects.filter((p) => p.id !== id);
      if (this.project?.id === id) {
        this.resetWorkspaceState();
      }
    } catch (err) {
      if (!this.disposed) this.toast = { kind: 'err', text: String(err) };
    }
  }

  async attachScriptFile() {
    if (!this.project) {
      this.toast = { kind: 'err', text: i18n.t.studio.errNoProject };
      return;
    }
    if (!isTauriRuntime()) {
      this.toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const targetProjectId = this.project.id;
    const p = await pickTextFile();
    if (!p || !this.isActiveProject(targetProjectId)) return;
    try {
      const raw = await api.readTextFile(p);
      if (!this.isActiveProject(targetProjectId) || !this.project) return;
      const isSrt = p.toLowerCase().endsWith('.srt');
      const plain = isSrt ? srtToPlainText(raw) : raw.trim();
      const updatedProject: ProjectImport = { ...this.project, narration_text: plain };
      const regenerated = await api.generateSeo(updatedProject);
      if (!this.isActiveProject(targetProjectId)) return;
      this.project = updatedProject;
      this.narrationSource = 'script_file';
      this.scriptFileName = p.split(/[\\/]/).pop() ?? p;
      this.dismissedWhisperPrompt = true;
      if (isSrt) {
        regenerated.srt_subtitles = raw;
        this.composer.ytSrtPath = p;
      }
      this.seo = regenerated;
      this.composer.applySeo(regenerated);
      this.toast = { kind: 'ok', text: `${i18n.t.studio.scriptLoadedMsg} ${this.scriptFileName}` };
    } catch (err) {
      if (this.isActiveProject(targetProjectId)) {
        this.toast = { kind: 'err', text: String(err) };
      }
    }
  }

  clearAttachedScript() {
    if (!this.project) return;
    this.project = { ...this.project, narration_text: '' };
    this.narrationSource = 'none';
    this.scriptFileName = null;
    this.dismissedWhisperPrompt = false;
  }

  async quickDownloadWhisperOffline() {
    if (!isTauriRuntime()) {
      this.toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const host = this.getHost();
    const modelId =
      host.config?.whisper_offline_model ||
      host.whisperStatus?.active_model_id ||
      'large-v3-turbo-q5_0';
    this.downloadingWhisper = true;
    this.whisperProgress = { stage: 'engine', percent: 0, downloaded_mb: 0, total_mb: 0 };
    this.toast = null;
    try {
      await api.downloadWhisperOffline(modelId, (p) => {
        if (!this.disposed) this.whisperProgress = p;
      });
      if (this.disposed) return;
      await (host.onRefreshStatus ? host.onRefreshStatus() : host.onJobCreated());
      if (this.disposed) return;
      this.dismissedWhisperPrompt = true;
      this.toast = { kind: 'ok', text: i18n.t.settings.whisperDownloadDoneMsg };
    } catch (err) {
      if (!this.disposed) {
        this.toast = { kind: 'err', text: String(err), showAiLink: true };
      }
    } finally {
      if (!this.disposed) {
        this.downloadingWhisper = false;
        this.whisperProgress = null;
      }
    }
  }

  // --- Chapters, Face Track, Vision ---
  async detectAndApplyChapters(
    targetProject: ProjectImport,
    srtText: string,
    forceSyncDescription: boolean,
  ): Promise<ProjectImport> {
    if (!srtText.trim() || !isTauriRuntime()) return targetProject;
    const detected = await api.detectChapters(targetProject, srtText);
    if (!this.isActiveProject(targetProject.id)) return targetProject;
    if (detected.length >= 2) {
      const updated = { ...targetProject, chapters: detected };
      this.project = updated;
      const hasPlaceholder =
        this.composer.ytDescription.includes('00:00 Pembukaan') ||
        this.composer.ytDescription.includes('00:00 Introduction');
      if (forceSyncDescription || hasPlaceholder || !this.aiEnhanced) {
        this.syncChaptersIntoDescription(detected, false);
      }
      return updated;
    }
    return targetProject;
  }

  async runDetectChapters() {
    if (!this.project) {
      this.toast = { kind: 'err', text: i18n.t.studio.errNoProject };
      return;
    }
    if (!isTauriRuntime()) {
      this.toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const targetProject = this.project;
    const targetProjectId = targetProject.id;
    let srt = this.seo?.srt_subtitles.trim() ?? '';
    if (!srt && this.composer.ytSrtPath.trim()) {
      try {
        srt = (await api.readTextFile(this.composer.ytSrtPath.trim())).trim();
        if (!this.isActiveProject(targetProjectId)) return;
        if (this.seo && srt) this.seo = { ...this.seo, srt_subtitles: srt };
      } catch {
        // Ignore
      }
    }
    if (!srt) {
      this.toast = { kind: 'err', text: i18n.t.studio.errNoSrt };
      return;
    }
    this.detectingChaptersBusy = true;
    this.toast = null;
    try {
      const updated = await this.detectAndApplyChapters(targetProject, srt, true);
      if (!this.isActiveProject(targetProjectId)) return;
      this.toast = {
        kind: 'ok',
        text: `${i18n.t.studio.chaptersDetectedMsg} ${updated.chapters.length} ${i18n.t.studio.chaptersUnit.toLowerCase()}.`,
      };
    } catch (err) {
      if (this.isActiveProject(targetProjectId)) {
        this.toast = { kind: 'err', text: String(err) };
      }
    } finally {
      if (!this.disposed) this.detectingChaptersBusy = false;
    }
  }

  async runFaceTrackPreview() {
    const src = this.project?.master_video_path ?? this.project?.share_video_path;
    if (!src) {
      this.toast = { kind: 'err', text: i18n.t.studio.errNoProject };
      return;
    }
    if (!isTauriRuntime()) {
      this.toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const targetProjectId = this.project?.id ?? null;
    const reqRangeVersion = this.clips.clipRangeVersion;
    const reqSeq = ++this.faceTrackSeq;
    this.clips.trackingBusy = true;
    this.clips.manualFocusCount = 0;
    this.toast = null;
    try {
      const res = await api.analyzeFaceTrack(
        src,
        this.clips.clipStart,
        this.clips.clipEnd,
        this.clips.visionSubjectMode,
        this.clips.visionModelTier,
      );
      if (
        !this.isActiveProject(targetProjectId) ||
        this.clips.clipRangeVersion !== reqRangeVersion ||
        reqSeq !== this.faceTrackSeq
      ) {
        return;
      }
      this.clips.trackKeyframes = res.keyframes;
      this.clips.trackEngineUsed = res.engine_used ?? null;
      const engNote = res.engine_used ? ` [${res.engine_used}]` : '';
      this.toast = {
        kind: 'ok',
        text: `${i18n.t.studio.trackReadyMsg} ${res.keyframes.length} ${i18n.t.studio.keyframesUnit} (${res.face_frames}/${res.frames_analyzed} ${i18n.t.studio.framesUnit})${engNote}.`,
      };
    } catch (err) {
      if (this.isActiveProject(targetProjectId) && reqSeq === this.faceTrackSeq) {
        this.toast = { kind: 'err', text: String(err) };
      }
    } finally {
      if (!this.disposed && reqSeq === this.faceTrackSeq) {
        this.clips.trackingBusy = false;
      }
    }
  }

  async handleStudioDownloadVisionPack() {
    if (!isTauriRuntime()) {
      this.toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const host = this.getHost();
    this.clips.downloadingVision = true;
    this.clips.visionProgress = {
      model_id: this.clips.requiredVisionIds[0] ?? 'yunet_face',
      stage: 'download',
      percent: 0,
      downloaded_mb: 0,
      total_mb: this.clips.activeVisionMissingMb,
    };
    this.toast = null;
    try {
      const st = await api.downloadVisionPack(
        this.clips.visionSubjectMode,
        this.clips.visionModelTier,
        (p) => {
          if (!this.disposed) this.clips.visionProgress = p;
        },
      );
      if (this.disposed) return;
      this.clips.visionStatus = st;
      await (host.onRefreshStatus ? host.onRefreshStatus() : host.onJobCreated());
      if (this.disposed) return;
      this.toast = { kind: 'ok', text: i18n.t.studio.visionDownloadDoneMsg };
      if (this.clips.autoTrackFace) {
        void this.runFaceTrackPreview();
      }
    } catch (err) {
      if (!this.disposed) this.toast = { kind: 'err', text: String(err) };
    } finally {
      if (!this.disposed) {
        this.clips.downloadingVision = false;
        this.clips.visionProgress = null;
      }
    }
  }

  async handleStudioDeleteVisionModel(modelId: string) {
    if (!isTauriRuntime()) return;
    this.toast = null;
    try {
      const st = await api.deleteVisionModel(modelId);
      if (!this.disposed) this.clips.visionStatus = st;
    } catch (err) {
      if (!this.disposed) this.toast = { kind: 'err', text: String(err) };
    }
  }

  // --- AI Transcription, Clips, Montages, SEO ---
  private hasTimedSrtCues(raw: string | undefined | null): boolean {
    return Boolean(raw && raw.includes('-->'));
  }

  private async ensureTranscribedForAi(
    initialProject: ProjectImport,
    targetProjectId: string,
    initialSrt: string,
    detectChapters: boolean,
    progressLabel: string,
    onlyWhenNoNarration = false,
  ): Promise<{ project: ProjectImport; srt: string } | null> {
    let currentProject = initialProject;
    let currentSrt = initialSrt;
    const host = this.getHost();
    const src = currentProject.master_video_path ?? currentProject.share_video_path;
    const shouldTranscribe = onlyWhenNoNarration
      ? this.narrationSource === 'none' && Boolean(host.whisperStatus?.ready) && Boolean(src)
      : !this.hasTimedSrtCues(currentSrt) && Boolean(host.whisperStatus?.ready) && Boolean(src);
    if (!shouldTranscribe || !src) {
      return { project: currentProject, srt: currentSrt };
    }
    this.busyMessage = progressLabel;
    const srtPath = `${currentProject.root_dir || '.'}/kanalcast_exports/subtitles_whisper.srt`;
    const tr = await api.transcribeVideoDetailed(src, srtPath);
    if (!this.isActiveProject(targetProjectId)) return null;
    currentSrt = tr.srt;
    this.wordCount = tr.word_count;
    this.composer.ytSrtPath = srtPath;
    if (this.seo) {
      this.seo = { ...this.seo, srt_subtitles: tr.srt };
    }
    if (this.narrationSource !== 'script_file') {
      currentProject = { ...currentProject, narration_text: srtToPlainText(tr.srt) };
      this.project = currentProject;
      this.narrationSource = 'whisper_audio';
      this.dismissedWhisperPrompt = true;
    }
    if (detectChapters && currentProject.chapters.length <= 1) {
      currentProject = await this.detectAndApplyChapters(currentProject, tr.srt, false);
      if (!this.isActiveProject(targetProjectId)) return null;
    }
    return { project: currentProject, srt: currentSrt };
  }

  async runAiHighlightMontages(mode: 'fresh' | 'variation' = 'fresh') {
    if (!isTauriRuntime()) {
      if (mode === 'variation') {
        const variantStep = Math.max(
          1,
          this.clips.montagePlans.length + this.clips.dismissedMontages.length,
        );
        const demoIncoming = buildBrowserPreviewMontagePlans(
          this.project?.probe?.duration_sec ?? 300,
          variantStep,
        );
        const { merged, added } = mergeVariationMontages(this.clips.montagePlans, demoIncoming);
        if (added.length === 0) {
          this.toast = { kind: 'ok', text: i18n.t.studio.montageNoMoreVariations };
        } else {
          this.clips.montagePlans = merged;
          this.clips.selectMontagePlan(added[0]);
          this.toast = {
            kind: 'ok',
            text: `${i18n.t.studio.montageVariationSuccess} +${added.length}`,
          };
        }
        return;
      }
      this.clips.dismissedMontages = [];
      const demoPlans = buildBrowserPreviewMontagePlans(
        this.project?.probe?.duration_sec ?? 300,
        0,
      );
      this.clips.montagePlans = demoPlans;
      if (demoPlans.length > 0) {
        this.clips.selectMontagePlan(demoPlans[0]);
      } else {
        this.clips.selectedMontageId = null;
        this.clips.montageSegments = [];
        this.clips.montageRevision += 1;
      }
      this.toast = {
        kind: 'ok',
        text: `${i18n.t.studio.montagePlansSuccess} ${demoPlans.length}`,
      };
      return;
    }
    if (!this.project) {
      this.toast = { kind: 'err', text: i18n.t.studio.errNoProject };
      return;
    }
    const targetProjectId = this.project.id;
    const busyToken = this.beginBusy(mode === 'variation' ? 'ai_montage_more' : 'ai_montage');
    this.toast = null;
    try {
      const ensured = await this.ensureTranscribedForAi(
        this.project,
        targetProjectId,
        this.seo?.srt_subtitles ?? '',
        true,
        i18n.t.studio.busyAiClipsWhisper,
      );
      if (!ensured) return;
      this.busyMessage = i18n.t.studio.busyAiMontage;
      const excluded =
        mode === 'variation'
          ? buildMontageExclusionList(this.clips.montagePlans, this.clips.dismissedMontages)
          : [];
      const plans = await api.detectAiMontages(
        ensured.project,
        ensured.srt,
        this.composer.ytSrtPath || null,
        excluded,
      );
      if (!this.isActiveProject(targetProjectId)) return;
      if (mode === 'variation') {
        const { merged, added } = mergeVariationMontages(this.clips.montagePlans, plans);
        if (added.length === 0) {
          this.toast = { kind: 'ok', text: i18n.t.studio.montageNoMoreVariations };
        } else {
          this.clips.montagePlans = merged;
          this.clips.selectMontagePlan(added[0]);
          this.toast = {
            kind: 'ok',
            text: `${i18n.t.studio.montageVariationSuccess} +${added.length}`,
          };
        }
      } else {
        this.clips.dismissedMontages = [];
        this.clips.montagePlans = plans;
        if (plans.length > 0) {
          this.clips.selectMontagePlan(plans[0]);
        } else {
          this.clips.selectedMontageId = null;
          this.clips.montageSegments = [];
          this.clips.montageRevision += 1;
        }
        this.toast = {
          kind: 'ok',
          text: `${i18n.t.studio.montagePlansSuccess} ${plans.length}`,
        };
      }
    } catch (err) {
      if (this.isActiveProject(targetProjectId)) {
        this.toast = { kind: 'err', text: String(err), showAiLink: true };
      }
    } finally {
      this.endBusy(busyToken);
    }
  }

  async runAiAutoClip(mode: 'fresh' | 'variation' = 'fresh') {
    if (!this.project) {
      this.toast = { kind: 'err', text: i18n.t.studio.errNoProject };
      return;
    }
    if (!isTauriRuntime()) {
      this.toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const targetProjectId = this.project.id;
    const busyToken = this.beginBusy(mode === 'variation' ? 'ai_clips_more' : 'ai_clips');
    this.toast = null;
    try {
      const ensured = await this.ensureTranscribedForAi(
        this.project,
        targetProjectId,
        this.seo?.srt_subtitles ?? '',
        true,
        i18n.t.studio.busyAiClipsWhisper,
      );
      if (!ensured) return;
      this.busyMessage = i18n.t.studio.busyAiClips;
      const excluded =
        mode === 'variation'
          ? buildClipExclusionList(
              ensured.project.recommended_clips,
              this.clips.dismissedClipRanges,
            )
          : [];
      const clips = await api.detectAiViralClips(
        ensured.project,
        ensured.srt,
        this.composer.ytSrtPath || null,
        excluded,
      );
      if (!this.isActiveProject(targetProjectId)) return;
      if (mode === 'variation') {
        const { merged, added } = mergeVariationClips(ensured.project.recommended_clips, clips);
        if (added.length === 0) {
          this.toast = { kind: 'ok', text: i18n.t.studio.aiClipsNoMoreVariations };
        } else {
          this.project = { ...ensured.project, recommended_clips: merged };
          void this.selectPreset(added[0], false);
          this.toast = {
            kind: 'ok',
            text: `${i18n.t.studio.aiClipsVariationSuccess} +${added.length} ${i18n.t.studio.clipsWord}.`,
          };
        }
      } else {
        this.clips.dismissedClipRanges = [];
        this.project = { ...ensured.project, recommended_clips: clips };
        if (clips.length > 0) {
          void this.selectPreset(clips[0], false);
        } else {
          this.clips.selectedPresetId = null;
        }
        this.toast = {
          kind: 'ok',
          text: `${i18n.t.studio.aiClipsSuccess} ${clips.length} ${i18n.t.studio.clipsWord}.`,
        };
      }
    } catch (err) {
      if (this.isActiveProject(targetProjectId)) {
        this.toast = { kind: 'err', text: String(err), showAiLink: true };
      }
    } finally {
      this.endBusy(busyToken);
    }
  }

  async runWhisperTranscribe() {
    if (!this.project) {
      this.toast = { kind: 'err', text: i18n.t.studio.errNoProject };
      return;
    }
    const src = this.project.master_video_path ?? this.project.share_video_path;
    if (!src) {
      this.toast = { kind: 'err', text: i18n.t.studio.errNoProject };
      return;
    }
    if (!isTauriRuntime()) {
      this.toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const targetProjectId = this.project.id;
    const busyToken = this.beginBusy('whisper', i18n.t.studio.busyWhisper);
    this.toast = null;
    try {
      const srtPath = `${this.project.root_dir || '.'}/kanalcast_exports/subtitles_whisper.srt`;
      const tr = await api.transcribeVideoDetailed(src, srtPath);
      if (!this.isActiveProject(targetProjectId) || !this.project) return;
      this.wordCount = tr.word_count;
      if (this.seo) {
        this.seo = { ...this.seo, srt_subtitles: tr.srt };
      }
      let latestProj = this.project;
      if (this.narrationSource !== 'script_file') {
        latestProj = { ...latestProj, narration_text: srtToPlainText(tr.srt) };
        this.project = latestProj;
        this.narrationSource = 'whisper_audio';
      }
      this.composer.ytSrtPath = srtPath;
      let extraChapNote = '';
      if (latestProj.chapters.length <= 1) {
        try {
          const updated = await this.detectAndApplyChapters(latestProj, tr.srt, false);
          if (!this.isActiveProject(targetProjectId)) return;
          latestProj = updated;
          if (updated.chapters.length >= 2) {
            extraChapNote = ` · ${updated.chapters.length} ${i18n.t.studio.chaptersWord}`;
          }
        } catch {
          // Non-fatal
        }
      }
      if (!this.aiEnhanced) {
        try {
          const refreshedSeo = await api.generateSeo(latestProj);
          if (!this.isActiveProject(targetProjectId)) return;
          refreshedSeo.srt_subtitles = tr.srt;
          this.seo = refreshedSeo;
          this.composer.applySeo(refreshedSeo);
        } catch {
          // Non-fatal
        }
      }
      const wordNote =
        tr.word_count > 0 ? ` · ${tr.word_count} ${i18n.t.studio.wordTimestampsUnit}` : '';
      this.toast = {
        kind: 'ok',
        text: `${i18n.t.studio.whisperSuccess}${wordNote}${extraChapNote} (${srtPath})`,
      };
    } catch (err) {
      if (this.isActiveProject(targetProjectId)) {
        this.toast = { kind: 'err', text: String(err), showAiLink: true };
      }
    } finally {
      this.endBusy(busyToken);
    }
  }

  async runAiEnhance() {
    if (!this.project || !this.seo) return;
    if (!isTauriRuntime()) {
      this.toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const targetProjectId = this.project.id;
    const busyToken = this.beginBusy('ai');
    this.toast = null;
    try {
      const ensured = await this.ensureTranscribedForAi(
        this.project,
        targetProjectId,
        this.seo.srt_subtitles,
        false,
        i18n.t.studio.busyAutoWhisper,
        true,
      );
      if (!ensured || !this.isActiveProject(targetProjectId)) return;
      const currentSeo = this.seo ? { ...this.seo, srt_subtitles: ensured.srt } : null;
      if (!currentSeo) return;
      this.busyMessage = i18n.t.studio.busyAi;
      const enhanced = await api.enhanceSeoAi(ensured.project, currentSeo);
      if (!this.isActiveProject(targetProjectId)) return;
      if (enhanced.chapters && enhanced.chapters.length >= 2) {
        this.project = { ...ensured.project, chapters: enhanced.chapters };
      }
      this.seo = enhanced;
      this.composer.applySeo(enhanced);
      this.aiEnhanced = true;
      this.toast = { kind: 'ok', text: i18n.t.studio.aiSuccess };
    } catch (err) {
      if (this.isActiveProject(targetProjectId)) {
        this.toast = { kind: 'err', text: String(err), showAiLink: true };
      }
    } finally {
      this.endBusy(busyToken);
    }
  }

  // --- Pickers, Subtitles, Clipboard, Title Lint ---
  async browseFolder() {
    if (!isTauriRuntime()) {
      this.toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const p = await pickPath(true);
    if (p && !this.disposed) await this.importFromPath(p);
  }

  async browseVideo() {
    if (!isTauriRuntime()) {
      this.toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const p = await pickPath(false);
    if (p && !this.disposed) await this.importFromPath(p);
  }

  async browseThumb() {
    if (!isTauriRuntime()) {
      this.toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const targetProjectId = this.project?.id ?? null;
    const img = await pickImage();
    if (!img || !this.isActiveProject(targetProjectId)) return;
    await this.authorizeMediaPreview(img);
    if (this.isActiveProject(targetProjectId)) {
      this.composer.ytThumbPath = img;
    }
  }

  async browseSrt() {
    if (!isTauriRuntime()) {
      this.toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const targetProjectId = this.project?.id ?? null;
    const srt = await pickSrtFile();
    if (srt && this.isActiveProject(targetProjectId)) {
      this.composer.ytSrtPath = srt;
    }
  }

  async pickBgmFile() {
    if (!isTauriRuntime()) {
      this.toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const targetProjectId = this.project?.id ?? null;
    const p = await pickAudioFile();
    if (p && this.isActiveProject(targetProjectId)) {
      this.pro.bgmPath = p;
    }
  }

  async pickWatermarkFile() {
    if (!isTauriRuntime()) {
      this.toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const targetProjectId = this.project?.id ?? null;
    const p = await pickImage();
    if (p && this.isActiveProject(targetProjectId)) {
      this.pro.watermarkPath = p;
    }
  }

  async captureFrameAsThumbnail(timestampSec: number) {
    const src = this.project?.master_video_path ?? this.project?.share_video_path;
    if (!src) {
      this.toast = { kind: 'err', text: i18n.t.studio.errNoProject };
      return;
    }
    if (!isTauriRuntime()) {
      this.toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const targetProjectId = this.project?.id ?? null;
    const busyToken = this.beginBusy('thumb', i18n.t.studio.busyThumb);
    this.toast = null;
    try {
      const stamp = Math.max(0, Math.floor(timestampSec));
      const outPath = `${this.project?.root_dir || '.'}/kanalcast_exports/thumb_${stamp}s.jpg`;
      const saved = await api.captureThumbnail(src, outPath, timestampSec);
      if (!this.isActiveProject(targetProjectId)) return;
      await this.authorizeMediaPreview(saved);
      if (!this.isActiveProject(targetProjectId)) return;
      this.composer.ytThumbPath = saved;
      this.toast = { kind: 'ok', text: `${i18n.t.studio.thumbCapturedMsg} ${saved}` };
    } catch (err) {
      if (this.isActiveProject(targetProjectId)) {
        this.toast = { kind: 'err', text: String(err) };
      }
    } finally {
      this.endBusy(busyToken);
    }
  }

  async saveEditedSrt(nextSrt: string) {
    const targetProjectId = this.project?.id ?? null;
    let savedPath = this.composer.ytSrtPath;
    if (isTauriRuntime()) {
      const targetPath =
        this.composer.ytSrtPath.trim() ||
        `${this.project?.root_dir || '.'}/kanalcast_exports/subtitles_edited.srt`;
      try {
        await api.writeSrt(targetPath, nextSrt);
        if (!this.isActiveProject(targetProjectId)) return;
        savedPath = targetPath;
      } catch (err) {
        if (this.isActiveProject(targetProjectId)) {
          this.toast = { kind: 'err', text: String(err) };
        }
        return;
      }
    }
    if (!this.isActiveProject(targetProjectId)) return;
    if (this.seo) {
      this.seo = { ...this.seo, srt_subtitles: nextSrt };
    }
    if (this.project && this.narrationSource !== 'script_file') {
      this.project = { ...this.project, narration_text: srtToPlainText(nextSrt) };
    }
    this.wordCount = 0;
    this.composer.ytSrtPath = savedPath;
    this.subtitleEditorOpen = false;
    this.toast = { kind: 'ok', text: i18n.t.studio.subtitleEditorSavedMsg };
  }

  async exportSrtOnly() {
    const content = this.seo?.srt_subtitles.trim() ?? '';
    if (!content) {
      this.toast = { kind: 'err', text: i18n.t.studio.errNoSrt };
      return;
    }
    if (!isTauriRuntime()) {
      this.toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const targetProjectId = this.project?.id ?? null;
    try {
      const srtPath = `${this.project?.root_dir || '.'}/kanalcast_exports/subtitles.srt`;
      const saved = await api.writeSrt(srtPath, content);
      if (!this.isActiveProject(targetProjectId)) return;
      this.composer.ytSrtPath = saved;
      this.toast = { kind: 'ok', text: `${i18n.t.studio.exportSrtSuccess} ${saved}` };
    } catch (err) {
      if (this.isActiveProject(targetProjectId)) {
        this.toast = { kind: 'err', text: String(err) };
      }
    }
  }

  async copyActivePlatformCopy() {
    const text = formatActivePlatformCopy(
      this.composer.activeTarget,
      this.composer.toComposerFields(),
    );
    if (!text) return;
    try {
      await navigator.clipboard.writeText(text);
      if (this.disposed) return;
      this.composer.copiedActive = true;
      if (this.copiedTimer) clearTimeout(this.copiedTimer);
      this.copiedTimer = setTimeout(() => {
        this.copiedTimer = null;
        if (!this.disposed) this.composer.copiedActive = false;
      }, 2000);
    } catch (err) {
      if (!this.disposed) this.toast = { kind: 'err', text: String(err) };
    }
  }

  runTitleLint() {
    if (this.titleLintTimer) {
      clearTimeout(this.titleLintTimer);
      this.titleLintTimer = null;
    }
    const candidate = this.composer.ytTitle.trim();
    if (!candidate) {
      this.titleLintSeq += 1;
      this.composer.titleAudit = null;
      return;
    }
    if (!isTauriRuntime()) return;
    const seq = ++this.titleLintSeq;
    const targetProjectId = this.project?.id ?? null;
    const lang = i18n.locale;
    this.titleLintTimer = setTimeout(() => {
      this.titleLintTimer = null;
      void api
        .lintTitle(candidate, lang)
        .then((score) => {
          if (this.isActiveProject(targetProjectId) && seq === this.titleLintSeq) {
            this.composer.titleAudit = score;
          }
        })
        .catch(() => {});
    }, 250);
  }

  // --- Render Pipeline & Clip Bin ---
  private async prepareSrtForClip(targetProjectId: string | null): Promise<string | null> {
    if (!this.pro.burnSubtitles) return null;
    if (this.composer.ytSrtPath.trim()) return this.composer.ytSrtPath.trim();
    if (this.seo?.srt_subtitles.trim()) {
      const srtPath = `${this.project?.root_dir || '.'}/kanalcast_exports/subtitles.srt`;
      await api.writeSrt(srtPath, this.seo.srt_subtitles);
      if (!this.isActiveProject(targetProjectId)) return null;
      this.composer.ytSrtPath = srtPath;
      return srtPath;
    }
    return null;
  }

  private buildClipPresetPayload(base: Partial<ClipPreset>, srtPath: string | null): ClipPreset {
    const proFields = this.pro.toSnapshotFields();
    return buildStudioClipPresetPayload(
      {
        ...proFields,
        clipStart: this.clips.clipStart,
        clipEnd: this.clips.clipEnd,
        clipCropMode: this.clips.clipCropMode,
        clipPanX: this.clips.clipPanX,
        autoTrackFace: this.clips.autoTrackFace,
        trackKeyframes: this.clips.trackKeyframes,
        visionSubjectMode: this.clips.visionSubjectMode,
        visionModelTier: this.clips.visionModelTier,
      },
      base,
      srtPath,
    );
  }

  private registerRenderedClip(res: ClipResult) {
    this.clips.registerRenderedClip(res);
    this.lastRenderedSignature = this.renderSettingsSignature;
    if (res.thumbnail_path && !this.composer.ytThumbPath) {
      this.composer.ytThumbPath = res.thumbnail_path;
    }
  }

  async openRenderedClipInPreview(clip: ClipResult) {
    this.clips.renderedClip = clip;
    this.previewStageMode = 'clip';
    await this.getHost().onPlayVerticalClip();
  }

  useClipForShortPlatforms(clip: ClipResult) {
    this.clips.renderedClip = clip;
    this.composer.assignShortClipOverrides(clip.output_path);
    const shortName = clip.output_path.split(/[\\/]/).pop() ?? clip.output_path;
    this.toast = {
      kind: 'ok',
      text: `${i18n.t.studio.clipSelectedForPublishMsg} ${shortName}`,
    };
  }

  async openRenderedFolder(path: string) {
    if (!isTauriRuntime()) return;
    try {
      await api.revealInFolder(path);
    } catch (err) {
      if (!this.disposed) this.toast = { kind: 'err', text: String(err) };
    }
  }

  async renderHighlightMontage() {
    if (this.clips.montageSegments.length < 2) {
      this.toast = { kind: 'err', text: i18n.t.studio.montageMinTwoWarn };
      return;
    }
    const activePlan = this.clips.montagePlans.find((p) => p.id === this.clips.selectedMontageId);
    const defaultLabel = i18n.t.studio.montageDefaultLabel;
    await this.renderVerticalClip({
      id: activePlan?.id ?? 'montage-custom',
      label: activePlan?.label ?? defaultLabel,
      start_sec: this.clips.montageSegments[0].start_sec,
      end_sec: this.clips.montageSegments[this.clips.montageSegments.length - 1].end_sec,
      reason: activePlan?.reason ?? defaultLabel,
      montage_segments: this.clips.montageSegments,
      montage_transition: this.clips.montageTransition,
    });
  }

  async renderVerticalClip(presetOverride: Partial<ClipPreset> = {}) {
    const src = this.project?.master_video_path ?? this.project?.share_video_path;
    if (!src) {
      this.toast = { kind: 'err', text: i18n.t.studio.errNoProject };
      return;
    }
    if (!isTauriRuntime()) {
      this.toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const targetProjectId = this.project?.id ?? null;
    const busyToken = this.beginBusy('render', i18n.t.studio.busyRender);
    this.renderProgress = null;
    this.toast = null;
    try {
      const srtPath = await this.prepareSrtForClip(targetProjectId);
      if (!this.isActiveProject(targetProjectId)) return;
      const sSec = presetOverride.start_sec ?? this.clips.clipStart;
      const eSec = presetOverride.end_sec ?? this.clips.clipEnd;
      const isMontage = Boolean(
        presetOverride.montage_segments && presetOverride.montage_segments.length >= 2,
      );
      const outPath = isMontage
        ? `${this.project?.root_dir || '.'}/kanalcast_exports/montage_9x16_${Math.floor(sSec)}_${presetOverride.montage_segments!.length}sc.mp4`
        : `${this.project?.root_dir || '.'}/kanalcast_exports/clip_9x16_${Math.floor(sSec)}_${Math.floor(eSec)}.mp4`;
      const preset = this.buildClipPresetPayload(presetOverride, srtPath);
      const res = await api.renderClip(src, outPath, preset, srtPath, (p) => {
        if (this.isActiveProject(targetProjectId)) {
          this.renderProgress = p;
        }
      });
      if (!this.isActiveProject(targetProjectId)) return;
      this.registerRenderedClip(res);
      this.previewStageMode = 'clip';
      const extraNotes: string[] = [];
      if (res.encoder_used) extraNotes.push(res.encoder_used);
      if ((res.silence_removed_sec ?? 0) > 0) {
        extraNotes.push(
          `-${res.silence_removed_sec?.toFixed(1)}${i18n.t.studio.deadAirRemovedSuffix}`,
        );
      }
      const suffix = extraNotes.length > 0 ? ` [${extraNotes.join(', ')}]` : '';
      this.toast = {
        kind: 'ok',
        text: `${i18n.t.studio.clipReady} (${res.width}x${res.height}, ${res.duration_sec.toFixed(1)}s, ${(res.size_bytes / 1048576).toFixed(1)} MB)${suffix}.`,
      };
    } catch (err) {
      if (this.isActiveProject(targetProjectId)) {
        this.toast = { kind: 'err', text: String(err) };
      }
    } finally {
      this.endBusy(busyToken, true);
    }
  }

  async renderSpecificPreset(presetItem: ClipPreset) {
    await this.selectPreset(presetItem, false);
    await this.renderVerticalClip(presetItem);
  }

  async cancelActiveRender() {
    this.cancelBatchRenderRequested = true;
    if (isTauriRuntime()) {
      try {
        await api.cancelRender();
      } catch {
        // Ignore
      }
    }
  }

  async renderAllRecommendedClips() {
    const src = this.project?.master_video_path ?? this.project?.share_video_path;
    const list = this.project?.recommended_clips ?? [];
    if (!src || list.length === 0) {
      this.toast = { kind: 'err', text: i18n.t.studio.errNoProject };
      return;
    }
    if (!isTauriRuntime()) {
      this.toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const targetProjectId = this.project?.id ?? null;
    this.cancelBatchRenderRequested = false;
    const busyToken = this.beginBusy('render_batch', i18n.t.studio.renderingAllClips);
    this.renderProgress = null;
    this.toast = null;
    let okCount = 0;
    try {
      const srtPath = await this.prepareSrtForClip(targetProjectId);
      if (!this.isActiveProject(targetProjectId)) return;
      for (let idx = 0; idx < list.length; idx += 1) {
        if (this.cancelBatchRenderRequested || !this.isActiveProject(targetProjectId)) {
          break;
        }
        const presetItem = list[idx];
        this.busyMessage = `${i18n.t.studio.renderingAllClips} (${idx + 1}/${list.length})`;
        const outPath = `${this.project?.root_dir || '.'}/kanalcast_exports/clip_${idx + 1}_${Math.floor(presetItem.start_sec)}_${Math.floor(presetItem.end_sec)}.mp4`;
        const built = this.buildClipPresetPayload(presetItem, srtPath);
        const res = await api.renderClip(src, outPath, built, srtPath, (p) => {
          if (this.isActiveProject(targetProjectId)) {
            this.renderProgress = p;
          }
        });
        if (!this.isActiveProject(targetProjectId)) return;
        this.registerRenderedClip(res);
        okCount += 1;
      }
      if (!this.isActiveProject(targetProjectId)) return;
      if (okCount > 0) {
        this.previewStageMode = 'clip';
      }
      this.toast = this.cancelBatchRenderRequested
        ? {
            kind: 'err',
            text: `${i18n.t.studio.renderCancelledMsg} (${okCount}/${list.length})`,
          }
        : {
            kind: 'ok',
            text: `${i18n.t.studio.clipReady}: ${okCount}/${list.length} ${i18n.t.studio.clipsWord}.`,
          };
    } catch (err) {
      if (this.isActiveProject(targetProjectId)) {
        this.toast = this.cancelBatchRenderRequested
          ? { kind: 'err', text: i18n.t.studio.renderCancelledMsg }
          : { kind: 'err', text: String(err) };
      }
    } finally {
      this.cancelBatchRenderRequested = false;
      this.endBusy(busyToken, true);
    }
  }

  // --- Compliance, Templates, Preflight, Auto-QC & Publish ---
  async checkCompliance() {
    const targetPath = this.activeVideoPath;
    if (!targetPath) return;
    if (!isTauriRuntime()) {
      this.toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const targetProjectId = this.project?.id ?? null;
    const targetTab = this.composer.activeTarget;
    const seq = ++this.complianceSeq;
    this.composer.specsCheckedClean = false;
    try {
      const warnings = await api.validateVideo(
        targetPath,
        targetToPlatform(targetTab),
        targetTab === 'youtube_shorts',
      );
      if (
        !this.isActiveProject(targetProjectId) ||
        seq !== this.complianceSeq ||
        this.composer.activeTarget !== targetTab ||
        this.activeVideoPath !== targetPath
      ) {
        return;
      }
      this.composer.videoWarnings = warnings;
      if (warnings.length === 0) {
        this.composer.specsCheckedClean = true;
      }
    } catch (err) {
      if (!this.disposed && seq === this.complianceSeq) {
        this.composer.videoWarnings = [String(err)];
      }
    }
  }

  async handleSaveTemplate(name: string) {
    const newTpl = extractTemplateFromStudio({
      id: `tpl-${Date.now()}`,
      name,
      activeTarget: this.composer.activeTarget,
      composer: this.composer.toComposerFields(),
      pro: {
        clipCropMode: this.clips.clipCropMode,
        autoTrackFace: this.clips.autoTrackFace,
        karaokeSubtitles: this.pro.karaokeSubtitles,
        subtitleStyle: this.pro.subtitleStyle,
        subtitleFont: this.pro.subtitleFont,
        subtitlePosition: this.pro.subtitlePosition,
        removeSilence: this.pro.removeSilence,
        voiceEnhance: this.pro.voiceEnhance,
        showProgressBar: this.pro.showProgressBar,
        hookBannerText: this.pro.hookBannerText,
        outroCtaText: this.pro.outroCtaText,
      },
    });
    this.savingTemplate = true;
    try {
      if (isTauriRuntime()) {
        const saved = await api.saveTemplate(newTpl);
        if (this.disposed) return;
        this.templates = [saved, ...this.templates.filter((t) => t.id !== saved.id)];
      } else {
        this.templates = [newTpl, ...this.templates];
      }
      this.toast = { kind: 'ok', text: `${i18n.t.studio.templateSavedMsg} ${name}` };
    } catch (err) {
      if (!this.disposed) this.toast = { kind: 'err', text: String(err) };
    } finally {
      if (!this.disposed) this.savingTemplate = false;
    }
  }

  handleApplyTemplate(tpl: ContentTemplate) {
    this.clips.clipCropMode = tpl.crop_mode;
    this.clips.autoTrackFace = tpl.auto_track_face;
    this.pro.applyTemplate(tpl);
    this.composer.applyTemplate(tpl);
    this.toast = { kind: 'ok', text: `${i18n.t.studio.templateAppliedMsg} ${tpl.name}` };
  }

  async handleDeleteTemplate(id: string) {
    try {
      if (isTauriRuntime()) {
        await api.deleteTemplate(id);
      }
      if (!this.disposed) {
        this.templates = this.templates.filter((t) => t.id !== id);
      }
    } catch (err) {
      if (!this.disposed) this.toast = { kind: 'err', text: String(err) };
    }
  }

  buildTargetDispatch(
    target: StudioTarget,
  ): { payload: PlatformPayload; localVideoPath: string } | { error: string } {
    return buildStudioTargetDispatch({
      target,
      videoPath: this.resolvedMediaForTarget(target).path,
      fields: this.composer.toComposerFields(),
      config: this.getHost().config,
      errNoVideo: i18n.t.studio.errNoVideo,
      errNoThreadsText: i18n.t.studio.errNoThreadsText,
    });
  }

  async runStudioPreflight() {
    if (!isTauriRuntime()) {
      this.toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const reqTarget = this.composer.activeTarget;
    const built = this.buildTargetDispatch(reqTarget);
    if ('error' in built) {
      this.toast = { kind: 'err', text: built.error };
      return;
    }
    const targetProjectId = this.project?.id ?? null;
    const seq = ++this.preflightSeq;
    let scheduledIso = new Date().toISOString();
    if (this.composer.scheduleLocal.trim()) {
      const parsedMs = new Date(this.composer.scheduleLocal).getTime();
      if (Number.isFinite(parsedMs)) scheduledIso = new Date(parsedMs).toISOString();
    }
    this.composer.runningPreflight = true;
    try {
      const rep = await api.runPreflight(
        {
          project_id: targetProjectId,
          local_video_path: built.localVideoPath,
          scheduled_for: scheduledIso,
          payload: built.payload,
          force_queue: false,
        },
        this.seo?.srt_subtitles || null,
      );
      if (
        this.isActiveProject(targetProjectId) &&
        seq === this.preflightSeq &&
        this.composer.activeTarget === reqTarget
      ) {
        this.composer.preflightReport = rep;
      }
    } catch (err) {
      if (!this.disposed && seq === this.preflightSeq) {
        this.toast = { kind: 'err', text: String(err) };
      }
    } finally {
      if (!this.disposed && seq === this.preflightSeq) {
        this.composer.runningPreflight = false;
      }
    }
  }

  async runStudioAutoQc() {
    const targetPath = this.activeVideoPath;
    if (!targetPath) {
      this.toast = { kind: 'err', text: i18n.t.studio.errNoProject };
      return;
    }
    if (!isTauriRuntime()) {
      this.toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const seq = ++this.autoQcSeq;
    this.composer.runningAutoQc = true;
    try {
      const rep = await api.runVideoAutoQc(targetPath);
      if (!this.disposed && seq === this.autoQcSeq && this.activeVideoPath === targetPath) {
        this.composer.autoQcReport = rep;
      }
    } catch (err) {
      if (!this.disposed && seq === this.autoQcSeq) {
        this.toast = { kind: 'err', text: String(err) };
      }
    } finally {
      if (!this.disposed && seq === this.autoQcSeq) {
        this.composer.runningAutoQc = false;
      }
    }
  }

  async cancelStudioAutoQc() {
    if (!isTauriRuntime()) return;
    this.autoQcSeq += 1;
    this.composer.runningAutoQc = false;
    try {
      await api.cancelAutoQc();
    } catch {
      // Ignore if Auto-QC already finished
    }
  }

  async dispatchPublish(immediate: boolean) {
    // Capture active target & project ID BEFORE awaiting so switching tabs mid-upload never corrupts metadata.
    const target = this.composer.activeTarget;
    const targetProjectId = this.project?.id ?? null;
    const built = this.buildTargetDispatch(target);
    if ('error' in built) {
      this.toast = { kind: 'err', text: built.error };
      return;
    }
    if (!isTauriRuntime()) {
      this.toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    if (!immediate && !this.composer.scheduleLocal.trim()) {
      this.toast = { kind: 'err', text: i18n.t.studio.errNoScheduleTime };
      return;
    }

    let scheduledIso: string;
    if (immediate) {
      scheduledIso = new Date().toISOString();
    } else {
      const parsedMs = new Date(this.composer.scheduleLocal).getTime();
      if (!Number.isFinite(parsedMs)) {
        this.toast = { kind: 'err', text: i18n.t.studio.errNoScheduleTime };
        return;
      }
      scheduledIso = new Date(parsedMs).toISOString();
    }

    const busyToken = this.beginBusy(
      'publish',
      `${immediate ? i18n.t.studio.busyPublish : i18n.t.studio.busySchedule} ${i18n.platformName(target)}...`,
    );
    this.toast = null;

    try {
      const job = await api.scheduleJob({
        project_id: targetProjectId,
        local_video_path: built.localVideoPath,
        scheduled_for: scheduledIso,
        payload: built.payload,
        force_queue: false,
      });
      if (this.isActiveProject(targetProjectId)) {
        if (
          target === 'youtube' &&
          job.remote_post_id &&
          !this.composer.shortsRelatedVideoId.trim()
        ) {
          this.composer.shortsRelatedVideoId = job.remote_post_id;
        }
        if (target === 'youtube_shorts' && job.remote_post_id) {
          this.composer.lastPublishedShortId = job.remote_post_id;
        }
      }
      await this.getHost().onJobCreated();
      if (this.isActiveProject(targetProjectId)) {
        this.composer.appliedSlotNotice = null;
        this.composer.pendingSlotForHydration = false;
        const localizedStatus =
          (i18n.t.calendar.statusLabels as Record<string, string>)[job.status] ?? job.status;
        this.toast = {
          kind: 'ok',
          text: `${i18n.platformName(target)}: ${localizedStatus}${job.release_url ? ` (${job.release_url})` : ''}`,
        };
      }
    } catch (err) {
      if (!this.disposed) this.toast = { kind: 'err', text: String(err) };
    } finally {
      this.endBusy(busyToken);
    }
  }

  async dispatchBatch() {
    const selected = STUDIO_TARGETS.filter((t) => this.composer.batchTargets[t]);
    if (selected.length === 0) {
      this.toast = { kind: 'err', text: i18n.t.studio.batchNoneErr };
      return;
    }
    if (!isTauriRuntime()) {
      this.toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }

    const trimmedSched = this.composer.scheduleLocal.trim();
    const baseMs = trimmedSched ? new Date(trimmedSched).getTime() : Date.now();
    const plan = buildBatchSchedulePlan(selected, baseMs, this.composer.batchStaggerSeconds);
    if ('error' in plan) {
      this.toast = { kind: 'err', text: i18n.t.studio.errNoScheduleTime };
      return;
    }

    const targetProjectId = this.project?.id ?? null;
    const notes: string[] = [];
    let failedCount = 0;

    const busyToken = this.beginBusy(
      'publish',
      `${i18n.t.studio.busySchedule} ${selected.length} ${i18n.t.studio.platformsUnit}...`,
    );
    this.toast = null;

    try {
      for (const slot of plan) {
        if (!this.isActiveProject(targetProjectId)) break;
        const built = this.buildTargetDispatch(slot.target);
        if ('error' in built) {
          failedCount += 1;
          notes.push(`${i18n.t.platformShort[slot.target]}: ${built.error}`);
          continue;
        }
        try {
          const job = await api.scheduleJob({
            project_id: targetProjectId,
            local_video_path: built.localVideoPath,
            scheduled_for: slot.scheduledIso,
            payload: built.payload,
            force_queue: false,
          });
          if (!this.isActiveProject(targetProjectId)) break;
          if (
            slot.target === 'youtube' &&
            job.remote_post_id &&
            !this.composer.shortsRelatedVideoId.trim()
          ) {
            this.composer.shortsRelatedVideoId = job.remote_post_id;
          }
          if (slot.target === 'youtube_shorts' && job.remote_post_id) {
            this.composer.lastPublishedShortId = job.remote_post_id;
          }
          const localizedStatus =
            (i18n.t.calendar.statusLabels as Record<string, string>)[job.status] ?? job.status;
          notes.push(`${i18n.t.platformShort[slot.target]}: ${localizedStatus}`);
        } catch (err) {
          failedCount += 1;
          notes.push(`${i18n.t.platformShort[slot.target]}: ${String(err)}`);
        }
      }
      await this.getHost().onJobCreated();
      if (this.isActiveProject(targetProjectId)) {
        this.composer.appliedSlotNotice = null;
        this.composer.pendingSlotForHydration = false;
        this.toast = {
          kind: failedCount === selected.length ? 'err' : 'ok',
          text: `${i18n.t.studio.batchDonePrefix} ${notes.join(' | ')}`,
        };
      }
    } finally {
      this.endBusy(busyToken);
    }
  }

  async dispatchDripCampaign(intervalDays: number, hourLocal: number) {
    if (this.clips.renderedClips.length < 2) {
      this.toast = { kind: 'err', text: i18n.t.studio.dripNoClipsErr };
      return;
    }
    const shortTargets: StudioTarget[] = (
      ['youtube_shorts', 'instagram', 'tiktok', 'facebook'] as StudioTarget[]
    ).filter((t) => this.composer.batchTargets[t]);
    if (shortTargets.length === 0) {
      this.toast = { kind: 'err', text: i18n.t.studio.batchNoneErr };
      return;
    }
    if (!isTauriRuntime()) {
      this.toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }

    const targetProjectId = this.project?.id ?? null;
    const slots = buildDripSchedulePlan(
      this.clips.renderedClips,
      shortTargets,
      intervalDays,
      hourLocal,
    );

    const busyToken = this.beginBusy(
      'publish',
      `${i18n.t.studio.busySchedule} ${i18n.t.studio.dripCampaignLabel} (${this.clips.renderedClips.length} ${i18n.t.studio.clipsUnit})...`,
    );
    this.toast = null;

    let scheduledOk = 0;
    let failedCount = 0;

    try {
      for (const slot of slots) {
        if (!this.isActiveProject(targetProjectId)) break;
        const built = this.buildTargetDispatch(slot.target);
        if ('error' in built) {
          failedCount += 1;
          continue;
        }
        try {
          await api.scheduleJob({
            project_id: targetProjectId,
            local_video_path: slot.clip.output_path,
            scheduled_for: slot.scheduledIso,
            payload: built.payload,
            force_queue: false,
          });
          scheduledOk += 1;
        } catch {
          failedCount += 1;
        }
      }
      await this.getHost().onJobCreated();
      if (this.isActiveProject(targetProjectId)) {
        this.composer.appliedSlotNotice = null;
        this.composer.pendingSlotForHydration = false;
        this.toast = {
          kind: scheduledOk > 0 ? 'ok' : 'err',
          text: `${i18n.t.studio.dripDonePrefix} ${scheduledOk} ${i18n.t.studio.jobsUnit}${failedCount > 0 ? ` (${failedCount} ${i18n.t.studio.failedCountUnit})` : ''}.`,
        };
      }
    } finally {
      this.endBusy(busyToken);
    }
  }
}
