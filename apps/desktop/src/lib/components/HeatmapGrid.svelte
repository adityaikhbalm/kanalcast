<script lang="ts">
  import { openExternalUrl } from '../api';
  import { i18n } from '../i18n/index.svelte';
  import { formatTimezoneCompact } from '../timezones';
  import Icon from './Icon.svelte';
  import TimezoneQuickSelect from './TimezoneQuickSelect.svelte';

  type TimingMode = 'account' | 'industry';

  interface Props {
    heatmap: number[][];
    platformHeatmaps?: Record<string, number[][]>;
    platformSources?: Record<string, string>;
    industryHeatmaps?: Record<string, number[][]>;
    industrySources?: Record<string, string>;
    mode?: TimingMode;
    onChangeMode?: (next: TimingMode) => void;
    igRealtimeUpdatedAt?: string | null;
    timezone: string;
    savingTimezone?: boolean;
    onChangeTimezone?: (nextTz: string) => Promise<void>;
    onSelectSlot?: (weekday: number, hour: number) => void;
  }

  let {
    heatmap,
    platformHeatmaps,
    platformSources,
    industryHeatmaps,
    industrySources,
    mode = 'account',
    onChangeMode,
    igRealtimeUpdatedAt = null,
    timezone,
    savingTimezone = false,
    onChangeTimezone,
    onSelectSlot,
  }: Props = $props();

  const hours = Array.from({ length: 24 }, (_, i) => i);
  const filterTabs = ['all', 'youtube', 'instagram', 'tiktok', 'facebook', 'threads'] as const;
  let selectedPlatform = $state<(typeof filterTabs)[number]>('all');
  let inspected = $state<{ day: number; hour: number; score: number } | null>(null);

  let activeMatrix = $derived.by(() => {
    if (mode === 'industry') {
      return industryHeatmaps?.[selectedPlatform] ?? null;
    }
    if (selectedPlatform === 'all') {
      return heatmap;
    }
    return platformHeatmaps?.[selectedPlatform] ?? null;
  });

  let hasRealData = $derived.by(() => {
    if (!activeMatrix || activeMatrix.length !== 7) return false;
    for (const row of activeMatrix) {
      if (!row) continue;
      for (const v of row) {
        if (v > 0) return true;
      }
    }
    return false;
  });

  let hasIndustryData = $derived(
    Boolean(industryHeatmaps && Object.keys(industryHeatmaps).length > 0),
  );

  let activeSourceLabel = $derived.by(() => {
    const raw =
      mode === 'industry'
        ? industrySources?.[selectedPlatform]
        : platformSources?.[selectedPlatform];
    return raw ? i18n.slotSourceLabel(raw) : null;
  });

  function switchMode(next: TimingMode) {
    if (next === mode) return;
    inspected = null;
    onChangeMode?.(next);
  }

  let emptyExplanation = $derived.by(() => {
    if (selectedPlatform === 'all') return i18n.t.heatmap.emptyBodyAll;
    if (selectedPlatform === 'youtube') return i18n.t.heatmap.emptyBodyYoutube;
    if (selectedPlatform === 'instagram') return i18n.t.heatmap.emptyBodyInstagram;
    return i18n.t.heatmap.emptyBodyOther;
  });

  let topSlot = $derived.by(() => {
    if (!hasRealData || !activeMatrix) return null;
    let best: { day: number; hour: number; score: number } | null = null;
    let maxVal = 0;
    for (let d = 0; d < activeMatrix.length; d++) {
      for (let h = 0; h < (activeMatrix[d]?.length ?? 0); h++) {
        const v = activeMatrix[d][h] ?? 0;
        if (v > maxVal) {
          maxVal = v;
          best = { day: d, hour: h, score: Math.round(v * 100) };
        }
      }
    }
    return best;
  });

  let activeInspector = $derived(inspected ?? topSlot);

  function cellLevel(val: number): number {
    const clamped = Math.max(0, Math.min(1, val));
    if (clamped >= 0.86) return 4;
    if (clamped >= 0.72) return 3;
    if (clamped >= 0.52) return 2;
    if (clamped >= 0.34) return 1;
    return 0;
  }

  function inspectCell(day: number, hour: number, val: number) {
    inspected = { day, hour, score: Math.round(Math.max(0, Math.min(1, val)) * 100) };
  }
</script>

