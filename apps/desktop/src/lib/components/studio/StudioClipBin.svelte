<script lang="ts">
  import { i18n } from '../../i18n/index.svelte';
  import type { StudioSession } from '../../studio/studioSession.svelte';
  import Icon from '../Icon.svelte';

  interface Props {
    studio: StudioSession;
  }

  let { studio }: Props = $props();
</script>

<div class="clip-bin">
  <div class="presets-head">
    <span class="field-label presets-label">
      {i18n.t.studio.clipBinHeading} ({studio.clips.renderedClips.length})
    </span>
    {#if studio.clips.renderedClip}
      <button
        type="button"
        class="btn btn-sm"
        onclick={() =>
          studio.clips.renderedClip &&
          void studio.openRenderedFolder(studio.clips.renderedClip.output_path)}
      >
        <Icon name="folder" size={13} />
        <span>{i18n.t.studio.openExportFolderBtn}</span>
      </button>
    {/if}
  </div>

  {#if studio.clips.renderedClips.length > 0}
    <div class="bin-list">
      {#each studio.clips.renderedClips as clip (clip.output_path)}
        {@const isActive = studio.clips.renderedClip?.output_path === clip.output_path}
        {@const shortName = clip.output_path.split(/[\\/]/).pop() ?? clip.output_path}
        {@const overrides = studio.composer.publishMediaOverrides}
        {@const isAssignedShort =
          overrides.youtube_shorts === clip.output_path ||
          overrides.instagram === clip.output_path ||
          overrides.tiktok === clip.output_path ||
          overrides.facebook === clip.output_path}
        <div class="bin-card {isActive ? 'active' : ''}">
          <button
            type="button"
            class="bin-main"
            onclick={() => void studio.openRenderedClipInPreview(clip)}
          >
            <div class="bin-name-row">
              <Icon name="play" size={12} />
              <span class="bin-name mono">{shortName}</span>
            </div>
            <div class="bin-meta mono">
              <span>{clip.width}x{clip.height} · {clip.duration_sec.toFixed(1)}s</span>
              {#if clip.face_tracked}
                <span class="tag tag-accent">{i18n.t.studio.badgeAutoTrack}</span>
              {/if}
              {#if clip.karaoke_burned}
                <span class="tag tag-neutral">{i18n.t.studio.badgeKaraoke}</span>
              {/if}
            </div>
          </button>
          <button
            type="button"
            class="btn btn-sm {isAssignedShort ? 'btn-primary' : ''}"
            onclick={() => studio.useClipForShortPlatforms(clip)}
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

<style>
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

  .deck-empty-hint {
    margin: 0;
    font-size: 12.5px;
    color: var(--text-muted);
    line-height: 1.5;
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
</style>
