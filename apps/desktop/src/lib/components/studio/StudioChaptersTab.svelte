<script lang="ts">
  import Icon from '../Icon.svelte';
  import { formatDuration } from '../../api';
  import { i18n } from '../../i18n/index.svelte';
  import type { ChapterMarker, ProjectImport } from '../../types';

  interface Props {
    project: ProjectImport | null;
    detectingChaptersBusy: boolean;
    busyMessage: string | null;
    onDetectChapters: () => Promise<void> | void;
    onSyncChaptersToDescription: (chapters: ChapterMarker[]) => void;
    onSeekChapter: (startSec: number) => void;
  }

  let {
    project,
    detectingChaptersBusy,
    busyMessage,
    onDetectChapters,
    onSyncChaptersToDescription,
    onSeekChapter,
  }: Props = $props();
</script>

<div class="chapters-deck">
  <div class="presets-head">
    <span class="field-label presets-label">
      {i18n.t.studio.chaptersHeading} ({project?.chapters.length ?? 0} {i18n.t.studio.chaptersUnit})
    </span>
    <div class="head-btn-row">
      <button
        type="button"
        class="btn btn-sm"
        disabled={!project || detectingChaptersBusy || Boolean(busyMessage)}
        onclick={() => void onDetectChapters()}
      >
        <Icon name="list" size={13} />
        <span>
          {detectingChaptersBusy
            ? i18n.t.studio.detectingChaptersBtn
            : i18n.t.studio.detectChaptersBtn}
        </span>
      </button>
      {#if project && project.chapters.length > 0}
        <button
          type="button"
          class="btn btn-sm"
          onclick={() => project && onSyncChaptersToDescription(project.chapters)}
        >
          <span>{i18n.t.studio.syncChaptersToDescBtn}</span>
        </button>
      {/if}
    </div>
  </div>

  {#if project && project.chapters.length > 0}
    <p class="deck-empty-hint">{i18n.t.studio.chaptersClickHint}</p>
    <div class="chapter-list">
      {#each project.chapters as ch}
        <button
          type="button"
          class="chapter-row"
          onclick={() => onSeekChapter(ch.start_sec)}
        >
          <span class="mono chap-time">{formatDuration(ch.start_sec)}</span>
          <span class="chap-title">{ch.title}</span>
        </button>
      {/each}
    </div>
  {:else}
    <p class="deck-empty-hint">{i18n.t.studio.chaptersEmptyHint}</p>
  {/if}
</div>

<style>
  .chapters-deck {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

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

  .head-btn-row {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .deck-empty-hint {
    margin: 0;
    font-size: 12.5px;
    color: var(--text-muted);
    line-height: 1.5;
  }

  .chapter-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
    max-height: 280px;
    overflow: auto;
  }

  .chapter-row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 12px;
    font-size: 13px;
    padding: 8px 10px;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: var(--bg-inset);
    color: var(--text);
    text-align: left;
    transition: border-color 140ms ease, background-color 140ms ease;
  }

  .chapter-row:hover {
    border-color: var(--accent-border);
    background: var(--bg-elevated);
  }

  .chap-time {
    color: var(--accent);
    min-width: 48px;
    font-weight: 600;
  }

  .chap-title {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
</style>
