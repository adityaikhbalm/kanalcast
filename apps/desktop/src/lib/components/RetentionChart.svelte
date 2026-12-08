<script lang="ts">
  import { i18n } from '../i18n/index.svelte';
  import type { RetentionPoint } from '../types';
  import Icon from './Icon.svelte';

  interface Props {
    points: RetentionPoint[];
    title?: string;
  }

  let { points, title }: Props = $props();

  let hasData = $derived(points.length >= 2);
  let activePoints = $derived(hasData ? points : []);
  let heading = $derived(title ?? i18n.t.retention.title);
  let activeIndex = $state<number | null>(null);

  let inspectedPoint = $derived(
    activeIndex !== null && activePoints[activeIndex] ? activePoints[activeIndex] : null,
  );

  const W = 560;
  const H = 204;
  const PAD_L = 40;
  const PAD_R = 16;
  const PAD_T = 16;
  const PAD_B = 28;

  function toX(pct: number): number {
    return PAD_L + (pct / 100) * (W - PAD_L - PAD_R);
  }

  function toY(pct: number): number {
    return PAD_T + ((100 - Math.min(100, Math.max(0, pct))) / 100) * (H - PAD_T - PAD_B);
  }

  let polyline = $derived(
    activePoints.map((p) => `${toX(p.elapsed_pct).toFixed(1)},${toY(p.watch_pct).toFixed(1)}`).join(' '),
  );

  let areaPath = $derived.by(() => {
    if (activePoints.length === 0) return '';
    const first = activePoints[0];
    const last = activePoints[activePoints.length - 1];
    const pts = activePoints
      .map((p) => `L ${toX(p.elapsed_pct).toFixed(1)} ${toY(p.watch_pct).toFixed(1)}`)
      .join(' ');
    return `M ${toX(first.elapsed_pct).toFixed(1)} ${toY(0).toFixed(1)} ${pts} L ${toX(last.elapsed_pct).toFixed(1)} ${toY(0).toFixed(1)} Z`;
  });
</script>

