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
    maxVisible?: number;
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
    maxVisible = 40,
    onValueChange,
    onFetch,
  }: Props = $props();

  let open = $state(false);
  let containerEl: HTMLDivElement | null = $state(null);

  export function openList() {
    open = true;
  }

  export function closeList() {
    open = false;
  }

  function handleWindowPointerDown(e: MouseEvent) {
    if (!open || !containerEl) return;
    if (!containerEl.contains(e.target as Node)) {
      open = false;
    }
  }

  function handleWindowKeydown(e: KeyboardEvent) {
    if (open && e.key === 'Escape') {
      open = false;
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
        onclick={() => (open = !open)}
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
    <div id={`${id}-listbox`} class="model-picker-list" role="listbox" aria-label={label}>
      {#each suggestions.slice(0, maxVisible) as m}
        <button
          type="button"
          role="option"
          aria-selected={value === m}
          class="model-opt mono {value === m ? 'active' : ''}"
          onclick={() => {
            onValueChange(m);
            open = false;
          }}
        >
          {m}
        </button>
      {/each}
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

  .model-picker-list {
    margin-top: 8px;
    max-height: 210px;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 6px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border);
    background: var(--bg-inset);
  }

  .model-opt {
    text-align: left;
    padding: 7px 10px;
    border-radius: var(--radius-sm);
    border: 1px solid transparent;
    background: transparent;
    color: var(--text-secondary);
    font-size: 12px;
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
