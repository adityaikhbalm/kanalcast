<script lang="ts">
  interface Props {
    label: string;
    percent: number;
    meta?: string;
    compact?: boolean;
  }

  let { label, percent, meta = '', compact = false }: Props = $props();

  let clamped = $derived(Math.min(100, Math.max(0, Number.isFinite(percent) ? percent : 0)));
</script>

<div class="dl-progress-box {compact ? 'dl-progress-compact' : ''}" role="status" aria-live="polite">
  <div class="dl-progress-head">
    <span class="dl-stage">{label}</span>
    <span class="mono dl-pct">{meta ? `${meta} · ` : ''}{Math.round(clamped)}%</span>
  </div>
  <div
    class="dl-track"
    role="progressbar"
    aria-valuenow={Math.round(clamped)}
    aria-valuemin={0}
    aria-valuemax={100}
  >
    <div class="dl-fill" style:transform="scaleX({clamped / 100})"></div>
  </div>
</div>

<style>
  .dl-progress-compact {
    padding: 8px 10px;
  }

  .dl-progress-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }

  .dl-pct {
    font-size: 11.5px;
    color: var(--text-secondary);
    white-space: nowrap;
  }
</style>
