<script lang="ts">
  import { formatDuration } from '../api';
  import { i18n } from '../i18n/index.svelte';
  import { parseSrtBlocks, serializeSrt, type SrtCueItem } from '../srt';
  import Icon from './Icon.svelte';

  interface Props {
    srtContent: string;
    clipStart: number;
    clipEnd: number;
    wordCount?: number;
    onSave: (nextSrt: string) => Promise<void>;
    onClose: () => void;
  }

  let { srtContent, clipStart, clipEnd, wordCount = 0, onSave, onClose }: Props = $props();

  const CUES_PER_PAGE = 60;
  let cues = $state.raw<SrtCueItem[]>([]);
  let filterInClip = $state(true);
  let findText = $state('');
  let replaceText = $state('');
  let saving = $state(false);
  let page = $state(0);
  // O(1) per-keystroke edits map so typing never clones or re-filters thousands of cues.
  const editedByIndex = new Map<number, string>();
  let editVersion = $state(0);

  $effect(() => {
    cues = parseSrtBlocks(srtContent);
    editedByIndex.clear();
    page = 0;
    editVersion += 1;
  });

  let visibleCues = $derived.by(() => {
    if (!filterInClip) return cues;
    const filtered = cues.filter((c) => c.endSec > clipStart && c.startSec < clipEnd);
    return filtered.length > 0 ? filtered : cues;
  });

  let totalPages = $derived(Math.max(1, Math.ceil(visibleCues.length / CUES_PER_PAGE)));
  let clampedPage = $derived(Math.min(page, totalPages - 1));
  let pagedCues = $derived.by(() => {
    const start = clampedPage * CUES_PER_PAGE;
    return visibleCues.slice(start, start + CUES_PER_PAGE);
  });

  function currentCueText(cue: SrtCueItem): string {
    void editVersion;
    return editedByIndex.get(cue.index) ?? cue.text;
  }

  function replaceAllText() {
    const needle = findText.trim();
    if (!needle) return;
    const escaped = needle.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    const re = new RegExp(escaped, 'gi');
    cues = cues.map((c) => {
      const base = editedByIndex.get(c.index) ?? c.text;
      return { ...c, text: base.replace(re, replaceText) };
    });
    editedByIndex.clear();
    editVersion += 1;
  }

  async function handleSave() {
    saving = true;
    try {
      await onSave(serializeSrt(cues, editedByIndex));
    } finally {
      saving = false;
    }
  }
</script>

<div class="sub-editor" role="region" aria-label={i18n.t.studio.subtitleEditorTitle}>
  <div class="sub-ed-head">
    <div class="sub-ed-title-wrap">
      <strong class="sub-ed-title">{i18n.t.studio.subtitleEditorTitle}</strong>
      <span class="tag tag-neutral mono">{cues.length} cue</span>
      {#if wordCount > 0}
        <span class="tag tag-accent mono">{i18n.t.studio.wordSyncBadge} ({wordCount})</span>
      {/if}
    </div>
    <button type="button" class="btn btn-sm btn-ghost" onclick={onClose} aria-label={i18n.t.chrome.dismissNotice}>
      <Icon name="close" size={14} />
    </button>
  </div>

  {#if cues.length === 0}
    <p class="sub-empty">{i18n.t.studio.subtitleEditorEmpty}</p>
  {:else}
    <div class="sub-toolbar">
      <label class="studio-check">
        <input type="checkbox" bind:checked={filterInClip} />
        <span>
          {i18n.t.studio.subtitleEditorFilterClip}
          (<span class="mono">{formatDuration(clipStart)}-{formatDuration(clipEnd)}</span>)
        </span>
      </label>

      <div class="replace-row">
        <input
          class="input sub-find-input"
          placeholder={i18n.t.studio.subtitleEditorFindPlaceholder}
          bind:value={findText}
        />
        <input
          class="input sub-find-input"
          placeholder={i18n.t.studio.subtitleEditorReplacePlaceholder}
          bind:value={replaceText}
        />
        <button
          type="button"
          class="btn btn-sm"
          disabled={!findText.trim()}
          onclick={replaceAllText}
        >
          {i18n.t.studio.subtitleEditorReplaceAllBtn}
        </button>
      </div>
    </div>

    <div class="cue-list">
      {#each pagedCues as cue (cue.index)}
        <div class="cue-row">
          <span class="mono cue-ts">
            {formatDuration(cue.startSec)} - {formatDuration(cue.endSec)}
          </span>
          <input
            class="input cue-input"
            value={currentCueText(cue)}
            aria-label={`Subtitle ${cue.index}`}
            oninput={(e) => {
              const val = (e.currentTarget as HTMLInputElement).value;
              editedByIndex.set(cue.index, val);
            }}
          />
        </div>
      {/each}
    </div>

    <div class="sub-ed-foot">
      {#if totalPages > 1}
        <div class="cue-pager">
          <button
            type="button"
            class="btn btn-sm btn-ghost"
            disabled={clampedPage <= 0}
            onclick={() => (page = Math.max(0, clampedPage - 1))}
          >
            {i18n.t.chrome.prevPageBtn}
          </button>
          <span class="mono cue-page-label">{clampedPage + 1} / {totalPages}</span>
          <button
            type="button"
            class="btn btn-sm btn-ghost"
            disabled={clampedPage >= totalPages - 1}
            onclick={() => (page = Math.min(totalPages - 1, clampedPage + 1))}
          >
            {i18n.t.chrome.nextPageBtn}
          </button>
        </div>
      {/if}
      <button type="button" class="btn btn-primary btn-sm" disabled={saving} onclick={handleSave}>
        <Icon name="check" size={14} />
        <span>{i18n.t.studio.subtitleEditorSaveBtn}</span>
      </button>
    </div>
  {/if}
</div>

<style>
  .sub-editor {
    padding: 13px 14px;
    border: 1px solid var(--accent-border);
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .sub-ed-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .sub-ed-title-wrap {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 7px;
  }

  .sub-ed-title {
    font-size: 13px;
    font-weight: 700;
  }

  .sub-empty {
    margin: 0;
    font-size: 12.5px;
    color: var(--text-muted);
  }

  .sub-toolbar {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .replace-row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr) auto;
    gap: 6px;
    align-items: center;
  }

  .sub-find-input {
    min-height: 34px;
    padding: 6px 10px;
    font-size: 12.5px;
  }

  .cue-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
    max-height: 230px;
    overflow-y: auto;
    padding-right: 4px;
  }

  .cue-row {
    display: grid;
    grid-template-columns: 94px minmax(0, 1fr);
    gap: 8px;
    align-items: center;
  }

  .cue-ts {
    font-size: 11px;
    color: var(--accent);
    white-space: nowrap;
  }

  .cue-input {
    min-height: 34px;
    padding: 6px 10px;
    font-size: 12.5px;
  }

  .sub-ed-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
  }

  .cue-pager {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .cue-page-label {
    font-size: 11.5px;
    color: var(--text-muted);
  }

  @media (max-width: 640px) {
    .replace-row,
    .cue-row {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
