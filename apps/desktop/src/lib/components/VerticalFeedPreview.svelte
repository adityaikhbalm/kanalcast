<script lang="ts">
  import { formatDuration, mediaUrlFromPath } from '../api';
  import { i18n } from '../i18n/index.svelte';
  import Icon from './Icon.svelte';

  interface Props {
    platformLabel: string;
    caption: string;
    thumbPath: string | null;
    durationSec: number;
    karaokeEnabled: boolean;
    subtitleStyle: string;
    autoTrackEnabled: boolean;
  }

  let {
    platformLabel,
    caption,
    thumbPath,
    durationSec,
    karaokeEnabled,
    subtitleStyle,
    autoTrackEnabled,
  }: Props = $props();

  let thumbUrl = $derived(mediaUrlFromPath(thumbPath));
  let headline = $derived(caption.trim().split('\n')[0] || '');
</script>

<section class="panel vprev-panel">
  <div class="vprev-head">
    <h2 class="section-title">{i18n.t.studio.verticalPreviewHeading}</h2>
    <div class="vprev-badges">
      <span class="tag tag-neutral">{platformLabel}</span>
      {#if autoTrackEnabled}
        <span class="tag tag-accent">Auto-Track</span>
      {/if}
    </div>
  </div>

  <div class="vprev-layout">
    <div class="phone-frame" aria-label={i18n.t.studio.verticalPreviewHeading}>
      {#if thumbUrl}
        <img src={thumbUrl} alt="Vertical preview" class="phone-img" width="180" height="320" />
      {:else}
        <div class="phone-empty">
          <Icon name="film" size={20} />
          <span class="mono">9:16</span>
        </div>
      {/if}

      <div class="phone-top mono">
        <span>{platformLabel}</span>
        <span>{formatDuration(durationSec)}</span>
      </div>

      {#if karaokeEnabled}
        <div class="phone-sub {subtitleStyle === 'amber' ? 'amber' : subtitleStyle === 'classic' ? 'classic' : 'teal'}">
          {#if i18n.locale === 'en'}
            <span>Main</span>
            <strong class="active-word">hook</strong>
            <span>in safe zone</span>
          {:else}
            <span>Hook</span>
            <strong class="active-word">utama</strong>
            <span>di zona aman</span>
          {/if}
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
    </div>

    <div class="vprev-notes">
      <div class="note-item">
        <strong>9:16 (1080x1920)</strong>
        <span>{formatDuration(durationSec)} · BT.709 · -14 LUFS</span>
      </div>
      <div class="note-item">
        <strong>{i18n.t.studio.safeZoneToggle}</strong>
        <span>{i18n.t.studio.burnSubtitles}</span>
      </div>
    </div>
  </div>
</section>

<style>
  .vprev-panel {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .vprev-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }

  .vprev-badges {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .vprev-layout {
    display: flex;
    align-items: center;
    gap: 16px;
    flex-wrap: wrap;
  }

  .phone-frame {
    position: relative;
    width: 166px;
    aspect-ratio: 9 / 16;
    border-radius: 16px;
    background: #0a0d14;
    border: 2px solid var(--border-strong);
    overflow: hidden;
    flex-shrink: 0;
  }

  .phone-img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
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
  }

  .phone-sub {
    position: absolute;
    left: 10px;
    right: 26px;
    bottom: 74px;
    text-align: center;
    font-size: 11px;
    font-weight: 700;
    color: #f3f5f8;
    background: rgba(8, 10, 14, 0.78);
    padding: 4px 6px;
    border-radius: 5px;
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
    bottom: 66px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .rail-dot {
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: rgba(243, 245, 248, 0.28);
    border: 1px solid rgba(243, 245, 248, 0.55);
  }

  .phone-bottom {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    padding: 16px 10px 10px;
    background: linear-gradient(transparent, rgba(8, 10, 14, 0.92));
  }

  .phone-caption {
    font-size: 10.5px;
    line-height: 1.3;
    color: #f3f5f8;
    display: -webkit-box;
    line-clamp: 2;
    -webkit-line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  .vprev-notes {
    flex: 1 1 180px;
    display: flex;
    flex-direction: column;
    gap: 10px;
    min-width: 0;
  }

  .note-item {
    display: flex;
    flex-direction: column;
    gap: 3px;
    padding: 10px 12px;
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    border: 1px solid var(--border);
    font-size: 12px;
    color: var(--text-secondary);
  }

  .note-item strong {
    color: var(--text);
    font-size: 12.5px;
  }
</style>
