<script lang="ts">
  import { i18n } from '../i18n/index.svelte';
  import Icon from './Icon.svelte';

  interface Props {
    id: string;
    label: string;
    value: string;
    placeholder: string;
    hint?: string;
    suggestions: string[];
    fetchedCount: number;
    fetching: boolean;
    fetchLabel: string;
    fetchingLabel?: string;
    onValueChange: (val: string) => void;
    onFetch: () => void;
  }

  let {
    id,
    label,
    value,
    placeholder,
    hint,
    suggestions,
    fetchedCount,
    fetching,
    fetchLabel,
    fetchingLabel,
    onValueChange,
    onFetch,
  }: Props = $props();

  let open = $state(false);
  let filterQuery = $state('');
  let containerEl: HTMLDivElement | null = $state(null);

  const MAX_VISIBLE_SUGGESTIONS = 80;

  let filteredSuggestions = $derived.by(() => {
    const q = filterQuery.trim().toLowerCase();
    const list = !q ? suggestions : suggestions.filter((m) => m.toLowerCase().includes(q));
    return list.length > MAX_VISIBLE_SUGGESTIONS
      ? list.slice(0, MAX_VISIBLE_SUGGESTIONS)
      : list;
  });

  export function openList() {
    filterQuery = '';
    open = true;
  }

  export function closeList() {
    open = false;
    filterQuery = '';
  }

  function handleWindowPointerDown(e: MouseEvent) {
    if (!open || !containerEl) return;
    if (!containerEl.contains(e.target as Node)) {
      closeList();
    }
  }

  function handleWindowKeydown(e: KeyboardEvent) {
    if (open && e.key === 'Escape') {
      closeList();
    }
  }
</script>

<svelte:window onmousedown={handleWindowPointerDown} onkeydown={handleWindowKeydown} />

<div class="picker-wrap" bind:this={containerEl}>
  <div class="label-row">
    <label class="field-label" for={id}>{label}</label>
    <div class="label-actions">
      <button
        type="button"
        class="btn btn-sm"
        aria-expanded={open}
        onclick={() => (open ? closeList() : openList())}
      >
        {open ? i18n.t.settings.closeListBtn : i18n.t.settings.showListBtn}{fetchedCount > 0
          ? ` (${fetchedCount})`
          : ''}
      </button>
      <button type="button" class="btn btn-sm" onclick={onFetch} disabled={fetching}>
        <Icon name="refresh" size={12} />
        <span>{fetching ? (fetchingLabel ?? i18n.t.settings.fetchingModelsBtn) : fetchLabel}</span>
      </button>
    </div>
  </div>

  <input
    {id}
    class="input mono"
    role="combobox"
    aria-expanded={open && suggestions.length > 0}
    aria-controls={`${id}-listbox`}
    aria-autocomplete="list"
    autocomplete="off"
    spellcheck={false}
    {value}
    oninput={(e) => {
      onValueChange(e.currentTarget.value);
      open = true;
    }}
    onfocus={() => (open = true)}
    {placeholder}
  />

  {#if hint}
    <p class="picker-hint">{hint}</p>
  {/if}

  {#if open && suggestions.length > 0}
    <div class="model-picker-popover">
      {#if suggestions.length > 8}
        <div class="picker-search-row">
          <input
            type="search"
            class="picker-search-input mono"
            autocomplete="off"
            spellcheck={false}
            bind:value={filterQuery}
            placeholder={i18n.t.settings.modelQuickSearchPlaceholder}
            aria-label={i18n.t.settings.modelQuickSearchPlaceholder}
          />
          <span class="picker-count mono">
            {filteredSuggestions.length}/{suggestions.length}
          </span>
        </div>
      {/if}

      <div id={`${id}-listbox`} class="model-picker-list" role="listbox" aria-label={label}>
        {#if filteredSuggestions.length === 0}
          <p class="picker-empty">{i18n.t.settings.modelNoMatch}</p>
        {:else}
          {#each filteredSuggestions as m (m)}
            <button
              type="button"
              role="option"
              aria-selected={value === m}
              class="model-opt mono {value === m ? 'active' : ''}"
              onclick={() => {
                onValueChange(m);
                closeList();
              }}
            >
              {m}
            </button>
          {/each}
        {/if}
      </div>
    </div>
  {/if}
</div>

<style>
  .picker-wrap {
    position: relative;
  }

  .label-actions {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .picker-hint {
    margin: 5px 0 0 0;
    font-size: 12px;
    color: var(--text-muted);
    line-height: 1.45;
  }

  .model-picker-popover {
    margin-top: 8px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border);
    background: var(--bg-inset);
    overflow: hidden;
  }

  .picker-search-row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 8px;
    border-bottom: 1px solid var(--border);
    background: var(--bg-surface);
  }

  .picker-search-input {
    flex: 1;
    min-width: 0;
    padding: 5px 8px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border);
    background: var(--bg-inset);
    color: var(--text);
    font-size: 12px;
  }

  .picker-search-input:focus {
    outline: none;
    border-color: var(--accent);
  }

  .picker-count {
    font-size: 11px;
    color: var(--text-muted);
    white-space: nowrap;
  }

  .model-picker-list {
    max-height: 260px;
    overflow-y: auto;
    overscroll-behavior: contain;
    display: flex;
    flex-direction: column;
    gap: 3px;
    padding: 6px;
  }

  .picker-empty {
    margin: 8px 6px;
    font-size: 12px;
    color: var(--text-muted);
  }

  .model-opt {
    flex-shrink: 0;
    text-align: left;
    padding: 7px 10px;
    border-radius: var(--radius-sm);
    border: 1px solid transparent;
    background: transparent;
    color: var(--text-secondary);
    font-size: 12px;
    word-break: break-all;
    transition: background-color 120ms ease, color 120ms ease, border-color 120ms ease;
  }

  .model-opt:hover {
    background: var(--bg-hover);
    color: var(--text);
  }

  .model-opt.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent);
    font-weight: 600;
  }
</style>
