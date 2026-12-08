<script lang="ts">
import { onDestroy } from 'svelte';
  import { formatDuration, mediaUrlFromPath } from '../api';
  import { i18n } from '../i18n/index.svelte';
  import type { ClipResult } from '../types';
  import Icon from './Icon.svelte';

  interface Props {
    platformLabel: string;
    caption: string;
    renderedClip?: ClipResult | null;
    thumbPath: string | null;
    durationSec: number;
    karaokeEnabled: boolean;
    subtitleStyle: string;
    autoTrackEnabled: boolean;
    sampleSubtitleLine?: string;
    hookBannerText?: string;
    embedded?: boolean;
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
    thumbPath,
    durationSec,
    karaokeEnabled,
    subtitleStyle,
    autoTrackEnabled,
    sampleSubtitleLine = '',
    hookBannerText = '',
    embedded = false,
    isActive = true,
    lazyPreload = false,
    onPlay,
    onOpenFolder,
    onUseForPublish,
  }: Props = $props();

  let showOverlay = $state(true);
  let safeZonePreset = $state<'all' | 'shorts' | 'tiktok' | 'reels'>('all');
  let videoEl: HTMLVideoElement | null = $state(null);
  let pendingPlay = false;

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
    void videoUrl;
    pendingPlay = false;
  });

  $effect(() => {
    if (!isActive) {
      pendingPlay = false;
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
    videoEl.currentTime = 0;
    void videoEl.play().catch(() => {});
  }

  function handleLoadedMetadata() {
    if (pendingPlay && videoEl && isActive) {
      pendingPlay = false;
      videoEl.currentTime = 0;
      void videoEl.play().catch(() => {});
    }
  }

  let videoUrl = $derived(mediaUrlFromPath(renderedClip?.output_path ?? null));
  let thumbUrl = $derived(mediaUrlFromPath(thumbPath));
  let headline = $derived(caption.trim().split('\n')[0] || '');
  let previewWords = $derived.by(() => {
    const raw = sampleSubtitleLine.trim();
    if (raw) {
      return raw.split(/\s+/).slice(0, 4);
    }
    return i18n.locale === 'en'
      ? ['Main', 'hook', 'in', 'safe']
      : ['Hook', 'utama', 'zona', 'aman'];
  });
</script>

<section class={embedded ? 'vprev-embedded' : 'panel vprev-panel'}>
  {#if !embedded}
    <div class="vprev-head">
      <div class="vprev-title-row">
        <h2 class="section-title">{i18n.t.studio.verticalPreviewHeading}</h2>
        <span class="tag {videoUrl ? 'tag-accent' : 'tag-neutral'}">
          {videoUrl ? i18n.t.studio.previewRenderedBadge : i18n.t.studio.previewMockBadge}
        </span>
      </div>
      <div class="vprev-badges">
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
    </div>
  {/if}

  {#if embedded && !videoUrl}
    <div class="clip-empty-box">
      <Icon name="film" size={22} />
      <strong>{i18n.t.studio.clipPreviewEmptyTitle}</strong>
      <p>{i18n.t.studio.clipPreviewEmptyBody}</p>
    </div>
  {:else}
    <div class="vprev-layout">
      <div class="phone-frame {embedded ? 'embedded-frame' : ''}" aria-label={i18n.t.studio.verticalPreviewHeading}>
        {#if videoUrl}
          <video
            bind:this={videoEl}
            use:releaseOnDestroy
            src={isActive ? videoUrl : undefined}
            preload={lazyPreload ? 'none' : 'metadata'}
            poster={thumbUrl ?? undefined}
            controls
            playsinline
            width="180"
            height="320"
            class="phone-video"
            onloadedmetadata={handleLoadedMetadata}
            onplay={() => onPlay?.()}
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
          <span>{formatDuration(durationSec)}</span>
        </div>

        {#if !videoUrl && hookBannerText.trim()}
          <div class="phone-hook">{hookBannerText.trim().slice(0, 48)}</div>
        {/if}

        {#if !videoUrl && karaokeEnabled}
          <div
            class="phone-sub {subtitleStyle === 'amber' || subtitleStyle === 'box'
              ? 'amber'
              : subtitleStyle === 'classic'
                ? 'classic'
                : subtitleStyle === 'karaoke'
                  ? 'teal'
                  : 'cobalt'}"
          >
            {#each previewWords as w, idx}
              {#if idx === 1}
                <strong class="active-word">{w}</strong>
              {:else}
                <span>{w}</span>
              {/if}
            {/each}
          </div>
        {/if}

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
      <div class="note-item">
        <strong>
          {renderedClip ? `${renderedClip.width}x${renderedClip.height}` : '1080x1920'} (9:16)
        </strong>
        <span>
          {formatDuration(durationSec)} · BT.709 · -14 LUFS
          {#if renderedClip?.size_bytes}
            · {(renderedClip.size_bytes / 1048576).toFixed(1)} MB
          {/if}
        </span>
      </div>

      {#if videoUrl}
        <p class="vprev-hint">{i18n.t.studio.playRenderedHint}</p>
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

  {#if embedded && videoUrl}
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
  .vprev-panel,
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

  .vprev-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }

  .vprev-title-row {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .vprev-badges {
    display: inline-flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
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
    top: 42px;
    left: 12px;
    right: 26px;
    text-align: center;
    font-size: 10px;
    font-weight: 800;
    color: #f3f5f8;
    background: rgba(16, 19, 24, 0.88);
    border: 1px solid rgba(92, 164, 246, 0.55);
    padding: 4px 6px;
    border-radius: 6px;
    pointer-events: none;
  }

  .phone-sub {
    position: absolute;
    left: 10px;
    right: 28px;
    bottom: 82px;
    text-align: center;
    font-size: 11px;
    font-weight: 700;
    color: #f3f5f8;
    background: rgba(8, 10, 14, 0.78);
    padding: 4px 6px;
    border-radius: 5px;
    display: flex;
    justify-content: center;
    flex-wrap: wrap;
    gap: 4px;
    pointer-events: none;
  }

  .phone-sub.cobalt .active-word {
    color: #5ca4f6;
  }

  .phone-sub.teal .active-word {
    color: #2dd4bf;
  }

  .phone-sub.amber .active-word {
    color: #f5b841;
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
