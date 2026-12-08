<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
  import { formatDuration, mediaUrlFromPath } from '../api';
  import { i18n } from '../i18n/index.svelte';
  import { computeSafeZoneBox } from '../studioReducer';
  import type {
    AudioPeak,
    FaceTrackKeyframe,
    MontageSegment,
    VerticalCropMode,
  } from '../types';
  import Icon from './Icon.svelte';

  interface Props {
    videoPath: string | null;
    durationSec: number;
    startSec: number;
    endSec: number;
    cropMode: VerticalCropMode;
    cropXOffset: number;
    autoTrackFace?: boolean;
    trackKeyframes?: FaceTrackKeyframe[];
    trackEngineLabel?: string | null;
    montageSegments?: MontageSegment[];
    audioPeaks?: AudioPeak[];
    trackingBusy?: boolean;
    isActive?: boolean;
    showFramingControls?: boolean;
    manualFocusCount?: number;
    onRangeChange: (start: number, end: number) => void;
    onCropChange: (mode: VerticalCropMode, offset: number, recordHistory?: boolean) => void;
    onPanStart?: () => void;
    onToggleAutoTrack?: (enabled: boolean) => void;
    onAnalyzeTrack?: () => void;
    onManualFocusClick?: (clipRelSec: number, centerXNorm: number) => void;
    onResetManualFocus?: () => void;
    onCaptureFrame?: (timestampSec: number) => void;
    onPlay?: () => void;
    onPickVideo?: () => void;
    onPickFolder?: () => void;
  }

  let {
    videoPath,
    durationSec,
    startSec,
    endSec,
    cropMode,
    cropXOffset,
    autoTrackFace = false,
    trackKeyframes = [],
    trackEngineLabel = null,
    montageSegments = [],
    audioPeaks = [],
    trackingBusy = false,
    isActive = true,
    showFramingControls = true,
    manualFocusCount = 0,
    onRangeChange,
    onCropChange,
    onPanStart,
    onToggleAutoTrack,
    onAnalyzeTrack,
    onManualFocusClick,
    onResetManualFocus,
    onCaptureFrame,
    onPlay,
    onPickVideo,
    onPickFolder,
  }: Props = $props();

  let videoEl: HTMLVideoElement | null = $state(null);
  let videoNaturalW = $state(1920);
  let videoNaturalH = $state(1080);
  let currentTime = $state(0);
  let showSafeZone = $state(true);
  let isPlaying = $state(false);
  let segmentPlayEnd = $state<number | null>(null);
  let montageQueue = $state.raw<MontageSegment[]>([]);
  let montageIndex = $state(0);
  let pendingPlayRange: { start: number; end: number } | null = null;
  let savedInactiveTime: number | null = null;
  let rafId: number | null = null;

  let videoSrc = $derived(mediaUrlFromPath(videoPath));
  let safeDuration = $derived(Math.max(1, durationSec || 60));
  let clipLength = $derived(Math.max(0, endSec - startSec));

  function interpolatedCenterNorm(tClip: number, kfs: FaceTrackKeyframe[]): number {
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

  let safeZone = $derived(
    computeSafeZoneBox(
      autoTrackFace ? 'crop' : cropMode,
      cropXOffset,
      videoNaturalW,
      videoNaturalH,
    ),
  );
  let cropBoxWidthPct = $derived(safeZone.widthFrac * 100);
  let cropBoxLeftPct = $derived.by(() => {
    if (autoTrackFace && trackKeyframes.length > 0) {
      const rel = Math.max(0, currentTime - startSec);
      const center = interpolatedCenterNorm(rel, trackKeyframes);
      return Math.min(100 - cropBoxWidthPct, Math.max(0, center * 100 - cropBoxWidthPct / 2));
    }
    return safeZone.leftFrac * 100;
  });
  let startPct = $derived(Math.min(100, Math.max(0, (startSec / safeDuration) * 100)));
  let widthPct = $derived(
    Math.min(100 - startPct, Math.max(2, (clipLength / safeDuration) * 100)),
  );
  let playheadPct = $derived(Math.min(100, Math.max(0, (currentTime / safeDuration) * 100)));
  let isOutsideClipRange = $derived(
    Boolean(videoSrc) &&
      autoTrackFace &&
      montageQueue.length === 0 &&
      (currentTime < startSec - 0.15 || currentTime > endSec + 0.15),
  );

  $effect(() => {
    void videoPath;
    videoNaturalW = 1920;
    videoNaturalH = 1080;
    currentTime = 0;
    savedInactiveTime = null;
    segmentPlayEnd = null;
    montageQueue = [];
    montageIndex = 0;
    pendingPlayRange = null;
    stopRafLoop();
  });

  function releaseVideoEl(el: HTMLVideoElement | null) {
    if (!el) return;
    if (!el.paused) {
      el.pause();
    }
    el.removeAttribute('src');
    el.load();
  }

  function releaseVideoDecoder() {
    releaseVideoEl(videoEl);
  }

  function releaseOnDestroy(node: HTMLVideoElement) {
    return {
      destroy() {
        releaseVideoEl(node);
      },
    };
  }

  $effect(() => {
    if (!isActive) {
      const t = untrack(() => currentTime);
      if (t > 0) {
        savedInactiveTime = t;
      }
      stopRafLoop();
      isPlaying = false;
      segmentPlayEnd = null;
      montageQueue = [];
      montageIndex = 0;
      releaseVideoDecoder();
    }
  });

  onDestroy(() => {
    stopRafLoop();
    releaseVideoDecoder();
  });

  function stopRafLoop() {
    if (rafId !== null) {
      cancelAnimationFrame(rafId);
      rafId = null;
    }
  }

  function advancePlaybackOnEnd(): boolean {
    if (!videoEl || segmentPlayEnd === null || currentTime < segmentPlayEnd - 0.04) {
      return true;
    }
    if (montageQueue.length > 0 && montageIndex + 1 < montageQueue.length) {
      const nextIdx = montageIndex + 1;
      montageIndex = nextIdx;
      const nextSeg = montageQueue[nextIdx];
      const nextStart = Math.max(0, Math.min(nextSeg.start_sec, safeDuration));
      const nextEnd = Math.max(nextStart + 0.4, Math.min(nextSeg.end_sec, safeDuration));
      segmentPlayEnd = nextEnd;
      currentTime = nextStart;
      videoEl.currentTime = nextStart;
      return true;
    }
    videoEl.pause();
    segmentPlayEnd = null;
    montageQueue = [];
    montageIndex = 0;
    isPlaying = false;
    return false;
  }

  function tickRaf() {
    if (!videoEl) {
      rafId = null;
      return;
    }
    currentTime = videoEl.currentTime;
    if (!advancePlaybackOnEnd()) {
      rafId = null;
      return;
    }
    if (!videoEl.paused && !videoEl.ended) {
      rafId = requestAnimationFrame(tickRaf);
    } else {
      rafId = null;
    }
  }

  function startRafLoop() {
    stopRafLoop();
    // Only run 60fps RAF when live auto-track or segment/montage bounds require frame precision;
    // regular playback uses native ontimeupdate (~4Hz) to avoid unnecessary main-thread churn.
    if ((autoTrackFace && trackKeyframes.length > 0) || segmentPlayEnd !== null) {
      rafId = requestAnimationFrame(tickRaf);
    }
  }

  export function seekTo(sec: number) {
    const clamped = Math.max(0, Math.min(sec, safeDuration));
    currentTime = clamped;
    segmentPlayEnd = null;
    montageQueue = [];
    montageIndex = 0;
    pendingPlayRange = null;
    if (!videoEl || videoEl.readyState < 1) {
      savedInactiveTime = clamped;
      return;
    }
    savedInactiveTime = null;
    videoEl.currentTime = clamped;
  }

  export function playSegment(start: number, end: number) {
    const clampedStart = Math.max(0, Math.min(start, safeDuration));
    const clampedEnd = Math.max(clampedStart + 0.5, Math.min(end, safeDuration));
    montageQueue = [];
    montageIndex = 0;
    currentTime = clampedStart;
    segmentPlayEnd = clampedEnd;
    if (!videoEl) return;
    if (videoEl.readyState < 1) {
      pendingPlayRange = { start: clampedStart, end: clampedEnd };
      return;
    }
    pendingPlayRange = null;
    videoEl.currentTime = clampedStart;
    void videoEl.play().catch(() => {});
  }

  export function playMontage(segments: MontageSegment[]) {
    const valid = segments.filter((s) => s.end_sec > s.start_sec + 0.2);
    if (valid.length === 0) return;
    montageQueue = valid;
    montageIndex = 0;
    const clampedStart = Math.max(0, Math.min(valid[0].start_sec, safeDuration));
    const clampedEnd = Math.max(clampedStart + 0.4, Math.min(valid[0].end_sec, safeDuration));
    currentTime = clampedStart;
    segmentPlayEnd = clampedEnd;
    if (!videoEl) return;
    if (videoEl.readyState < 1) {
      pendingPlayRange = { start: clampedStart, end: clampedEnd };
      return;
    }
    pendingPlayRange = null;
    videoEl.currentTime = clampedStart;
    void videoEl.play().catch(() => {});
  }

  export function pause() {
    segmentPlayEnd = null;
    montageQueue = [];
    montageIndex = 0;
    pendingPlayRange = null;
    isPlaying = false;
    stopRafLoop();
    if (videoEl && !videoEl.paused) {
      videoEl.pause();
    }
  }

  export function togglePlay() {
    if (!videoEl) return;
    if (videoEl.paused) {
      void videoEl.play().catch(() => {});
    } else {
      pause();
    }
  }

  export function seekBy(deltaSec: number) {
    const base = videoEl ? videoEl.currentTime : currentTime;
    seekTo(base + deltaSec);
  }

  export function getCurrentTime(): number {
    return videoEl ? videoEl.currentTime : currentTime;
  }

  function handleLoadedMetadata() {
    if (videoEl && videoEl.videoWidth > 0 && videoEl.videoHeight > 0) {
      videoNaturalW = videoEl.videoWidth;
      videoNaturalH = videoEl.videoHeight;
    }
    if (pendingPlayRange && videoEl) {
      const { start, end } = pendingPlayRange;
      pendingPlayRange = null;
      savedInactiveTime = null;
      segmentPlayEnd = end;
      currentTime = start;
      videoEl.currentTime = start;
      void videoEl.play().catch(() => {});
      return;
    }
    if (savedInactiveTime !== null && videoEl) {
      const resumeSec = Math.max(0, Math.min(savedInactiveTime, safeDuration));
      savedInactiveTime = null;
      currentTime = resumeSec;
      videoEl.currentTime = resumeSec;
    }
  }

  function handleStageFocusClick(e: MouseEvent) {
    if (!autoTrackFace || !onManualFocusClick) return;
    const el = e.currentTarget as HTMLButtonElement;
    const rect = el.getBoundingClientRect();
    if (rect.width <= 0) return;
    const centerNorm = Math.max(0.16, Math.min(0.84, (e.clientX - rect.left) / rect.width));
    const relSec = Math.max(0, currentTime - startSec);
    onManualFocusClick(relSec, centerNorm);
  }

  function handleStartInput(raw: string) {
    const parsed = parseFloat(raw);
    if (!Number.isFinite(parsed)) return;
    const maxStart = Math.max(0, safeDuration - 1);
    const nextStart = Math.round(Math.max(0, Math.min(parsed, maxStart)) * 10) / 10;
    const nextEnd = Math.round(Math.min(safeDuration, Math.max(endSec, nextStart + 1)) * 10) / 10;
    onRangeChange(nextStart, nextEnd);
  }

  function handleEndInput(raw: string) {
    const parsed = parseFloat(raw);
    if (!Number.isFinite(parsed)) return;
    const minEnd = Math.min(safeDuration, startSec + 1);
    const nextEnd = Math.round(Math.max(minEnd, Math.min(parsed, safeDuration)) * 10) / 10;
    onRangeChange(startSec, nextEnd);
  }

  function setStartHere() {
    const maxStart = Math.max(0, safeDuration - 1);
    const nextStart = Math.round(Math.max(0, Math.min(currentTime, maxStart)) * 10) / 10;
    const nextEnd = Math.round(Math.min(safeDuration, Math.max(endSec, nextStart + 1)) * 10) / 10;
    onRangeChange(nextStart, nextEnd);
  }

  function setEndHere() {
    const nextEnd = Math.round(Math.min(safeDuration, currentTime) * 10) / 10;
    if (nextEnd >= startSec + 1) {
      onRangeChange(startSec, nextEnd);
    }
  }

  function handleTimelineClick(e: MouseEvent) {
    const el = e.currentTarget as HTMLButtonElement;
    const rect = el.getBoundingClientRect();
    if (rect.width <= 0) return;
    const ratio = Math.min(1, Math.max(0, (e.clientX - rect.left) / rect.width));
    seekTo(ratio * safeDuration);
  }
</script>

<div class="preview-shell">
  <div class="stage">
    {#if videoSrc}
      <video
        bind:this={videoEl}
        use:releaseOnDestroy
        src={isActive ? videoSrc : undefined}
        preload="metadata"
        controls
        playsinline
        width="1280"
        height="720"
        class="video-el"
        onloadedmetadata={handleLoadedMetadata}
        onplay={() => {
          isPlaying = true;
          onPlay?.();
          startRafLoop();
        }}
        onpause={() => {
          isPlaying = false;
          stopRafLoop();
        }}
        onended={() => {
          isPlaying = false;
          segmentPlayEnd = null;
          stopRafLoop();
        }}
        ontimeupdate={() => {
          if (videoEl) {
            currentTime = videoEl.currentTime;
            advancePlaybackOnEnd();
          }
        }}
      >
        <track kind="captions" />
      </video>

      {#if autoTrackFace && onManualFocusClick}
        <button
          type="button"
          class="focus-click-layer"
          aria-label={i18n.t.studio.autoTrackClickFocusHint}
          title={i18n.t.studio.autoTrackClickFocusHint}
          onclick={handleStageFocusClick}
        ></button>
      {/if}

      {#if cropMode === 'crop' || autoTrackFace}
        <div
          class="crop-dim crop-dim-left"
          style={`width: ${cropBoxLeftPct.toFixed(2)}%;`}
          aria-hidden="true"
        ></div>
        <div
          class="crop-dim crop-dim-right"
          style={`left: ${(cropBoxLeftPct + cropBoxWidthPct).toFixed(2)}%;`}
          aria-hidden="true"
        ></div>
        <div
          class="crop-frame"
          style={`left: ${cropBoxLeftPct.toFixed(2)}%; width: ${cropBoxWidthPct.toFixed(2)}%;`}
          aria-label={i18n.t.studio.cropFrameAria}
        >
          <span class="crop-tag {showSafeZone ? 'below-safe' : ''} mono">
            {autoTrackFace ? (isPlaying ? '9:16 TRACKING LIVE' : '9:16 AUTO-TRACK') : '9:16 CROP'}
          </span>
          {#if autoTrackFace}
            <span class="crop-crosshair" aria-hidden="true"></span>
          {/if}
          {#if showSafeZone}
            <div class="safe-top">{i18n.t.studio.safeTop}</div>
            <div class="safe-right">{i18n.t.studio.safeRight}</div>
            <div class="safe-bottom">{i18n.t.studio.safeBottom}</div>
          {/if}
        </div>
      {:else if showSafeZone}
        <div class="pad-note">
          {cropMode === 'pad_blur'
            ? i18n.t.studio.padModeBannerBlur
            : cropMode === 'pad_solid'
              ? i18n.t.studio.padModeBannerSolid
              : cropMode === 'split_top_face'
                ? i18n.t.studio.splitModeBannerTopFace
                : i18n.t.studio.splitModeBannerTopScreen}
        </div>
      {/if}
    {:else}
      <div class="empty-video">
        <div class="empty-icon">
          <Icon name="film" size={24} />
        </div>
        <div class="empty-title">{i18n.t.studio.videoPreviewEmptyTitle}</div>
        <p class="empty-body">{i18n.t.studio.videoPreviewEmptyBody}</p>
        {#if onPickVideo || onPickFolder}
          <div class="empty-actions">
            {#if onPickVideo}
              <button type="button" class="btn btn-primary btn-sm" onclick={onPickVideo}>
                <Icon name="film" size={14} />
                <span>{i18n.t.studio.pickVideo}</span>
              </button>
            {/if}
            {#if onPickFolder}
              <button type="button" class="btn btn-sm" onclick={onPickFolder}>
                <Icon name="folder" size={14} />
                <span>{i18n.t.studio.pickFolder}</span>
              </button>
            {/if}
          </div>
        {/if}
      </div>
    {/if}
  </div>

  <!-- Visual Clip Range Timeline -->
  <div class="timeline-block">
    <div class="timeline-meta mono">
      <span>{formatDuration(startSec)}</span>
      <span class="timeline-center">
        {#if montageQueue.length > 0 && isPlaying}
          <span class="seg-live-pill">
            {i18n.t.studio.montagePlayingBadge} ({montageIndex + 1}/{montageQueue.length} · {montageQueue[montageIndex]?.role || i18n.t.studio.montageCustomRole})
          </span>
        {:else}
          {i18n.t.studio.clipDuration}: <strong>{clipLength.toFixed(1)}s</strong>
          {#if segmentPlayEnd !== null && isPlaying}
            <span class="seg-live-pill">· {i18n.t.studio.playingSegmentBadge}</span>
          {/if}
        {/if}
      </span>
      <span>{formatDuration(endSec)} / {formatDuration(safeDuration)}</span>
    </div>
    <button
      type="button"
      class="timeline-track"
      onclick={handleTimelineClick}
      disabled={!videoSrc}
      aria-label={i18n.t.studio.timelineLabel}
    >
      {#if montageSegments.length > 0}
        {#each montageSegments as mseg, idx}
          {@const mStart = Math.min(99, Math.max(0, (mseg.start_sec / safeDuration) * 100))}
          {@const mWidth = Math.min(
            100 - mStart,
            Math.max(1.5, ((Math.max(0.5, mseg.end_sec - mseg.start_sec)) / safeDuration) * 100),
          )}
          <span
            class="timeline-montage-seg {montageQueue.length > 0 && idx === montageIndex && isPlaying ? 'active' : ''}"
            style={`left: ${mStart.toFixed(2)}%; width: ${mWidth.toFixed(2)}%;`}
          ></span>
        {/each}
      {:else}
        <span
          class="timeline-range"
          style={`left: ${startPct.toFixed(2)}%; width: ${widthPct.toFixed(2)}%;`}
        ></span>
      {/if}
      {#each audioPeaks as pk}
        {@const pkPct = Math.min(99, Math.max(1, (pk.time_sec / safeDuration) * 100))}
        <span
          class="timeline-peak"
          style={`left: ${pkPct.toFixed(2)}%;`}
          title={`${i18n.t.studio.audioPeaksBadge}: ${formatDuration(pk.time_sec)} (${pk.rms_db} dB)`}
        ></span>
      {/each}
      {#if videoSrc}
        <span class="timeline-playhead" style={`left: ${playheadPct.toFixed(2)}%;`}></span>
      {/if}
    </button>
  </div>

  <div class="controls-bar">
    <div class="transport-row">
      <div class="transport-btns">
        <button type="button" class="btn btn-sm" onclick={() => seekTo(startSec)} disabled={!videoSrc}>
          {i18n.t.studio.jumpToIn} ({formatDuration(startSec)})
        </button>
        <button type="button" class="btn btn-sm" onclick={setStartHere} disabled={!videoSrc}>
          {i18n.t.studio.setIn}
        </button>
        <button type="button" class="btn btn-sm" onclick={setEndHere} disabled={!videoSrc}>
          {i18n.t.studio.setOut}
        </button>
        {#if onCaptureFrame}
          <button
            type="button"
            class="btn btn-sm"
            onclick={() => onCaptureFrame(currentTime)}
            disabled={!videoSrc}
          >
            {i18n.t.studio.captureFrameBtn} ({formatDuration(currentTime)})
          </button>
        {/if}
      </div>

      <div class="transport-status">
        <span class="tag {clipLength <= 90 ? 'tag-accent' : 'tag-amber'} mono">
          {clipLength.toFixed(1)}s · {clipLength <= 90 ? i18n.t.studio.reelsOk : i18n.t.studio.reelsOver}
        </span>
        {#if isOutsideClipRange}
          <span class="tag tag-amber">{i18n.t.studio.outOfRangeHint}</span>
          <button type="button" class="btn btn-sm" onclick={() => seekTo(startSec)}>
            {i18n.t.studio.jumpToIn}
          </button>
        {/if}
        <label class="studio-check">
          <input type="checkbox" bind:checked={showSafeZone} />
          <span>{i18n.t.studio.safeZoneToggle}</span>
        </label>
      </div>
    </div>

    {#if showFramingControls}
      <div class="framing-grid">
        <div class="framing-mode">
          <label class="field-label" for="crop-mode">{i18n.t.studio.verticalModeLabel}</label>
          <select
            id="crop-mode"
            class="select"
            value={cropMode}
            onchange={(e) =>
              onCropChange((e.currentTarget.value as VerticalCropMode) || 'pad_blur', cropXOffset)}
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
              {autoTrackFace ? 'AUTO' : `${Math.round(cropXOffset * 100)}%`}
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
              disabled={cropMode !== 'crop' || autoTrackFace}
              value={cropXOffset}
              onpointerdown={() => onPanStart?.()}
              onkeydown={() => onPanStart?.()}
              oninput={(e) => onCropChange(cropMode, parseFloat(e.currentTarget.value), false)}
            />
          </div>
        </div>

        <div class="range-inputs">
          <div>
            <label class="field-label nowrap" for="start-sec">
              {i18n.t.studio.inSeconds} · <span class="mono">{formatDuration(startSec)}</span>
            </label>
            <input
              id="start-sec"
              class="input mono"
              type="number"
              min="0"
              max={safeDuration}
              step="0.5"
              value={startSec}
              onchange={(e) => handleStartInput(e.currentTarget.value)}
            />
          </div>
          <div>
            <label class="field-label nowrap" for="end-sec">
              {i18n.t.studio.outSeconds} · <span class="mono">{formatDuration(endSec)}</span>
            </label>
            <input
              id="end-sec"
              class="input mono"
              type="number"
              min="1"
              max={safeDuration}
              step="0.5"
              value={endSec}
              onchange={(e) => handleEndInput(e.currentTarget.value)}
            />
          </div>
        </div>
      </div>

      {#if onToggleAutoTrack}
        <div class="track-bar {autoTrackFace ? 'active' : ''}">
          <div class="track-left">
            <label class="studio-check track-check">
              <input
                type="checkbox"
                checked={autoTrackFace}
                onchange={(e) => onToggleAutoTrack(e.currentTarget.checked)}
              />
              <Icon name="target" size={14} />
              <span><strong>{i18n.t.studio.autoTrackLabel}</strong></span>
            </label>
            <span class="track-hint">
              {autoTrackFace ? i18n.t.studio.autoTrackClickFocusHint : i18n.t.studio.autoTrackHint}
            </span>
          </div>
          {#if autoTrackFace && onAnalyzeTrack}
            <div class="track-right">
              {#if manualFocusCount > 0 && onResetManualFocus}
                <button type="button" class="btn btn-sm" onclick={onResetManualFocus}>
                  {i18n.t.studio.autoTrackResetManualBtn} ({manualFocusCount})
                </button>
              {/if}
              {#if trackKeyframes.length > 0}
                <span class="tag tag-accent mono">{trackKeyframes.length} kf</span>
              {/if}
              <button
                type="button"
                class="btn btn-sm"
                disabled={!videoSrc || trackingBusy}
                onclick={onAnalyzeTrack}
              >
                <Icon name="target" size={13} />
                <span>
                  {trackingBusy ? i18n.t.studio.previewTrackingBtn : i18n.t.studio.previewTrackBtn}
                </span>
              </button>
            </div>
          {/if}
        </div>
      {/if}
    {/if}
  </div>
</div>

<style>
  .preview-shell {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .stage {
    position: relative;
    aspect-ratio: 16 / 9;
    width: 100%;
    background: #080a0e;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    overflow: hidden;
  }

  .video-el {
    width: 100%;
    height: 100%;
    object-fit: contain;
    display: block;
  }

  .crop-dim {
    position: absolute;
    top: 0;
    bottom: 0;
    background: rgba(8, 10, 14, 0.62);
    pointer-events: none;
  }

  .crop-dim-left {
    left: 0;
  }

  .crop-dim-right {
    right: 0;
  }

  .crop-frame {
    position: absolute;
    top: 0;
    bottom: 0;
    border: 2px solid var(--accent);
    pointer-events: none;
  }

  .focus-click-layer {
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    bottom: 54px;
    border: none;
    padding: 0;
    background: transparent;
    cursor: crosshair;
    z-index: 2;
  }

  .crop-crosshair {
    position: absolute;
    left: 50%;
    top: 38%;
    width: 18px;
    height: 18px;
    transform: translate(-50%, -50%);
    border-radius: 50%;
    border: 2px solid var(--accent);
    background: rgba(92, 164, 246, 0.18);
  }

  .seg-live-pill {
    color: var(--accent);
    font-weight: 700;
  }

  .crop-tag {
    position: absolute;
    top: 8px;
    left: 8px;
    z-index: 3;
    background: var(--accent);
    color: var(--accent-ink);
    font-size: 10px;
    font-weight: 700;
    padding: 2px 6px;
    border-radius: 4px;
    transition: top 140ms ease;
  }

  .crop-tag.below-safe {
    top: calc(12% + 6px);
  }

  .safe-top {
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    height: 12%;
    background: rgba(248, 113, 113, 0.22);
    border-bottom: 1px dashed rgba(248, 113, 113, 0.75);
    font-size: 10px;
    display: flex;
    align-items: center;
    justify-content: center;
    color: #ffe4e4;
  }

  .safe-right {
    position: absolute;
    right: 0;
    top: 42%;
    bottom: 24%;
    width: 18%;
    background: rgba(245, 184, 65, 0.22);
    border-left: 1px dashed rgba(245, 184, 65, 0.78);
    font-size: 9px;
    display: flex;
    align-items: center;
    justify-content: center;
    color: #fff2cc;
    text-align: center;
  }

  .safe-bottom {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    height: 24%;
    background: rgba(248, 113, 113, 0.22);
    border-top: 1px dashed rgba(248, 113, 113, 0.75);
    font-size: 10px;
    display: flex;
    align-items: center;
    justify-content: center;
    color: #ffe4e4;
    text-align: center;
    padding: 0 6px;
  }

  .pad-note {
    position: absolute;
    left: 10px;
    top: 10px;
    right: 10px;
    background: rgba(12, 14, 18, 0.88);
    border: 1px solid var(--accent-border);
    color: #f3f5f8;
    padding: 6px 10px;
    font-size: 12px;
    border-radius: var(--radius-sm);
    pointer-events: none;
  }

  .empty-video {
    height: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    text-align: center;
    padding: 24px;
    color: #b6c0d2;
  }

  .empty-icon {
    width: 48px;
    height: 48px;
    border-radius: var(--radius-lg);
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--accent);
    display: grid;
    place-items: center;
    margin-bottom: 12px;
  }

  .empty-title {
    color: #f3f5f8;
    font-weight: 700;
    font-size: 14.5px;
    margin-bottom: 4px;
  }

  .empty-body {
    margin: 0;
    max-width: 38ch;
    font-size: 12.5px;
    color: #9ba7bc;
  }

  .empty-actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 8px;
    margin-top: 12px;
  }

  .timeline-block {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .timeline-meta {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 8px;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .timeline-center {
    color: var(--text-secondary);
  }

  .timeline-track {
    position: relative;
    width: 100%;
    height: 14px;
    border-radius: 999px;
    background: var(--bg-inset);
    border: 1px solid var(--border);
    padding: 0;
    overflow: hidden;
  }

  .timeline-range {
    position: absolute;
    top: 2px;
    bottom: 2px;
    border-radius: 999px;
    background: var(--accent);
    opacity: 0.72;
  }

  .timeline-montage-seg {
    position: absolute;
    top: 2px;
    bottom: 2px;
    border-radius: 999px;
    background: var(--accent);
    opacity: 0.55;
    border: 1px solid rgba(255, 255, 255, 0.25);
  }

  .timeline-montage-seg.active {
    opacity: 0.95;
    box-shadow: 0 0 0 1px var(--amber);
  }

  .timeline-playhead {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 2px;
    background: var(--amber);
  }

  .timeline-peak {
    position: absolute;
    top: 2px;
    bottom: 2px;
    width: 3px;
    border-radius: 2px;
    background: var(--amber);
    opacity: 0.78;
    pointer-events: none;
  }

  .controls-bar {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .transport-row {
    display: flex;
    justify-content: space-between;
    align-items: center;
    flex-wrap: wrap;
    gap: 10px;
  }

  .transport-btns {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .transport-status {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 10px;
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
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 10px;
    padding: 9px 12px;
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    border: 1px solid var(--border);
  }

  .track-bar.active {
    border-color: var(--accent-border);
    background: var(--accent-soft);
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
    gap: 8px;
  }

  @media (max-width: 1120px) {
    .framing-grid {
      grid-template-columns: 1fr 1fr;
    }
    .framing-mode {
      grid-column: 1 / -1;
    }
  }

  @media (max-width: 640px) {
    .framing-grid {
      grid-template-columns: 1fr;
    }
  }
</style>