<div class="chart-wrap">
  <div class="chart-head">
    <div>
      <h2 class="section-title">{heading}</h2>
      <p class="chart-sub">
        {hasData ? i18n.t.retention.subtitleLive : i18n.t.retention.subtitleEmpty}
      </p>
    </div>
    <span class="tag {hasData ? 'tag-accent' : 'tag-neutral'}">
      {hasData ? i18n.t.retention.badgeLive : i18n.t.retention.badgeEmpty}
    </span>
  </div>

  {#if hasData}
    <div class="svg-frame">
      <svg viewBox="0 0 {W} {H}" class="svg-chart" role="img" aria-label={heading}>
        <defs>
          <linearGradient id="kcRetentionFill" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0%" stop-color="var(--accent)" stop-opacity="0.24" />
            <stop offset="100%" stop-color="var(--accent)" stop-opacity="0.01" />
          </linearGradient>
        </defs>

        {#each [0, 25, 50, 75, 100] as tick}
          <line
            x1={PAD_L}
            y1={toY(tick)}
            x2={W - PAD_R}
            y2={toY(tick)}
            stroke="var(--chart-grid)"
            stroke-dasharray={tick === 50 ? '4 4' : undefined}
          />
          <text x={PAD_L - 8} y={toY(tick) + 4} text-anchor="end" class="axis-txt">{tick}%</text>
        {/each}

        <!-- 45% YouTube Browse threshold guide -->
        <line
          x1={PAD_L}
          y1={toY(45)}
          x2={W - PAD_R}
          y2={toY(45)}
          stroke="var(--amber)"
          stroke-width="1.25"
          stroke-dasharray="4 3"
        />
        <text x={W - PAD_R - 4} y={toY(45) - 5} text-anchor="end" class="threshold-txt">
          {i18n.t.retention.thresholdLabel}
        </text>

        <path d={areaPath} fill="url(#kcRetentionFill)" />
        <polyline
          points={polyline}
          fill="none"
          stroke="var(--accent)"
          stroke-width="2.5"
          stroke-linejoin="round"
          stroke-linecap="round"
        />

        {#if inspectedPoint}
          <line
            x1={toX(inspectedPoint.elapsed_pct)}
            y1={PAD_T}
            x2={toX(inspectedPoint.elapsed_pct)}
            y2={toY(0)}
            stroke="var(--border-strong)"
            stroke-dasharray="2 3"
          />
        {/if}

        {#each activePoints as p, idx}
          <g
            class="point-target"
            role="button"
            tabindex="0"
            aria-label={`${i18n.t.retention.elapsedLabel} ${Math.round(p.elapsed_pct)}%, ${i18n.t.retention.remainingLabel} ${Math.round(p.watch_pct)}%`}
            onmouseenter={() => (activeIndex = idx)}
            onmouseleave={() => (activeIndex = null)}
            onfocus={() => (activeIndex = idx)}
            onblur={() => (activeIndex = null)}
            onclick={() => (activeIndex = idx)}
            onkeydown={(e) => {
              if (e.key === 'Enter' || e.key === ' ') {
                e.preventDefault();
                activeIndex = idx;
              }
            }}
          >
            <circle cx={toX(p.elapsed_pct)} cy={toY(p.watch_pct)} r="10" fill="transparent" />
            <circle
              cx={toX(p.elapsed_pct)}
              cy={toY(p.watch_pct)}
              r={activeIndex === idx ? 5.2 : 3.5}
              fill="var(--bg-surface)"
              stroke="var(--accent)"
              stroke-width="2.2"
            />
          </g>
        {/each}

        {#each [0, 25, 50, 75, 100] as xtick}
          <text x={toX(xtick)} y={H - 7} text-anchor="middle" class="axis-txt">{xtick}%</text>
        {/each}
      </svg>
    </div>

    <div class="chart-readout" aria-live="polite">
      {#if inspectedPoint}
        <span class="readout-item">
          <span class="readout-key">{i18n.t.retention.elapsedLabel}</span>
          <strong class="mono">{Math.round(inspectedPoint.elapsed_pct)}%</strong>
        </span>
        <span class="readout-sep" aria-hidden="true">/</span>
        <span class="readout-item">
          <span class="readout-key">{i18n.t.retention.remainingLabel}</span>
          <strong class="mono accent-val">{Math.round(inspectedPoint.watch_pct)}%</strong>
        </span>
      {:else}
        <span class="readout-hint">{i18n.t.retention.hoverHint}</span>
      {/if}
    </div>
  {:else}
    <div class="empty-chart" role="status">
      <div class="empty-guides" aria-hidden="true">
        <div class="guide-row">
          <span class="mono">100%</span>
          <span class="guide-line"></span>
        </div>
        <div class="guide-row">
          <span class="mono">50%</span>
          <span class="guide-line"></span>
        </div>
        <div class="guide-row">
          <span class="mono">0%</span>
          <span class="guide-line"></span>
        </div>
      </div>
      <div class="empty-center">
        <span class="empty-icon" aria-hidden="true">
          <Icon name="pulse" size={18} />
        </span>
        <strong class="empty-title">{i18n.t.retention.emptyTitle}</strong>
        <p class="empty-body">{i18n.t.retention.emptyBody}</p>
        <p class="empty-note">{i18n.t.retention.emptyNote}</p>
      </div>
    </div>
  {/if}
</div>

<style>
  .chart-wrap {
    display: flex;
    flex-direction: column;
    gap: 12px;
    height: 100%;
  }

  .chart-head {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    gap: 10px;
    flex-wrap: wrap;
  }

  .chart-sub {
    margin: 3px 0 0 0;
    font-size: 12.5px;
    color: var(--text-muted);
  }

  .svg-frame {
    width: 100%;
  }

  .svg-chart {
    width: 100%;
    height: auto;
    display: block;
    overflow: visible;
  }

  .axis-txt {
    fill: var(--text-muted);
    font-size: 10px;
    font-family: var(--font-mono);
  }

  .threshold-txt {
    fill: var(--amber);
    font-size: 9.5px;
    font-weight: 600;
    font-family: var(--font-mono);
  }

  .point-target {
    cursor: pointer;
    outline: none;
  }

  .point-target:focus-visible circle:last-child {
    stroke: var(--amber);
    stroke-width: 3;
  }

  .chart-readout {
    margin-top: auto;
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 34px;
    padding: 6px 11px;
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    border: 1px solid var(--border);
    font-size: 12.5px;
  }

  .readout-item {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .readout-key {
    color: var(--text-muted);
  }

  .readout-sep {
    color: var(--border-strong);
  }

  .accent-val {
    color: var(--accent);
  }

  .readout-hint {
    color: var(--text-muted);
    font-size: 12px;
  }

  .empty-chart {
    flex: 1;
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    gap: 14px;
    min-height: 204px;
    padding: 16px 18px;
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    border: 1px dashed var(--border-strong);
  }

  .empty-guides {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .guide-row {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 10px;
    color: var(--text-muted);
  }

  .guide-row span:first-child {
    width: 30px;
    text-align: right;
  }

  .guide-line {
    flex: 1;
    height: 1px;
    background: var(--border);
  }

  .empty-center {
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    gap: 6px;
  }

  .empty-icon {
    width: 34px;
    height: 34px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border);
    color: var(--accent-text);
    display: grid;
    place-items: center;
    flex-shrink: 0;
  }

  .empty-title {
    font-size: 13.5px;
    font-weight: 700;
    color: var(--text);
  }

  .empty-body {
    margin: 0;
    font-size: 12.5px;
    line-height: 1.55;
    color: var(--text-secondary);
  }

  .empty-note {
    margin: 0;
    font-size: 11.5px;
    line-height: 1.45;
    color: var(--text-muted);
  }
</style>
