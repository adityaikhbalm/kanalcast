<script lang="ts">
  import { onDestroy, onMount, tick } from 'svelte';
  import { isTauriRuntime } from '../api';
  import FloatingToast from '../components/FloatingToast.svelte';
  import Icon from '../components/Icon.svelte';
  import StudioWorkflowBar from '../components/StudioWorkflowBar.svelte';
  import SubtitleEditorDrawer from '../components/SubtitleEditorDrawer.svelte';
  import VerticalFeedPreview from '../components/VerticalFeedPreview.svelte';
  import VideoClipPreview from '../components/VideoClipPreview.svelte';
  import StudioAudioBrandTab from '../components/studio/StudioAudioBrandTab.svelte';
  import StudioChaptersTab from '../components/studio/StudioChaptersTab.svelte';
  import StudioClipsTab from '../components/studio/StudioClipsTab.svelte';
  import StudioFramingTab from '../components/studio/StudioFramingTab.svelte';
  import StudioImportBar from '../components/studio/StudioImportBar.svelte';
  import StudioSeoComposer from '../components/studio/StudioSeoComposer.svelte';
  import StudioSubtitlesTab from '../components/studio/StudioSubtitlesTab.svelte';
  import { i18n } from '../i18n/index.svelte';
  import { StudioSession } from '../studio/studioSession.svelte';
  import type { LeftToolTab, PreviewStageMode } from '../studioSnapshot';
  import { handleTablistKeydown } from '../tablistNav';
  import type { AppConfig, WhisperStatus } from '../types';

  interface Props {
    isActive?: boolean;
    config: AppConfig | null;
    whisperStatus: WhisperStatus | null;
    suggestedScheduleLocal: string;
    suggestedScheduleSeq: number;
    trendIdeaTitle: string;
    trendIdeaIsShort: boolean;
    trendIdeaSeq: number;
    onConsumeExternalSlot?: (seq: number) => void;
    onConsumeTrendIdea?: (seq: number) => void;
    onJobCreated: () => Promise<void>;
    onRefreshStatus?: () => Promise<void>;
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
    onConsumeExternalSlot,
    onConsumeTrendIdea,
    onJobCreated,
    onRefreshStatus,
    onIdleStateChange,
    onOpenAiSettings,
    onOpenSettings,
  }: Props = $props();

  const STAGE_MODES: readonly PreviewStageMode[] = ['split', 'source', 'clip'] as const;
  const TOOL_TABS: readonly LeftToolTab[] = [
    'clips',
    'framing',
    'subtitles',
    'audio_brand',
    'chapters',
  ] as const;

  let videoPreviewRef = $state<ReturnType<typeof VideoClipPreview> | null>(null);
  let verticalPreviewRef = $state<ReturnType<typeof VerticalFeedPreview> | null>(null);

  // Component-scoped controller (NEVER a module singleton) so 90s idle unmount reclaims 100% RAM.
  const studio = new StudioSession(() => ({
    config,
    whisperStatus,
    onJobCreated,
    onRefreshStatus,
    onPausePlayers: () => {
      videoPreviewRef?.pause();
      verticalPreviewRef?.pause();
    },
    onPlaySourceSegment: async (startSec, endSec) => {
      verticalPreviewRef?.pause();
      await tick();
      videoPreviewRef?.playSegment(startSec, endSec);
    },
    onSeekSource: async (sec) => {
      verticalPreviewRef?.pause();
      await tick();
      videoPreviewRef?.seekTo(sec);
    },
    onPlayMontage: async (segments) => {
      verticalPreviewRef?.pause();
      await tick();
      videoPreviewRef?.playMontage(segments);
    },
    onPlayVerticalClip: async () => {
      videoPreviewRef?.pause();
      await tick();
      verticalPreviewRef?.play();
    },
  }));

  let lastAppliedSlotSeq = 0;
  let lastAppliedTrendSeq = 0;

  $effect(() => {
    studio.syncConfigDefaults(config);
  });

  $effect(() => {
    if (suggestedScheduleSeq > lastAppliedSlotSeq && suggestedScheduleLocal) {
      lastAppliedSlotSeq = suggestedScheduleSeq;
      studio.applyExternalSlot(suggestedScheduleLocal);
      onConsumeExternalSlot?.(suggestedScheduleSeq);
    }
  });

  $effect(() => {
    if (trendIdeaSeq > lastAppliedTrendSeq && trendIdeaTitle.trim()) {
      lastAppliedTrendSeq = trendIdeaSeq;
      studio.applyExternalTrendIdea(trendIdeaTitle.trim(), trendIdeaIsShort);
      onConsumeTrendIdea?.(trendIdeaSeq);
    }
  });

  $effect(() => {
    if (!isActive) {
      videoPreviewRef?.pause();
      verticalPreviewRef?.pause();
      studio.subtitleEditorOpen = false;
    }
  });

  $effect(() => {
    onIdleStateChange?.(studio.canUnmountWhenIdle);
  });

  // Autosave: automatically tracks every persisted workspace field via StudioSession slice projections.
  $effect(() => {
    if (!isTauriRuntime()) return;
    const projectId = studio.trackPersistedDependencies();
    if (!projectId) return;
    return studio.scheduleDebouncedAutosave(projectId);
  });

  // Invalidate stale Preflight report whenever any dispatch input changes.
  $effect(() => {
    studio.trackPreflightDependencies(config);
    studio.composer.preflightReport = null;
  });

  // Invalidate stale Auto-QC report when active video path changes.
  $effect(() => {
    void studio.activeVideoPath;
    studio.composer.autoQcReport = null;
  });

  function switchStageMode(mode: PreviewStageMode) {
    if (mode === 'source') {
      verticalPreviewRef?.pause();
    } else if (mode === 'clip') {
      videoPreviewRef?.pause();
    }
    studio.previewStageMode = mode;
  }

  function handleStudioKeydown(e: KeyboardEvent) {
    if (!isActive || !studio.project || e.defaultPrevented) return;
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
    const isInteractiveEl = Boolean(
      target?.closest('button, a, summary, video, [role="button"], [role="tab"]'),
    );

    const mod = e.ctrlKey || e.metaKey;
    if (mod && e.key.toLowerCase() === 'z' && !e.shiftKey) {
      e.preventDefault();
      studio.handleUndo();
      return;
    }
    if (mod && (e.key.toLowerCase() === 'y' || (e.shiftKey && e.key.toLowerCase() === 'z'))) {
      e.preventDefault();
      studio.handleRedo();
      return;
    }
    if (mod || e.altKey) return;

    const maxDur = studio.project.probe?.duration_sec ?? 60;
    const lower = e.key.toLowerCase();
    if (e.code === 'Space') {
      if (isInteractiveEl) return;
      e.preventDefault();
      if (studio.previewStageMode === 'clip') {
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
      if (isInteractiveEl) return;
      e.preventDefault();
      videoPreviewRef?.seekBy(-1);
    } else if (e.key === 'ArrowRight') {
      if (isInteractiveEl) return;
      e.preventDefault();
      videoPreviewRef?.seekBy(1);
    } else if (lower === 'i') {
      e.preventDefault();
      const t = videoPreviewRef?.getCurrentTime() ?? studio.clips.clipStart;
      const nextStart = Math.max(0, Math.min(t, Math.max(0, studio.clips.clipEnd - 0.5)));
      studio.handleRangeChange(nextStart, studio.clips.clipEnd);
    } else if (lower === 'o') {
      e.preventDefault();
      const t = videoPreviewRef?.getCurrentTime() ?? studio.clips.clipEnd;
      const nextEnd = Math.min(maxDur, Math.max(studio.clips.clipStart + 0.5, t));
      studio.handleRangeChange(studio.clips.clipStart, nextEnd);
    }
  }

  onMount(() => {
    void studio.init();
  });

  onDestroy(() => {
    studio.dispose();
  });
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
    hasProject={Boolean(studio.project)}
    projectName={studio.project?.name ?? null}
    hasPreparedAssets={studio.hasPreparedAssets}
    canPublish={studio.canPublish}
  />

  <StudioImportBar
    bind:projectPathInput={studio.projectPathInput}
    project={studio.project}
    recentProjects={studio.recentProjects}
    busyMessage={studio.busyMessage}
    autoWhisperOnImport={studio.autoWhisperOnImport}
    narrationSource={studio.narrationSource}
    {whisperStatus}
    activeContextLabel={studio.activeContextLabel}
    saveIndicator={studio.saveIndicator}
    bind:appliedSlotNotice={studio.composer.appliedSlotNotice}
    showWhisperSetupBanner={studio.showWhisperSetupBanner}
    downloadingWhisper={studio.downloadingWhisper}
    bind:dismissedWhisperPrompt={studio.dismissedWhisperPrompt}
    whisperProgress={studio.whisperProgress}
    activeOfflineModelSizeMb={studio.activeOfflineModelSizeMb}
    renderProgress={studio.renderProgress}
    onImportPath={(p) => studio.importFromPath(p)}
    onBrowseVideo={() => studio.browseVideo()}
    onBrowseFolder={() => studio.browseFolder()}
    onAttachScript={() => studio.attachScriptFile()}
    onOpenProjectFile={() => studio.openProjectFile()}
    onSaveProjectFile={() => studio.saveProjectFile()}
    onToggleAutoWhisper={(checked) =>
      studio.persistStudioQuickConfig({ auto_whisper_on_import: checked })}
    onClearScript={() => studio.clearAttachedScript()}
    onResumeProject={(p) => studio.resumeProject(p)}
    onRemoveRecentProject={(id) => studio.removeRecentProject(id)}
    onQuickDownloadWhisper={() => studio.quickDownloadWhisperOffline()}
    {onOpenAiSettings}
    onCancelRender={studio.busyAction === 'render' || studio.busyAction === 'render_batch'
      ? () => studio.cancelActiveRender()
      : undefined}
  />

  <div class="studio-grid">
    <!-- Left Column: Unified Dual-Mode Stage + 5 Compact Studio Tool Tabs -->
    <div class="col">
      <section class="panel preview-stage-panel">
        <div class="card-head stage-head">
          <div class="stage-title-group">
            <h2 class="section-title">{i18n.t.studio.previewHeading}</h2>
            <div class="stage-mode-switch" role="tablist" aria-label={i18n.t.studio.previewTabListAria}>
              <button
                id="stage-tab-split"
                type="button"
                role="tab"
                tabindex={studio.previewStageMode === 'split' ? 0 : -1}
                aria-selected={studio.previewStageMode === 'split'}
                aria-controls="studio-stage-monitors"
                class="stage-mode-btn {studio.previewStageMode === 'split' ? 'active' : ''}"
                onclick={() => switchStageMode('split')}
                onkeydown={(e) =>
                  handleTablistKeydown(e, STAGE_MODES, studio.previewStageMode, switchStageMode)}
              >
                {i18n.t.studio.previewTabSplit}
              </button>
              <button
                id="stage-tab-source"
                type="button"
                role="tab"
                tabindex={studio.previewStageMode === 'source' ? 0 : -1}
                aria-selected={studio.previewStageMode === 'source'}
                aria-controls="studio-stage-monitors"
                class="stage-mode-btn {studio.previewStageMode === 'source' ? 'active' : ''}"
                onclick={() => switchStageMode('source')}
                onkeydown={(e) =>
                  handleTablistKeydown(e, STAGE_MODES, studio.previewStageMode, switchStageMode)}
              >
                {i18n.t.studio.previewTabSource}
              </button>
              <button
                id="stage-tab-clip"
                type="button"
                role="tab"
                tabindex={studio.previewStageMode === 'clip' ? 0 : -1}
                aria-selected={studio.previewStageMode === 'clip'}
                aria-controls="studio-stage-monitors"
                class="stage-mode-btn {studio.previewStageMode === 'clip' ? 'active' : ''}"
                onclick={() => switchStageMode('clip')}
                onkeydown={(e) =>
                  handleTablistKeydown(e, STAGE_MODES, studio.previewStageMode, switchStageMode)}
              >
                {i18n.t.studio.previewTabClip} ({studio.clips.renderedClips.length})
              </button>
            </div>
          </div>

          <div class="head-btn-row">
            <button
              type="button"
              class="btn btn-sm btn-ghost"
              onclick={() => studio.handleUndo()}
              disabled={!studio.clips.canUndo}
              title={`${i18n.t.studio.undoBtn} (Ctrl+Z) · ${i18n.t.studio.shortcutsHint}`}
            >
              {i18n.t.studio.undoBtn}
            </button>
            <button
              type="button"
              class="btn btn-sm btn-ghost"
              onclick={() => studio.handleRedo()}
              disabled={!studio.clips.canRedo}
              title={`${i18n.t.studio.redoBtn} (Ctrl+Y)`}
            >
              {i18n.t.studio.redoBtn}
            </button>
            <button
              type="button"
              class="btn btn-sm"
              onclick={() => void studio.runWhisperTranscribe()}
              disabled={!studio.project || Boolean(studio.busyMessage)}
            >
              {studio.busyAction === 'whisper'
                ? i18n.t.studio.transcribingBtn
                : studio.narrationSource === 'whisper_audio'
                  ? i18n.t.studio.retranscribeWhisperBtn
                  : i18n.t.studio.whisperSrtBtn}
            </button>
            <button
              type="button"
              class="btn btn-sm"
              onclick={() => void studio.exportSrtOnly()}
              disabled={!studio.project || !studio.seo?.srt_subtitles.trim() || Boolean(studio.busyMessage)}
            >
              {i18n.t.studio.exportSrtBtn}
            </button>
            <button
              type="button"
              class="btn btn-amber btn-sm"
              onclick={() => void studio.renderVerticalClip()}
              disabled={!studio.project || Boolean(studio.busyMessage)}
            >
              <Icon name="scissors" size={14} />
              <span>
                {studio.clips.renderedClip
                  ? i18n.t.studio.rerenderClipBtn
                  : i18n.t.studio.renderClipBtn}
              </span>
            </button>
          </div>
        </div>

        <div
          id="studio-stage-monitors"
          role="tabpanel"
          aria-labelledby={`stage-tab-${studio.previewStageMode}`}
          class="stage-monitors {studio.previewStageMode === 'split' ? 'is-split' : ''}"
        >
          <div class="stage-pane stage-pane-source" hidden={studio.previewStageMode === 'clip'}>
            <VideoClipPreview
              bind:this={videoPreviewRef}
              isActive={isActive && studio.previewStageMode !== 'clip'}
              videoPath={studio.project?.master_video_path ?? studio.project?.share_video_path ?? null}
              durationSec={studio.project?.probe?.duration_sec ?? 60}
              startSec={studio.clips.clipStart}
              endSec={studio.clips.clipEnd}
              cropMode={studio.clips.clipCropMode}
              cropXOffset={studio.clips.clipPanX}
              autoTrackFace={studio.clips.autoTrackFace}
              trackKeyframes={studio.clips.trackKeyframes}
              montageSegments={studio.clips.clipBuilderMode === 'montage'
                ? studio.clips.montageSegments
                : []}
              audioPeaks={studio.audioPeaks}
              onRangeChange={(s, e) => studio.handleRangeChange(s, e)}
              onManualFocusClick={(sec, x) => studio.handleManualFocusClick(sec, x)}
              onCaptureFrame={(sec) => studio.captureFrameAsThumbnail(sec)}
              onPlay={() => verticalPreviewRef?.pause()}
              onPickVideo={() => studio.browseVideo()}
              onPickFolder={() => studio.browseFolder()}
            />
          </div>
          <div class="stage-pane stage-pane-clip" hidden={studio.previewStageMode === 'source'}>
            <VerticalFeedPreview
              bind:this={verticalPreviewRef}
              isActive={isActive && studio.previewStageMode !== 'source'}
              lazyPreload={studio.previewStageMode === 'split'}
              onPlay={() => videoPreviewRef?.pause()}
              platformLabel={studio.composer.activeTarget === 'youtube'
                ? i18n.t.platformShort.youtube_shorts
                : i18n.platformName(studio.composer.activeTarget)}
              caption={studio.composer.activeVerticalCaption}
              renderedClip={studio.clips.renderedClip}
              sourceVideoPath={studio.project?.master_video_path ?? studio.project?.share_video_path ?? null}
              clipStart={studio.clips.clipStart}
              clipEnd={studio.clips.clipEnd}
              montageSegments={studio.clips.clipBuilderMode === 'montage'
                ? studio.clips.montageSegments
                : []}
              clipCropMode={studio.clips.clipCropMode}
              clipPanX={studio.clips.clipPanX}
              thumbPath={studio.clips.renderedClip?.thumbnail_path ??
                (studio.composer.ytThumbPath.trim() || null)}
              durationSec={studio.clips.renderedClip?.duration_sec ??
                Math.max(1, studio.clips.clipEnd - studio.clips.clipStart)}
              burnSubtitles={studio.pro.burnSubtitles}
              karaokeEnabled={studio.pro.burnSubtitles && studio.pro.karaokeSubtitles}
              subtitleStyle={studio.pro.subtitleStyle}
              subtitleFont={studio.pro.subtitleFont}
              subtitlePosition={studio.pro.subtitlePosition}
              subtitleFontSize={studio.pro.subtitleFontSize}
              subtitleMaxWords={studio.pro.subtitleMaxWords}
              autoTrackEnabled={studio.clips.autoTrackFace}
              sampleSubtitleLine={studio.activeSampleSubtitleLine}
              hookBannerText={studio.pro.hookBannerText}
              hookBannerSec={studio.pro.hookBannerSec}
              outroCtaText={studio.pro.outroCtaText}
              srtSubtitles={studio.seo?.srt_subtitles ?? ''}
              renderDirty={studio.renderSettingsDirty}
              onOpenFolder={(p) => void studio.openRenderedFolder(p)}
              onUseForPublish={studio.clips.renderedClip
                ? () =>
                    studio.clips.renderedClip &&
                    studio.useClipForShortPlatforms(studio.clips.renderedClip)
                : undefined}
            />
          </div>
        </div>
      </section>

      <!-- Compact 5-Tab Studio Tool Deck -->
      <section class="panel tools-deck-panel">
        <div class="tool-tabs" role="tablist" aria-label={i18n.t.studio.toolDeckTabListAria}>
          <button
            id="tool-tab-clips"
            type="button"
            role="tab"
            tabindex={studio.leftToolTab === 'clips' ? 0 : -1}
            aria-selected={studio.leftToolTab === 'clips'}
            aria-controls="tool-panel-clips"
            class="tool-tab {studio.leftToolTab === 'clips' ? 'active' : ''}"
            onclick={() => (studio.leftToolTab = 'clips')}
            onkeydown={(e) =>
              handleTablistKeydown(e, TOOL_TABS, studio.leftToolTab, (t) => (studio.leftToolTab = t))}
          >
            {i18n.t.studio.toolTabClips}
            {#if studio.clips.renderedClips.length > 0 || (studio.project?.recommended_clips.length ?? 0) > 0}
              <span class="tag tag-accent mono tool-count">
                {studio.clips.renderedClips.length > 0
                  ? studio.clips.renderedClips.length
                  : (studio.project?.recommended_clips.length ?? 0)}
              </span>
            {/if}
          </button>
          <button
            id="tool-tab-framing"
            type="button"
            role="tab"
            tabindex={studio.leftToolTab === 'framing' ? 0 : -1}
            aria-selected={studio.leftToolTab === 'framing'}
            aria-controls="tool-panel-framing"
            class="tool-tab {studio.leftToolTab === 'framing' ? 'active' : ''}"
            onclick={() => (studio.leftToolTab = 'framing')}
            onkeydown={(e) =>
              handleTablistKeydown(e, TOOL_TABS, studio.leftToolTab, (t) => (studio.leftToolTab = t))}
          >
            {i18n.t.studio.toolTabFraming}
            {#if studio.clips.autoTrackFace}
              <span class="tab-dot" aria-hidden="true"></span>
            {/if}
          </button>
          <button
            id="tool-tab-subtitles"
            type="button"
            role="tab"
            tabindex={studio.leftToolTab === 'subtitles' ? 0 : -1}
            aria-selected={studio.leftToolTab === 'subtitles'}
            aria-controls="tool-panel-subtitles"
            class="tool-tab {studio.leftToolTab === 'subtitles' ? 'active' : ''}"
            onclick={() => (studio.leftToolTab = 'subtitles')}
            onkeydown={(e) =>
              handleTablistKeydown(e, TOOL_TABS, studio.leftToolTab, (t) => (studio.leftToolTab = t))}
          >
            {i18n.t.studio.toolTabSubtitles}
          </button>
          <button
            id="tool-tab-audio_brand"
            type="button"
            role="tab"
            tabindex={studio.leftToolTab === 'audio_brand' ? 0 : -1}
            aria-selected={studio.leftToolTab === 'audio_brand'}
            aria-controls="tool-panel-audio_brand"
            class="tool-tab {studio.leftToolTab === 'audio_brand' ? 'active' : ''}"
            onclick={() => (studio.leftToolTab = 'audio_brand')}
            onkeydown={(e) =>
              handleTablistKeydown(e, TOOL_TABS, studio.leftToolTab, (t) => (studio.leftToolTab = t))}
          >
            {i18n.t.studio.toolTabAudioBrand}
          </button>
          <button
            id="tool-tab-chapters"
            type="button"
            role="tab"
            tabindex={studio.leftToolTab === 'chapters' ? 0 : -1}
            aria-selected={studio.leftToolTab === 'chapters'}
            aria-controls="tool-panel-chapters"
            class="tool-tab {studio.leftToolTab === 'chapters' ? 'active' : ''}"
            onclick={() => (studio.leftToolTab = 'chapters')}
            onkeydown={(e) =>
              handleTablistKeydown(e, TOOL_TABS, studio.leftToolTab, (t) => (studio.leftToolTab = t))}
          >
            {i18n.t.studio.toolTabChapters}
            {#if (studio.project?.chapters.length ?? 0) > 0}
              <span class="tag tag-neutral mono tool-count">{studio.project?.chapters.length}</span>
            {/if}
          </button>
        </div>

        <div
          class="tool-body"
          role="tabpanel"
          id={`tool-panel-${studio.leftToolTab}`}
          aria-labelledby={`tool-tab-${studio.leftToolTab}`}
        >
          {#if studio.leftToolTab === 'clips'}
            <StudioClipsTab {studio} />
          {:else if studio.leftToolTab === 'framing'}
            <StudioFramingTab
              project={studio.project}
              clipCropMode={studio.clips.clipCropMode}
              clipPanX={studio.clips.clipPanX}
              clipStart={studio.clips.clipStart}
              clipEnd={studio.clips.clipEnd}
              autoTrackFace={studio.clips.autoTrackFace}
              trackKeyframes={studio.clips.trackKeyframes}
              trackEngineUsed={studio.clips.trackEngineUsed}
              trackingBusy={studio.clips.trackingBusy}
              manualFocusCount={studio.clips.manualFocusCount}
              visionStatus={studio.clips.visionStatus}
              visionSubjectMode={studio.clips.visionSubjectMode}
              visionModelTier={studio.clips.visionModelTier}
              downloadingVision={studio.clips.downloadingVision}
              visionProgress={studio.clips.visionProgress}
              onCropChange={(m, o, rec) => studio.handleCropChange(m, o, rec)}
              onPanStart={() => studio.recordHistoryBeforeEdit()}
              onRangeChange={(s, e) => studio.handleRangeChange(s, e)}
              onScheduleRetrackPreview={() => studio.scheduleRetrackPreview()}
              onToggleAutoTrack={(en) => studio.handleToggleAutoTrack(en)}
              onResetManualFocus={() => studio.handleResetManualFocus()}
              onRunFaceTrackPreview={() => studio.runFaceTrackPreview()}
              onPersistVisionPatch={(patch) => studio.persistStudioQuickConfig(patch)}
              onDownloadVisionPack={() => studio.handleStudioDownloadVisionPack()}
              onDeleteVisionModel={(id) => studio.handleStudioDeleteVisionModel(id)}
            />
          {:else if studio.leftToolTab === 'subtitles'}
            <StudioSubtitlesTab
              pro={studio.pro}
              wordCount={studio.wordCount}
              hasSrt={Boolean(studio.seo?.srt_subtitles.trim())}
              subtitleEditorOpen={studio.subtitleEditorOpen}
              renderDirty={studio.renderSettingsDirty}
              onToggleSubtitleEditor={() =>
                (studio.subtitleEditorOpen = !studio.subtitleEditorOpen)}
            />
            {#if studio.subtitleEditorOpen}
              <div class="sub-editor-wrap">
                <SubtitleEditorDrawer
                  srtContent={studio.seo?.srt_subtitles ?? ''}
                  clipStart={studio.clips.clipStart}
                  clipEnd={studio.clips.clipEnd}
                  wordCount={studio.wordCount}
                  onSave={(srt) => studio.saveEditedSrt(srt)}
                  onClose={() => (studio.subtitleEditorOpen = false)}
                />
              </div>
            {/if}
          {:else if studio.leftToolTab === 'audio_brand'}
            <StudioAudioBrandTab
              pro={studio.pro}
              cropMode={studio.clips.clipCropMode}
              encoderCaps={studio.encoderCaps}
              onPickBgm={() => void studio.pickBgmFile()}
              onPickWatermark={() => void studio.pickWatermarkFile()}
            />
          {:else}
            <StudioChaptersTab
              project={studio.project}
              detectingChaptersBusy={studio.detectingChaptersBusy}
              busyMessage={studio.busyMessage}
              onDetectChapters={() => studio.runDetectChapters()}
              onSyncChaptersToDescription={(chapters) =>
                studio.syncChaptersIntoDescription(chapters, true)}
              onSeekChapter={(startSec) => void studio.seekChapter(startSec)}
            />
          {/if}
        </div>
      </section>
    </div>

    <StudioSeoComposer
      {studio}
      {config}
      onGoToClipBuilder={() => {
        studio.leftToolTab = 'clips';
        switchStageMode(studio.clips.renderedClips.length > 0 ? 'clip' : 'source');
      }}
      onOpenSettings={onOpenSettings
        ? (sub) => {
            if (sub === 'accounts' || sub === 'advanced') {
              onOpenSettings(sub);
            } else if (sub === 'ai') {
              onOpenAiSettings();
            } else {
              onOpenSettings('accounts');
            }
          }
        : undefined}
    />
  </div>

  {#if studio.toast}
    <FloatingToast
      kind={studio.toast.kind}
      text={studio.toast.text}
      actionLabel={studio.toast.showAiLink ? i18n.t.studio.openAiSettingsBtn : undefined}
      actionIcon={studio.toast.showAiLink ? 'sliders' : undefined}
      onAction={studio.toast.showAiLink
        ? () => {
            studio.toast = null;
            onOpenAiSettings();
          }
        : undefined}
      onDismiss={() => (studio.toast = null)}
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

  .stage-pane[hidden] {
    display: none;
  }

  .card-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    flex-wrap: wrap;
    gap: 10px;
    margin-bottom: 14px;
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
    transition: color 140ms ease, background-color 140ms ease;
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
    .tool-tab {
      min-height: 44px;
    }
  }
</style>
