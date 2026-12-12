<script lang="ts">
  import { onDestroy } from 'svelte';
  import { formatDuration, mediaUrlFromPath } from '../api';
  import { i18n } from '../i18n/index.svelte';
  import { releaseOnDestroy, releaseVideoEl } from '../media';
  import { parseSrtBlocks } from '../srt';
  import type { ClipResult, MontageSegment } from '../types';
  import Icon from './Icon.svelte';

  interface Props {
    platformLabel: string;
    caption: string;
    renderedClip?: ClipResult | null;
    sourceVideoPath?: string | null;
    clipStart?: number;
    clipEnd?: number;
    montageSegments?: MontageSegment[];
    clipCropMode?: string;
    clipPanX?: number;
    thumbPath: string | null;
    durationSec: number;
    burnSubtitles?: boolean;
    karaokeEnabled: boolean;
    subtitleStyle: string;
    subtitleFont?: string;
    subtitlePosition?: string;
    subtitleFontSize?: number;
    subtitleMaxWords?: number;
    autoTrackEnabled: boolean;
    sampleSubtitleLine?: string;
    hookBannerText?: string;
    hookBannerSec?: number;
    outroCtaText?: string;
    srtSubtitles?: string;
    renderDirty?: boolean;
    isActive?: boolean;
    lazyPreload?: boolean;
    onPlay?: () => void;
    onOpenFolder?: (path: string) => void;
    onUseForPublish?: () => void;
  }

  let {
    platformLabel,
    caption,
    renderedClip = null,
    sourceVideoPath = null,
    clipStart = 0,
    clipEnd = 0,
    montageSegments = [],
    clipCropMode = 'center_crop',
    clipPanX = 0,
    thumbPath,
    durationSec,
    burnSubtitles = true,
    karaokeEnabled,
    subtitleStyle,
    subtitleFont = 'Segoe UI',
    subtitlePosition = 'bottom_safe',
    subtitleFontSize = 60,
    subtitleMaxWords = 4,
    autoTrackEnabled,
    sampleSubtitleLine = '',
    hookBannerText = '',
    hookBannerSec = 3.2,
    outroCtaText = '',
    srtSubtitles = '',
    renderDirty = false,
    isActive = true,
    lazyPreload = false,
    onPlay,
    onOpenFolder,
    onUseForPublish,
  }: Props = $props();

  let showOverlay = $state(true);
  let safeZonePreset = $state<'all' | 'shorts' | 'tiktok' | 'reels'>('all');
  let previewMode = $state<'live' | 'rendered'>('live');
  let videoEl: HTMLVideoElement | null = $state(null);
  let pendingPlay = false;
  let isPlaying = $state(false);
  let activeRangeIdx = $state(0);
  let liveAbsSec = $state(0);
  let lastRenderedUrl: string | null = null;
  let lastDirty = false;

  const SAFE_ZONE_BOUNDS: Record<
    'all' | 'shorts' | 'tiktok' | 'reels',
    { top: number; bottom: number; right: number }
  > = {
    all: { top: 14, bottom: 26, right: 16 },
    shorts: { top: 12, bottom: 24, right: 15 },
    tiktok: { top: 13, bottom: 26, right: 16 },
    reels: { top: 14, bottom: 23, right: 14 },
  };
  let activeSafeBounds = $derived(SAFE_ZONE_BOUNDS[safeZonePreset]);

  function releaseVideoDecoder() {
    releaseVideoEl(videoEl);
  }

  let renderedVideoUrl = $derived(mediaUrlFromPath(renderedClip?.output_path ?? null));
  let sourceVideoUrl = $derived(mediaUrlFromPath(sourceVideoPath ?? null));
  let isLiveMode = $derived(previewMode === 'live' || !renderedVideoUrl);
  let videoUrl = $derived(previewMode === 'rendered' && renderedVideoUrl ? renderedVideoUrl : sourceVideoUrl);
  let thumbUrl = $derived(mediaUrlFromPath(thumbPath));
  let headline = $derived(caption.trim().split('\n')[0] || '');

  let activeRanges = $derived.by(() => {
    if (montageSegments.length >= 2) {
      const valid = montageSegments
        .filter((s) => Number.isFinite(s.start_sec) && Number.isFinite(s.end_sec) && s.end_sec > s.start_sec)
        .map((s) => ({ start: Math.max(0, s.start_sec), end: s.end_sec }));
      if (valid.length >= 2) return valid;
    }
    const s = Math.max(0, clipStart);
    const e = clipEnd > s ? clipEnd : s + Math.max(1, durationSec);
    return [{ start: s, end: e }];
  });
  let firstRangeStart = $derived(activeRanges[0]?.start ?? 0);
  let liveTotalDur = $derived(
    Math.max(
      1,
      activeRanges.reduce((acc, r) => acc + Math.max(0, r.end - r.start), 0),
    ),
  );
  let displayDurationSec = $derived(isLiveMode ? liveTotalDur : durationSec);

  $effect(() => {
    const curUrl = renderedVideoUrl;
    if (curUrl !== lastRenderedUrl) {
      lastRenderedUrl = curUrl;
      previewMode = curUrl && !renderDirty ? 'rendered' : 'live';
    }
  });

  $effect(() => {
    if (renderDirty && !lastDirty && sourceVideoUrl) {
      previewMode = 'live';
    }
    lastDirty = renderDirty;
  });

  $effect(() => {
    void videoUrl;
    pendingPlay = false;
    isPlaying = false;
    activeRangeIdx = 0;
    liveAbsSec = isLiveMode ? firstRangeStart : 0;
  });

  $effect(() => {
    const start = firstRangeStart;
    void activeRanges;
    if (!isLiveMode) return;
    activeRangeIdx = 0;
    liveAbsSec = start;
    if (videoEl && videoEl.readyState >= 1 && videoEl.paused) {
      videoEl.currentTime = start;
    }
  });

  $effect(() => {
    if (!isActive) {
      pendingPlay = false;
      isPlaying = false;
      releaseVideoDecoder();
    }
  });

  onDestroy(() => {
    pendingPlay = false;
    releaseVideoDecoder();
  });

  export function pause() {
    pendingPlay = false;
    if (videoEl && !videoEl.paused) {
      videoEl.pause();
    }
  }

  export function togglePlay() {
    if (!videoEl) return;
    if (videoEl.paused) {
      if (isLiveMode) {
        const cur = activeRanges[activeRangeIdx] ?? activeRanges[0];
        if (cur && (videoEl.currentTime < cur.start - 0.15 || videoEl.currentTime >= cur.end - 0.05)) {
          activeRangeIdx = 0;
          videoEl.currentTime = firstRangeStart;
          liveAbsSec = firstRangeStart;
        }
      }
      void videoEl.play().catch(() => {});
    } else {
      videoEl.pause();
    }
  }

  export function play() {
    if (!videoEl) {
      pendingPlay = true;
      return;
    }
    if (videoEl.readyState < 1) {
      pendingPlay = true;
      videoEl.load();
      return;
    }
    pendingPlay = false;
    activeRangeIdx = 0;
    videoEl.currentTime = isLiveMode ? firstRangeStart : 0;
    liveAbsSec = isLiveMode ? firstRangeStart : 0;
    void videoEl.play().catch(() => {});
  }

  function handleLoadedMetadata() {
    if (isLiveMode && videoEl && !pendingPlay && firstRangeStart > 0) {
      videoEl.currentTime = firstRangeStart;
      liveAbsSec = firstRangeStart;
    }
    if (pendingPlay && videoEl && isActive) {
      pendingPlay = false;
      activeRangeIdx = 0;
      videoEl.currentTime = isLiveMode ? firstRangeStart : 0;
      liveAbsSec = isLiveMode ? firstRangeStart : 0;
      void videoEl.play().catch(() => {});
    }
  }

  function handleVideoPlay() {
    if (isLiveMode && videoEl) {
      const cur = activeRanges[activeRangeIdx] ?? activeRanges[0];
      if (cur && (videoEl.currentTime < cur.start - 0.15 || videoEl.currentTime >= cur.end - 0.05)) {
        activeRangeIdx = 0;
        videoEl.currentTime = firstRangeStart;
        liveAbsSec = firstRangeStart;
      }
    }
    isPlaying = true;
    onPlay?.();
  }

  function handleTimeUpdate() {
    if (!videoEl) return;
    liveAbsSec = videoEl.currentTime;
    if (!isLiveMode) return;
    const cur = activeRanges[activeRangeIdx] ?? activeRanges[0];
    if (!cur) return;
    if (videoEl.currentTime >= cur.end - 0.04) {
      if (activeRangeIdx + 1 < activeRanges.length) {
        activeRangeIdx += 1;
        const nextRange = activeRanges[activeRangeIdx];
        videoEl.currentTime = nextRange.start;
        liveAbsSec = nextRange.start;
      } else {
        videoEl.pause();
        activeRangeIdx = 0;
        videoEl.currentTime = firstRangeStart;
        liveAbsSec = firstRangeStart;
        isPlaying = false;
      }
    }
  }

  let parsedCues = $derived.by(() => (srtSubtitles.trim() ? parseSrtBlocks(srtSubtitles) : []));
  let liveRelSec = $derived.by(() => {
    let prior = 0;
    for (let i = 0; i < activeRangeIdx && i < activeRanges.length; i += 1) {
      prior += Math.max(0, activeRanges[i].end - activeRanges[i].start);
    }
    const cur = activeRanges[activeRangeIdx] ?? activeRanges[0];
    if (!cur) return prior;
    return prior + Math.max(0, Math.min(cur.end - cur.start, liveAbsSec - cur.start));
  });

  let activeLiveCue = $derived.by(() => {
    if (parsedCues.length === 0) return null;
    const cur = activeRanges[activeRangeIdx] ?? activeRanges[0];
    const rangeStart = cur?.start ?? firstRangeStart;
    const rangeEnd = cur?.end ?? rangeStart;
    const t = isPlaying ? liveAbsSec : Math.max(liveAbsSec, rangeStart);
    const exact = parsedCues.find((c) => t >= c.startSec && t <= c.endSec);
    if (exact) return exact;
    if (!isPlaying) {
      return (
        parsedCues.find((c) => c.endSec >= rangeStart && (rangeEnd <= rangeStart || c.startSec <= rangeEnd)) ??
        parsedCues[0]
      );
    }
    return null;
  });

  let previewWords = $derived.by(() => {
    const maxW = Math.max(1, Math.min(6, subtitleMaxWords));
    if (activeLiveCue) {
      const words = activeLiveCue.text.split(/\s+/).filter(Boolean);
      if (words.length <= maxW) return words;
      const cueSpan = Math.max(0.2, activeLiveCue.endSec - activeLiveCue.startSec);
      const frac = Math.min(0.999, Math.max(0, (liveAbsSec - activeLiveCue.startSec) / cueSpan));
      const chunkCount = Math.ceil(words.length / maxW);
      const chunkIdx = Math.min(chunkCount - 1, Math.floor(frac * chunkCount));
      return words.slice(chunkIdx * maxW, (chunkIdx + 1) * maxW);
    }
    const raw = sampleSubtitleLine.trim();
    if (raw) {
      return raw.split(/\s+/).slice(0, maxW);
    }
    return i18n.t.studio.previewSampleWords.slice(0, maxW);
  });

  let isClassicStyle = $derived(subtitleStyle === 'classic');
  let activeWordIdx = $derived.by(() => {
    if (!karaokeEnabled || isClassicStyle || previewWords.length === 0) return -1;
    if (activeLiveCue && isPlaying) {
      const span = Math.max(0.2, activeLiveCue.endSec - activeLiveCue.startSec);
      const frac = Math.min(0.999, Math.max(0, (liveAbsSec - activeLiveCue.startSec) / span));
      return Math.min(previewWords.length - 1, Math.floor(frac * previewWords.length));
    }
    return Math.min(1, previewWords.length - 1);
  });

  let showLiveHook = $derived(
    isLiveMode && Boolean(hookBannerText.trim()) && (!isPlaying || liveRelSec <= hookBannerSec),
  );
  let showLiveOutro = $derived(
    isLiveMode &&
      Boolean(outroCtaText.trim()) &&
      (!isPlaying || liveRelSec >= Math.max(0, liveTotalDur - 2.4)),
  );
  let showLiveSub = $derived(isLiveMode && burnSubtitles && previewWords.length > 0);
  let liveVideoStyle = $derived(
    !isLiveMode
      ? ''
      : clipCropMode === 'pad_blur'
        ? 'object-fit: contain; background: radial-gradient(circle at center, #1a2130 0%, #090c12 100%);'
        : `object-fit: cover; object-position: ${Math.round(50 + clipPanX * 35)}% 50%;`,
  );
  let subPosClass = $derived(
    subtitlePosition === 'middle'
      ? 'pos-middle'
      : subtitlePosition === 'upper_mid'
        ? 'pos-upper'
        : 'pos-bottom',
  );
  let outroPosClass = $derived(subtitlePosition === 'middle' ? 'outro-lower' : 'outro-center');
  let subStyleClass = $derived(
    subtitleStyle === 'box'
      ? 'box'
      : subtitleStyle === 'amber'
        ? 'amber'
        : subtitleStyle === 'classic'
          ? 'classic'
          : subtitleStyle === 'karaoke'
            ? 'teal'
            : 'cobalt',
  );
  let scaledSubPx = $derived(Math.max(8, Math.min(16, Math.round(subtitleFontSize * (196 / 1080)))));