<div class="hm-wrap">
  <div class="hm-head">
    <div class="hm-head-title">
      <h2 class="section-title">{i18n.t.heatmap.title}</h2>
      <p class="hm-sub mono">
        {formatTimezoneCompact(timezone)}
        {#if activeSourceLabel}
          · <span class="hm-source-badge">{i18n.t.heatmap.sourcePrefix}: {activeSourceLabel}</span>
        {:else if mode === 'account' && selectedPlatform === 'instagram' && igRealtimeUpdatedAt}
          · <span class="hm-source-badge">{i18n.t.heatmap.igRealtimeBadge}</span>
        {/if}
      </p>
    </div>
    <div class="hm-head-right">
      {#if onChangeTimezone}
        <TimezoneQuickSelect
          {timezone}
          saving={savingTimezone}
          compact={true}
          onChange={onChangeTimezone}
        />
      {/if}
      {#if hasRealData}
        <div class="hm-legend" aria-hidden="true">
          <span class="leg-item"><span class="swatch lv-0"></span>{i18n.t.heatmap.low}</span>
          <span class="leg-item"><span class="swatch lv-2"></span>{i18n.t.heatmap.mid}</span>
          <span class="leg-item"><span class="swatch lv-4"></span>{i18n.t.heatmap.high}</span>
        </div>
      {/if}
    </div>
  </div>

  {#if hasIndustryData}
    <div class="hm-mode-row" role="group" aria-label={i18n.t.heatmap.modeSwitchAria}>
      <button
        type="button"
        class="hm-mode-btn {mode === 'account' ? 'active' : ''}"
        aria-pressed={mode === 'account'}
        onclick={() => switchMode('account')}
      >
        {i18n.t.heatmap.modeAccountBtn}
      </button>
      <button
        type="button"
        class="hm-mode-btn {mode === 'industry' ? 'active' : ''}"
        aria-pressed={mode === 'industry'}
        onclick={() => switchMode('industry')}
      >
        {i18n.t.heatmap.modeIndustryBtn}
      </button>
    </div>
  {/if}

  <div class="hm-toolbar">
    <div class="hm-filter-row" role="group" aria-label={i18n.t.platforms.all}>
      {#each filterTabs as fk}
        <button
          type="button"
          class="hm-filter-btn {selectedPlatform === fk ? 'active' : ''}"
          aria-pressed={selectedPlatform === fk}
          onclick={() => {
            selectedPlatform = fk;
            inspected = null;
          }}
        >
          {fk === 'all' ? i18n.t.heatmap.filterAll : i18n.t.platformShort[fk]}
        </button>
      {/each}
    </div>

    {#if selectedPlatform === 'youtube'}
      <button
        type="button"
        class="btn btn-sm yt-studio-btn"
        onclick={() => void openExternalUrl('https://studio.youtube.com/')}
      >
        <Icon name="external" size={13} />
        <span>{i18n.t.heatmap.openYoutubeStudioBtn}</span>
      </button>
    {/if}
  </div>

  {#if hasRealData && activeMatrix}
    <div class="grid-scroll">
      <div class="grid">
        <div class="corner"></div>
        {#each hours as h}
          <div class="hr-label mono">{h % 3 === 0 ? String(h).padStart(2, '0') : ''}</div>
        {/each}

        {#each Array.from({ length: 7 }, (_, i) => i) as dayIdx}
          <div class="day-label">{i18n.weekdayLabel(dayIdx, true)}</div>
          {#each hours as hr}
            {@const val = activeMatrix[dayIdx]?.[hr] ?? 0}
            {@const score = Math.round(Math.max(0, Math.min(1, val)) * 100)}
            {@const isSelected =
              activeInspector !== null &&
              activeInspector.day === dayIdx &&
              activeInspector.hour === hr}
            <button
              type="button"
              class="cell lv-{cellLevel(val)} {isSelected ? 'selected' : ''}"
              title={`${i18n.weekdayLabel(dayIdx)} ${String(hr).padStart(2, '0')}:00 (${i18n.t.heatmap.scoreOf100} ${score}/100)`}
              onmouseenter={() => inspectCell(dayIdx, hr, val)}
              onfocus={() => inspectCell(dayIdx, hr, val)}
              onclick={() => {
                inspectCell(dayIdx, hr, val);
                onSelectSlot?.(dayIdx, hr);
              }}
              aria-label={`${i18n.weekdayLabel(dayIdx)} ${String(hr).padStart(2, '0')}:00, ${i18n.t.heatmap.scoreOf100} ${score}/100`}
            ></button>
          {/each}
        {/each}
      </div>
    </div>

    {#if activeInspector}
      <div class="inspector-bar">
        <div class="inspector-meta">
          <Icon name="clock" size={14} />
          <span class="inspector-label">{i18n.t.heatmap.selectedSlotLabel}:</span>
          <strong>
            {i18n.weekdayLabel(activeInspector.day)}, {String(activeInspector.hour).padStart(2, '0')}:00
          </strong>
          <span class="tag tag-accent mono">{activeInspector.score}/100</span>
        </div>
        {#if onSelectSlot}
          <button
            type="button"
            class="btn btn-sm"
            onclick={() => onSelectSlot?.(activeInspector.day, activeInspector.hour)}
          >
            {i18n.t.heatmap.scheduleThisSlot}
          </button>
        {/if}
      </div>
    {/if}
    {#if mode === 'industry'}
      <p class="hm-research-note">{i18n.t.heatmap.industryFootnote}</p>
    {/if}
  {:else}
    <div class="hm-empty" role="status">
      <div class="hm-empty-head">
        <span class="hm-empty-icon" aria-hidden="true">
          <Icon name="clock" size={17} />
        </span>
        <strong class="hm-empty-title">{i18n.t.heatmap.emptyTitle}</strong>
      </div>
      <p class="hm-empty-body">{emptyExplanation}</p>
      {#if mode === 'account' && hasIndustryData}
        <div class="hm-empty-actions">
          <button
            type="button"
            class="btn btn-sm"
            onclick={() => switchMode('industry')}
          >
            {i18n.t.heatmap.switchToIndustryBtn}
          </button>
        </div>
      {/if}
    </div>
  {/if}
</div>

<style>
  .hm-wrap {
    display: flex;
    flex-direction: column;
    gap: 12px;
    height: 100%;
    min-width: 0;
    max-width: 100%;
  }

  .hm-head {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    gap: 10px;
    flex-wrap: wrap;
  }

  .hm-head-title {
    min-width: 0;
    flex: 1 1 165px;
  }

  .hm-head-right {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 7px;
    flex-shrink: 0;
    max-width: 100%;
  }

  .hm-sub {
    margin: 3px 0 0 0;
    font-size: 12px;
    color: var(--text-muted);
  }

  .hm-source-badge {
    color: var(--accent);
    font-weight: 600;
  }

  .hm-mode-row {
    display: inline-flex;
    align-items: center;
    align-self: flex-start;
    gap: 3px;
    padding: 3px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border);
    background: var(--bg-inset);
    max-width: 100%;
    flex-wrap: wrap;
  }

  .hm-mode-btn {
    min-height: 30px;
    padding: 4px 11px;
    border-radius: var(--radius-sm);
    border: 1px solid transparent;
    background: transparent;
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 600;
    transition: background-color 140ms ease, border-color 140ms ease, color 140ms ease;
  }

  .hm-mode-btn:hover {
    color: var(--text);
  }

  .hm-mode-btn.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent);
    font-weight: 700;
  }

  .hm-research-note {
    margin: 0;
    font-size: 11.5px;
    line-height: 1.45;
    color: var(--text-muted);
  }

  .hm-empty-actions {
    margin-top: 4px;
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .hm-toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
  }

  .hm-filter-row {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
  }

  .yt-studio-btn {
    flex-shrink: 0;
  }

  .hm-filter-btn {
    min-height: 28px;
    padding: 3px 9px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border);
    background: var(--bg-inset);
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 600;
  }

  .hm-filter-btn:hover {
    border-color: var(--border-strong);
    color: var(--text);
  }

  .hm-filter-btn.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent);
    font-weight: 700;
  }

  .hm-legend {
    display: flex;
    align-items: center;
    gap: 10px;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .leg-item {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .swatch {
    width: 10px;
    height: 10px;
    border-radius: 3px;
    display: inline-block;
  }

  .grid-scroll {
    width: 100%;
    max-width: 100%;
    overflow-x: auto;
    padding-bottom: 4px;
    -webkit-overflow-scrolling: touch;
  }

  .grid {
    display: grid;
    grid-template-columns: 36px repeat(24, minmax(14px, 1fr));
    gap: 3px;
    align-items: center;
    min-width: 420px;
  }

  .hr-label {
    font-size: 10px;
    color: var(--text-muted);
    text-align: center;
  }

  .day-label {
    font-size: 11.5px;
    color: var(--text-secondary);
    font-weight: 600;
  }

  .cell {
    height: 20px;
    border: 1px solid transparent;
    border-radius: 3px;
    padding: 0;
    transition: transform 110ms ease, border-color 110ms ease;
  }

  .lv-0 {
    background: var(--hm-0);
  }
  .lv-1 {
    background: var(--hm-1);
  }
  .lv-2 {
    background: var(--hm-2);
  }
  .lv-3 {
    background: var(--hm-3);
  }
  .lv-4 {
    background: var(--hm-4);
  }

  .cell:hover,
  .cell.selected {
    border-color: var(--text);
    transform: scale(1.1);
    z-index: 2;
  }

  .inspector-bar {
    margin-top: auto;
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 10px;
    padding: 8px 11px;
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    border: 1px solid var(--border);
    font-size: 12.5px;
  }

  .inspector-meta {
    display: inline-flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 7px;
    color: var(--text);
  }

  .inspector-label {
    color: var(--text-muted);
  }

  .hm-empty {
    flex: 1;
    display: flex;
    flex-direction: column;
    justify-content: center;
    gap: 8px;
    min-height: 158px;
    padding: 18px;
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    border: 1px dashed var(--border-strong);
  }

  .hm-empty-head {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .hm-empty-icon {
    width: 30px;
    height: 30px;
    border-radius: var(--radius-sm);
    background: var(--bg-surface);
    border: 1px solid var(--border);
    color: var(--text-muted);
    display: grid;
    place-items: center;
    flex-shrink: 0;
  }

  .hm-empty-title {
    font-size: 13.5px;
    font-weight: 700;
    color: var(--text);
  }

  .hm-empty-body {
    margin: 0;
    font-size: 12.5px;
    line-height: 1.55;
    color: var(--text-secondary);
  }

  @media (max-width: 640px) {
    .hm-head-right {
      align-items: flex-start;
      width: 100%;
    }
  }
</style>
