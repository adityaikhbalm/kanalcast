<script lang="ts">
  import Icon from '../Icon.svelte';
  import { formatDuration } from '../../api';
  import { i18n } from '../../i18n/index.svelte';

  interface Props {
    open: boolean;
    title: string;
    thumbUrl: string | null;
    durationSec: number;
    onClose: () => void;
  }

  let { open, title, thumbUrl, durationSec, onClose }: Props = $props();

  let layoutMode = $state<'mobile' | 'desktop'>('mobile');
  let feedTheme = $state<'dark' | 'light'>('dark');
  let closeBtn = $state<HTMLButtonElement | null>(null);
  let cardEl = $state<HTMLDivElement | null>(null);
  let previouslyFocused: HTMLElement | null = null;

  let displayTitle = $derived(title.trim() || i18n.t.studio.ytTitlePlaceholder);
  let durText = $derived(formatDuration(durationSec || 612));

  function handleDialogKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      onClose();
      return;
    }
    if (e.key === 'Tab' && cardEl) {
      const focusables = Array.from(
        cardEl.querySelectorAll<HTMLElement>(
          'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])',
        ),
      );
      if (focusables.length === 0) return;
      const first = focusables[0];
      const last = focusables[focusables.length - 1];
      if (e.shiftKey && document.activeElement === first) {
        e.preventDefault();
        last.focus();
      } else if (!e.shiftKey && document.activeElement === last) {
        e.preventDefault();
        first.focus();
      }
    }
  }

  $effect(() => {
    if (open) {
      previouslyFocused = document.activeElement as HTMLElement | null;
      if (closeBtn) closeBtn.focus();
      return () => {
        previouslyFocused?.focus();
        previouslyFocused = null;
      };
    }
  });
</script>

<svelte:window
  onkeydown={(e) => {
    if (open && e.key === 'Escape') {
      e.preventDefault();
      onClose();
    }
  }}
/>