</script>

<section class="vprev-embedded">
  {#if !videoUrl && !thumbUrl && !hookBannerText.trim() && !karaokeEnabled}
    <div class="clip-empty-box">
      <Icon name="film" size={22} />
      <strong>{i18n.t.studio.clipPreviewEmptyTitle}</strong>
      <p>{i18n.t.studio.clipPreviewEmptyBody}</p>
    </div>
  {:else}
    <div class="vprev-layout">
      <div class="phone-frame embedded-frame" aria-label={i18n.t.studio.verticalPreviewHeading}>
        {#if videoUrl}
          <video
            bind:this={videoEl}
            use:releaseOnDestroy
            src={isActive ? videoUrl : undefined}
            preload={lazyPreload ? 'none' : 'metadata'}
            poster={!isLiveMode ? (thumbUrl ?? undefined) : undefined}
            controls
            playsinline
            width="180"
            height="320"
            class="phone-video"
            style={liveVideoStyle}
            onloadedmetadata={handleLoadedMetadata}
            ontimeupdate={handleTimeUpdate}
            onplay={handleVideoPlay}
            onpause={() => (isPlaying = false)}
            onended={() => (isPlaying = false)}
          >
            <track kind="captions" />
          </video>
      {:else if thumbUrl}
        <img src={thumbUrl} alt={i18n.t.studio.verticalPreviewAlt} class="phone-img" width="180" height="320" />
      {:else}
        <div class="phone-empty">
          <Icon name="film" size={20} />
          <span class="mono">9:16</span>
        </div>
      {/if}

      {#if showLiveHook}
        <div class="phone-hook" style={`font-family: "${subtitleFont}", sans-serif;`}>
          {hookBannerText.trim().slice(0, 56)}
        </div>
      {/if}

      {#if showLiveOutro}
        <div class="phone-outro {outroPosClass}" style={`font-family: "${subtitleFont}", sans-serif;`}>
          {outroCtaText.trim().slice(0, 56)}
        </div>
      {/if}

      {#if showLiveSub}
        <div
          class="phone-sub {subPosClass} {subStyleClass}"
          style={`font-family: "${subtitleFont}", sans-serif; font-size: ${scaledSubPx}px;`}
        >
          {#each previewWords as w, idx}
            {#if idx === activeWordIdx}
              <strong class="active-word">{w}</strong>
            {:else}
              <span>{w}</span>
            {/if}
          {/each}
        </div>
      {/if}

      {#if showOverlay}
        <div
          class="sz-mask sz-top"
          style={`height: ${activeSafeBounds.top}%;`}
          aria-hidden="true"
        ></div>
        <div
          class="sz-mask sz-right"
          style={`width: ${activeSafeBounds.right}%; top: ${activeSafeBounds.top}%; bottom: ${activeSafeBounds.bottom}%;`}
          aria-hidden="true"
        ></div>
        <div
          class="sz-mask sz-bottom"
          style={`height: ${activeSafeBounds.bottom}%;`}
          aria-hidden="true"
        ></div>
        <div
          class="sz-safe-rect"
          style={`top: ${activeSafeBounds.top}%; bottom: ${activeSafeBounds.bottom}%; right: ${activeSafeBounds.right}%; left: 4%;`}
          aria-hidden="true"
        ></div>

        <div class="phone-top mono">
          <span>{platformLabel}</span>
          <span>{formatDuration(displayDurationSec)}</span>
        </div>

        <div class="phone-rail" aria-hidden="true">
          <span class="rail-dot"></span>
          <span class="rail-dot"></span>
          <span class="rail-dot"></span>
        </div>

        <div class="phone-bottom">
          <div class="phone-caption">{headline || i18n.t.studio.ytTitlePlaceholder}</div>
        </div>
      {/if}
    </div>

    <div class="vprev-notes">
      {#if renderedVideoUrl && sourceVideoUrl}
        <div class="sz-preset-row" role="group" aria-label={i18n.t.studio.verticalPreviewHeading}>
          <button
            type="button"
            class="sz-pill {previewMode === 'live' ? 'active' : ''}"
            aria-pressed={previewMode === 'live'}
            onclick={() => (previewMode = 'live')}
          >
            {i18n.t.studio.previewLiveTab}
          </button>
          <button
            type="button"
            class="sz-pill {previewMode === 'rendered' ? 'active' : ''}"
            aria-pressed={previewMode === 'rendered'}
            onclick={() => (previewMode = 'rendered')}
          >
            {i18n.t.studio.previewRenderedTab}
          </button>
        </div>
      {/if}

      <div class="note-item">
        <strong>
          {renderedClip ? `${renderedClip.width}x${renderedClip.height}` : '1080x1920'} (9:16)
        </strong>
        <span>
          {formatDuration(displayDurationSec)} · BT.709 · -14 LUFS
          {#if !isLiveMode && renderedClip?.size_bytes}
            · {(renderedClip.size_bytes / 1048576).toFixed(1)} MB
          {/if}
        </span>
      </div>

      {#if renderDirty}
        <div class="vprev-dirty-banner" role="status">
          <Icon name="alert" size={13} />
          <span>{i18n.t.studio.renderDirtyBanner}</span>
        </div>
      {/if}

      {#if videoUrl}
        <p class="vprev-hint">
          {isLiveMode ? i18n.t.studio.playLiveDraftHint : i18n.t.studio.playRenderedHint}
        </p>
      {/if}

      <div class="telemetry-chips">
        {#if renderedClip?.encoder_used}
          <span class="tag tag-neutral mono">{renderedClip.encoder_used}</span>
        {/if}
        {#if autoTrackEnabled || renderedClip?.face_tracked}
          <span class="tag tag-accent">Auto-Track</span>
        {/if}
        {#if renderedClip?.word_level_synced}
          <span class="tag tag-accent">{i18n.t.studio.wordSyncBadge}</span>
        {/if}
        {#if renderedClip && (renderedClip.silence_removed_sec ?? 0) > 0}
          <span class="tag tag-amber mono">-{renderedClip.silence_removed_sec?.toFixed(1)}{i18n.t.studio.deadAirRemovedSuffix}</span>
        {/if}
        {#if renderedClip?.voice_enhanced}
          <span class="tag tag-neutral">Voice DSP</span>
        {/if}
        {#if renderedClip?.bgm_mixed}
          <span class="tag tag-neutral">BGM Ducking</span>
        {/if}
      </div>
      </div>
    </div>
  {/if}

  {#if videoUrl}
    <div class="vprev-foot-controls">
      <label class="studio-check overlay-toggle">
        <input type="checkbox" bind:checked={showOverlay} />
        <span>{i18n.t.studio.safeZoneToggle}</span>
      </label>
      {#if showOverlay}
        <div class="sz-preset-row" role="group" aria-label={i18n.t.studio.safeZonePresetLabel}>
          <button
            type="button"
            class="sz-pill {safeZonePreset === 'all' ? 'active' : ''}"
            aria-pressed={safeZonePreset === 'all'}
            onclick={() => (safeZonePreset = 'all')}
          >
            {i18n.t.studio.safeZoneAll}
          </button>
          <button
            type="button"
            class="sz-pill {safeZonePreset === 'shorts' ? 'active' : ''}"
            aria-pressed={safeZonePreset === 'shorts'}
            onclick={() => (safeZonePreset = 'shorts')}
          >
            {i18n.t.studio.safeZoneShorts}
          </button>
          <button
            type="button"
            class="sz-pill {safeZonePreset === 'tiktok' ? 'active' : ''}"
            aria-pressed={safeZonePreset === 'tiktok'}
            onclick={() => (safeZonePreset = 'tiktok')}
          >
            {i18n.t.studio.safeZoneTiktok}
          </button>
          <button
            type="button"
            class="sz-pill {safeZonePreset === 'reels' ? 'active' : ''}"
            aria-pressed={safeZonePreset === 'reels'}
            onclick={() => (safeZonePreset = 'reels')}
          >
            {i18n.t.studio.safeZoneReels}
          </button>
        </div>
      {/if}
      {#if renderedClip && onUseForPublish}
        <button type="button" class="btn btn-primary btn-sm" onclick={onUseForPublish}>
          <Icon name="send" size={13} />
          <span>{i18n.t.studio.useClipForPublishBtn}</span>
        </button>
      {/if}
      {#if renderedClip && onOpenFolder}
        <button
          type="button"
          class="btn btn-sm"
          onclick={() => onOpenFolder(renderedClip.output_path)}
        >
          <Icon name="folder" size={13} />
          <span>{i18n.t.studio.openExportFolderBtn}</span>
        </button>
      {/if}
    </div>
  {/if}
</section>

<style>
  .vprev-embedded {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .clip-empty-box {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    text-align: center;
    gap: 8px;
    min-height: 224px;
    padding: 28px 18px;
    border-radius: var(--radius-lg);
    border: 1px dashed var(--border-strong);
    background: var(--bg-surface);
    color: var(--text-secondary);
  }

  .vprev-foot-controls {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }

  .clip-empty-box strong {
    color: var(--text);
    font-size: 14px;
  }

  .clip-empty-box p {
    margin: 0;
    max-width: 44ch;
    font-size: 12.5px;
    color: var(--text-muted);
    line-height: 1.45;
  }

  .phone-frame.embedded-frame {
    width: 220px;
  }

  .overlay-toggle {
    font-size: 12px;
  }

  .vprev-layout {
    display: flex;
    align-items: flex-start;
    gap: 16px;
    flex-wrap: wrap;
  }

  .phone-frame {
    position: relative;
    width: 196px;
    aspect-ratio: 9 / 16;
    border-radius: 16px;
    background: #0a0d14;
    border: 2px solid var(--border-strong);
    overflow: hidden;
    flex-shrink: 0;
  }

  .phone-video,
  .phone-img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
    background: #000000;
  }

  .phone-empty {
    width: 100%;
    height: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 6px;
    color: #9ba7bc;
    font-size: 12px;
  }

  .phone-top {
    position: absolute;
    top: 8px;
    left: 8px;
    right: 8px;
    display: flex;
    justify-content: space-between;
    font-size: 9.5px;
    color: #f3f5f8;
    background: rgba(8, 10, 14, 0.72);
    padding: 3px 6px;
    border-radius: 5px;
    pointer-events: none;
  }

  .sz-mask {
    position: absolute;
    background: rgba(239, 68, 68, 0.22);
    pointer-events: none;
  }

  .sz-top {
    top: 0;
    left: 0;
    right: 0;
  }

  .sz-bottom {
    bottom: 0;
    left: 0;
    right: 0;
  }

  .sz-right {
    right: 0;
  }

  .sz-safe-rect {
    position: absolute;
    border: 1px dashed rgba(52, 211, 153, 0.85);
    border-radius: 4px;
    pointer-events: none;
  }

  .sz-preset-row {
    display: inline-flex;
    flex-wrap: wrap;
    gap: 4px;
  }

  .sz-pill {
    border: 1px solid var(--border);
    background: var(--bg-surface);
    color: var(--text-secondary);
    border-radius: 999px;
    padding: 2px 8px;
    font-size: 11px;
    font-weight: 600;
  }

  .sz-pill.active {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--accent-ink);
  }

  .phone-hook {
    position: absolute;
    top: 12%;
    left: 12px;
    right: 26px;
    text-align: center;
    font-size: 9.5px;
    font-weight: 800;
    color: #f3f5f8;
    background: rgba(16, 19, 24, 0.88);
    border: 1px solid rgba(92, 164, 246, 0.55);
    padding: 4px 6px;
    border-radius: 6px;
    pointer-events: none;
    z-index: 2;
  }

  .phone-outro {
    position: absolute;
    left: 12px;
    right: 26px;
    text-align: center;
    font-size: 9.5px;
    font-weight: 800;
    color: #f5b841;
    background: rgba(16, 19, 24, 0.88);
    border: 1px solid rgba(245, 184, 65, 0.65);
    padding: 4px 6px;
    border-radius: 6px;
    pointer-events: none;
    z-index: 2;
  }

  .phone-outro.outro-center {
    top: 50%;
    transform: translateY(-50%);
  }

  .phone-outro.outro-lower {
    bottom: 13.5%;
  }

  .phone-sub {
    position: absolute;
    left: 10px;
    right: 26px;
    text-align: center;
    font-size: 11px;
    font-weight: 800;
    color: #f3f5f8;
    background: transparent;
    text-shadow:
      -1px -1px 0 #120e0c,
      1px -1px 0 #120e0c,
      -1px 1px 0 #120e0c,
      1px 1px 0 #120e0c,
      0 2px 4px rgba(0, 0, 0, 0.75);
    padding: 3px 5px;
    border-radius: 5px;
    display: flex;
    justify-content: center;
    flex-wrap: wrap;
    gap: 4px;
    pointer-events: none;
    z-index: 2;
  }

  .phone-sub.box {
    background: rgba(16, 19, 24, 0.9);
    text-shadow: none;
  }

  .phone-sub.pos-bottom {
    bottom: 21.9%;
  }

  .phone-sub.pos-middle {
    top: 50%;
    transform: translateY(-50%);
  }

  .phone-sub.pos-upper {
    bottom: 35.4%;
  }

  .phone-sub.cobalt .active-word {
    color: #5ca4f6;
  }

  .phone-sub.teal .active-word {
    color: #2dd4bf;
  }

  .phone-sub.amber .active-word,
  .phone-sub.box .active-word {
    color: #f5b841;
  }

  .phone-sub.classic .active-word {
    color: #f3f5f8;
  }

  .vprev-dirty-banner {
    display: flex;
    align-items: flex-start;
    gap: 6px;
    padding: 6px 8px;
    border-radius: var(--radius-sm);
    background: var(--amber-soft);
    border: 1px solid rgba(217, 119, 6, 0.35);
    color: var(--text-primary);
    font-size: 11px;
    line-height: 1.35;
  }

  .phone-rail {
    position: absolute;
    right: 7px;
    bottom: 74px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    pointer-events: none;
  }

  .rail-dot {
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: rgba(243, 245, 248, 0.4);
  }

  .phone-bottom {
    position: absolute;
    left: 8px;
    right: 28px;
    bottom: 38px;
    pointer-events: none;
  }

  .phone-caption {
    font-size: 10px;
    line-height: 1.3;
    color: #eef2f8;
    background: rgba(8, 10, 14, 0.68);
    padding: 4px 6px;
    border-radius: 5px;
    display: -webkit-box;
    line-clamp: 2;
    -webkit-line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  .vprev-notes {
    display: flex;
    flex-direction: column;
    gap: 10px;
    flex: 1 1 180px;
    min-width: 0;
  }

  .note-item {
    display: flex;
    flex-direction: column;
    gap: 2px;
    font-size: 12.5px;
  }

  .note-item strong {
    color: var(--text);
  }

  .note-item span {
    color: var(--text-muted);
    font-size: 12px;
  }

  .vprev-hint {
    margin: 0;
    font-size: 12px;
    color: var(--text-secondary);
    line-height: 1.45;
  }

  .telemetry-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
  }
</style>
