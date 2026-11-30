<script lang="ts">
  import { formatDuration, mediaUrlFromPath } from '../api';
  import { i18n } from '../i18n/index.svelte';
  import type { AudioPeak, FaceTrackKeyframe, VerticalCropMode } from '../types';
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
    audioPeaks?: AudioPeak[];
    trackingBusy?: boolean;
    onRangeChange: (start: number, end: number) => void;
    onCropChange: (mode: VerticalCropMode, offset: number) => void;
    onToggleAutoTrack?: (enabled: boolean) => void;
    onAnalyzeTrack?: () => void;
    onCaptureFrame?: (timestampSec: number) => void;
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
    audioPeaks = [],
    trackingBusy = false,
    onRangeChange,
    onCropChange,
    onToggleAutoTrack,
    onAnalyzeTrack,
    onCaptureFrame,
    onPickVideo,
    onPickFolder,
  }: Props = $props();

  let videoEl: HTMLVideoElement | null = $state(null);
  let currentTime = $state(0);
  let showSafeZone = $state(true);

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

  // 9:16 crop width inside a 16:9 frame is (9/16)/(16/9) = 31.64% of width.
  let cropBoxLeftPct = $derived.by(() => {
    if (autoTrackFace && trackKeyframes.length > 0) {
      const rel = Math.max(0, currentTime - startSec);
      const center = interpolatedCenterNorm(rel, trackKeyframes);
      return Math.min(100 - 31.64, Math.max(0, center * 100 - 31.64 / 2));
    }
    return ((100 - 31.64) / 2) * (1 + cropXOffset);
  });
  let startPct = $derived(Math.min(100, Math.max(0, (startSec / safeDuration) * 100)));
  let widthPct = $derived(
    Math.min(100 - startPct, Math.max(2, (clipLength / safeDuration) * 100)),
  );
  let playheadPct = $derived(Math.min(100, Math.max(0, (currentTime / safeDuration) * 100)));

  $effect(() => {
    void videoPath;
    currentTime = 0;
  });

  function seekTo(sec: number) {
    const clamped = Math.max(0, Math.min(sec, safeDuration));
    currentTime = clamped;
    if (videoEl) {
      videoEl.currentTime = clamped;
    }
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
    const nextStart = Math.round(currentTime * 10) / 10;
    const nextEnd = Math.max(nextStart + 5, endSec);
    onRangeChange(nextStart, Math.min(nextEnd, safeDuration));
  }

  function setEndHere() {
    const nextEnd = Math.round(currentTime * 10) / 10;
    if (nextEnd > startSec + 3) {
      onRangeChange(startSec, nextEnd);
    }
  }

  function handleTimelineClick(e: MouseEvent) {
    const el = e.currentTarget as HTMLButtonElement;
    const rect = el.getBoundingClientRect();
    const ratio = Math.min(1, Math.max(0, (e.clientX - rect.left) / rect.width));
    seekTo(ratio * safeDuration);
  }
</script>

<div class="preview-shell">
  <div class="stage">
    {#if videoSrc}
      <video
        bind:this={videoEl}
        src={videoSrc}
        controls
        width="1280"
        height="720"
        class="video-el"
        ontimeupdate={() => {
          if (videoEl) currentTime = videoEl.currentTime;
        }}
      >
        <track kind="captions" />
      </video>

      {#if cropMode === 'crop' || autoTrackFace}
        <div
          class="crop-frame"
          style={`left: ${cropBoxLeftPct.toFixed(2)}%; width: 31.64%;`}
          aria-label="9:16 vertical crop frame"
        >
          <span class="crop-tag mono">{autoTrackFace ? '9:16 AUTO-TRACK' : '9:16 CROP'}</span>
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
        {i18n.t.studio.clipDuration}: <strong>{clipLength.toFixed(1)}s</strong>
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
      <span
        class="timeline-range"
        style={`left: ${startPct.toFixed(2)}%; width: ${widthPct.toFixed(2)}%;`}
      ></span>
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
        <label class="studio-check">
          <input type="checkbox" bind:checked={showSafeZone} />
          <span>{i18n.t.studio.safeZoneToggle}</span>
        </label>
      </div>
    </div>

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
            oninput={(e) => onCropChange(cropMode, parseFloat(e.currentTarget.value))}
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
          <span class="track-hint">{i18n.t.studio.autoTrackHint}</span>
        </div>
        {#if autoTrackFace && onAnalyzeTrack}
          <div class="track-right">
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

  .crop-frame {
    position: absolute;
    top: 0;
    bottom: 0;
    border: 2px solid var(--accent);
    box-shadow: 0 0 0 9999px rgba(8, 10, 14, 0.62);
    pointer-events: none;
  }

  .crop-tag {
    position: absolute;
    top: 8px;
    left: 8px;
    background: var(--accent);
    color: var(--accent-ink);
    font-size: 10px;
    font-weight: 700;
    padding: 2px 6px;
    border-radius: 4px;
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