{#if open}
  <div
    class="yt-modal-backdrop"
    role="dialog"
    aria-modal="true"
    aria-label={i18n.t.studio.ytFeedModalTitle}
    tabindex="-1"
    onclick={(e) => {
      if (e.target === e.currentTarget) onClose();
    }}
    onkeydown={handleDialogKeydown}
  >
    <div bind:this={cardEl} class="yt-modal-card panel">
      <div class="yt-modal-head">
        <div>
          <h3 class="section-title">{i18n.t.studio.ytFeedModalTitle}</h3>
          <p class="yt-modal-sub">{i18n.t.studio.ytFeedTruncateNote}</p>
        </div>
        <button
          bind:this={closeBtn}
          type="button"
          class="btn btn-sm btn-ghost"
          onclick={onClose}
          aria-label={i18n.t.chrome.closeBtn}
        >
          <Icon name="close" size={15} />
        </button>
      </div>

      <div class="yt-controls">
        <div class="seg-group" role="group">
          <button
            type="button"
            class="seg-btn {layoutMode === 'mobile' ? 'active' : ''}"
            aria-pressed={layoutMode === 'mobile'}
            onclick={() => (layoutMode = 'mobile')}
          >
            {i18n.t.studio.ytFeedMobileBtn}
          </button>
          <button
            type="button"
            class="seg-btn {layoutMode === 'desktop' ? 'active' : ''}"
            aria-pressed={layoutMode === 'desktop'}
            onclick={() => (layoutMode = 'desktop')}
          >
            {i18n.t.studio.ytFeedDesktopBtn}
          </button>
        </div>

        <div class="seg-group" role="group">
          <button
            type="button"
            class="seg-btn {feedTheme === 'dark' ? 'active' : ''}"
            aria-pressed={feedTheme === 'dark'}
            onclick={() => (feedTheme = 'dark')}
          >
            {i18n.t.studio.ytFeedDarkBtn}
          </button>
          <button
            type="button"
            class="seg-btn {feedTheme === 'light' ? 'active' : ''}"
            aria-pressed={feedTheme === 'light'}
            onclick={() => (feedTheme = 'light')}
          >
            {i18n.t.studio.ytFeedLightBtn}
          </button>
        </div>
      </div>

      <div class="yt-stage {feedTheme} {layoutMode}">
        {#if layoutMode === 'mobile'}
          <div class="yt-mobile-shell">
            <div class="yt-thumb-box">
              {#if thumbUrl}
                <img src={thumbUrl} alt={i18n.t.studio.thumbPreviewAlt} class="yt-thumb-img" />
              {:else}
                <div class="yt-thumb-empty">
                  <Icon name="film" size={26} />
                  <span>{i18n.t.studio.thumb16x9Label}</span>
                </div>
              {/if}
              <span class="yt-dur mono">{durText}</span>
            </div>
            <div class="yt-meta-row">
              <span class="yt-avatar" aria-hidden="true">KC</span>
              <div class="yt-meta-copy">
                <div class="yt-title-clamp">{displayTitle}</div>
                <div class="yt-channel-line">
                  {i18n.t.studio.ytFeedChannelPlaceholder} · {i18n.t.studio.ytFeedMetaPlaceholder}
                </div>
              </div>
            </div>
          </div>
        {:else}
          <div class="yt-desktop-grid">
            <div class="yt-desktop-card active-card">
              <div class="yt-thumb-box rounded">
                {#if thumbUrl}
                  <img src={thumbUrl} alt={i18n.t.studio.thumbPreviewAlt} class="yt-thumb-img" />
                {:else}
                  <div class="yt-thumb-empty">
                    <Icon name="film" size={24} />
                    <span>16:9</span>
                  </div>
                {/if}
                <span class="yt-dur mono">{durText}</span>
              </div>
              <div class="yt-meta-row">
                <span class="yt-avatar" aria-hidden="true">KC</span>
                <div class="yt-meta-copy">
                  <div class="yt-title-clamp">{displayTitle}</div>
                  <div class="yt-channel-line">{i18n.t.studio.ytFeedChannelPlaceholder}</div>
                  <div class="yt-channel-line">{i18n.t.studio.ytFeedMetaPlaceholder}</div>
                </div>
              </div>
            </div>

            {#each [1, 2] as ghost}
              <div class="yt-desktop-card ghost-card" aria-hidden="true">
                <div class="yt-thumb-box rounded ghost-box">
                  <span class="yt-dur mono">{ghost === 1 ? '14:22' : '08:45'}</span>
                </div>
                <div class="yt-meta-row">
                  <span class="yt-avatar ghost-av"></span>
                  <div class="yt-meta-copy">
                    <div class="ghost-line lg"></div>
                    <div class="ghost-line sm"></div>
                  </div>
                </div>
              </div>
            {/each}
          </div>
        {/if}
      </div>
    </div>
  </div>
{/if}

<style>
  .yt-modal-backdrop {
    position: fixed;
    inset: 0;
    z-index: 90;
    background: rgba(6, 9, 14, 0.72);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 20px;
  }

  .yt-modal-card {
    width: min(820px, 100%);
    max-height: 90vh;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .yt-modal-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
  }

  .yt-modal-sub {
    margin: 4px 0 0 0;
    font-size: 12.5px;
    color: var(--text-muted);
  }

  .yt-controls {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    gap: 10px;
  }

  .seg-group {
    display: inline-flex;
    padding: 3px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border);
    background: var(--bg-surface);
    gap: 3px;
  }

  .seg-btn {
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-secondary);
    padding: 5px 11px;
    font-size: 12px;
    font-weight: 600;
  }

  .seg-btn.active {
    background: var(--accent);
    color: var(--accent-ink);
  }

  .yt-stage {
    border-radius: var(--radius-md);
    padding: 18px;
    border: 1px solid var(--border);
  }

  .yt-stage.dark {
    background: #0f0f0f;
    color: #f1f1f1;
  }

  .yt-stage.light {
    background: #ffffff;
    color: #0f0f0f;
  }

  .yt-mobile-shell {
    width: min(360px, 100%);
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .yt-desktop-grid {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 14px;
  }

  .yt-desktop-card {
    display: flex;
    flex-direction: column;
    gap: 9px;
  }

  .yt-thumb-box {
    position: relative;
    aspect-ratio: 16 / 9;
    background: #1f242e;
    overflow: hidden;
  }

  .yt-thumb-box.rounded {
    border-radius: 10px;
  }

  .yt-thumb-img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .yt-thumb-empty {
    width: 100%;
    height: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 6px;
    color: #9ba3b4;
    font-size: 12px;
  }

  .yt-dur {
    position: absolute;
    right: 6px;
    bottom: 6px;
    padding: 2px 5px;
    border-radius: 4px;
    background: rgba(0, 0, 0, 0.82);
    color: #fff;
    font-size: 11px;
    font-weight: 700;
  }

  .yt-meta-row {
    display: flex;
    align-items: flex-start;
    gap: 10px;
  }

  .yt-avatar {
    width: 34px;
    height: 34px;
    border-radius: 999px;
    background: #2563eb;
    color: #fff;
    font-size: 11px;
    font-weight: 700;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .yt-meta-copy {
    flex: 1 1 auto;
    min-width: 0;
  }

  .yt-title-clamp {
    font-size: 14px;
    font-weight: 600;
    line-height: 1.35;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    word-break: break-word;
  }

  .yt-channel-line {
    margin-top: 3px;
    font-size: 12px;
    opacity: 0.7;
  }

  .ghost-card {
    opacity: 0.45;
  }

  .ghost-box {
    background: rgba(128, 138, 155, 0.25);
  }

  .ghost-av {
    background: rgba(128, 138, 155, 0.35);
  }

  .ghost-line {
    height: 10px;
    border-radius: 4px;
    background: rgba(128, 138, 155, 0.32);
    margin-bottom: 6px;
  }

  .ghost-line.lg {
    width: 90%;
  }

  .ghost-line.sm {
    width: 60%;
  }

  @media (max-width: 720px) {
    .yt-desktop-grid {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
