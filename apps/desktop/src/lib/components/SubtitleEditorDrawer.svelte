<script lang="ts">
  import { formatDuration } from '../api';
  import { i18n } from '../i18n/index.svelte';
  import Icon from './Icon.svelte';

  interface CueItem {
    index: number;
    startSec: number;
    endSec: number;
    startRaw: string;
    endRaw: string;
    text: string;
  }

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
  let cues = $state.raw<CueItem[]>([]);
  let filterInClip = $state(true);
  let findText = $state('');
  let replaceText = $state('');
  let saving = $state(false);
  let page = $state(0);
  // O(1) per-keystroke edits map so typing never clones or re-filters thousands of cues.
  const editedByIndex = new Map<number, string>();
  let editVersion = $state(0);

  function parseTimestampSec(raw: string): number {
    const clean = raw.trim().split(/\s+/)[0] ?? '';
    const [hms, msStr] = clean.includes(',') ? clean.split(',') : clean.split('.');
    if (!hms) return 0;
    const parts = hms.split(':').map((p) => Number(p) || 0);
    const ms = Number(msStr ?? 0) || 0;
    if (parts.length === 3) {
      return parts[0] * 3600 + parts[1] * 60 + parts[2] + ms / 1000;
    }
    if (parts.length === 2) {
      return parts[0] * 60 + parts[1] + ms / 1000;
    }
    return 0;
  }

  function parseSrtBlocks(raw: string): CueItem[] {
    const normalized = raw.replace(/\r\n/g, '\n').replace(/\r/g, '\n');
    const blocks = normalized.split(/\n{2,}/);
    const out: CueItem[] = [];
    for (const block of blocks) {
      const lines = block
        .split('\n')
        .map((l) => l.trim())
        .filter(Boolean);
      const tsIdx = lines.findIndex((l) => l.includes('-->'));
      if (tsIdx < 0) continue;
      const [startRaw, endRaw] = lines[tsIdx].split('-->').map((s) => s.trim());
      if (!startRaw || !endRaw) continue;
      const text = lines
        .slice(tsIdx + 1)
        .join(' ')
        .trim();
      if (!text) continue;
      out.push({
        index: out.length + 1,
        startSec: parseTimestampSec(startRaw),
        endSec: parseTimestampSec(endRaw),
        startRaw,
        endRaw,
        text,
      });
    }
    return out;
  }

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

  function currentCueText(cue: CueItem): string {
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

  function serializeSrt(items: CueItem[]): string {
    return items
      .map((c, idx) => {
        const text = (editedByIndex.get(c.index) ?? c.text).trim();
        return `${idx + 1}\n${c.startRaw} --> ${c.endRaw}\n${text}`;
      })
      .join('\n\n')
      .concat(items.length > 0 ? '\n' : '');
  }

  async function handleSave() {
    saving = true;
    try {
      await onSave(serializeSrt(cues));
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
