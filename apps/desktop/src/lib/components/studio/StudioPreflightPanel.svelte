<script lang="ts">
  import Icon from '../Icon.svelte';
  import { i18n } from '../../i18n/index.svelte';
  import type { AutoQcReport, PreflightReport, PreflightStatus } from '../../types';

  interface Props {
    preflightReport: PreflightReport | null;
    runningPreflight: boolean;
    autoQcReport: AutoQcReport | null;
    runningAutoQc: boolean;
    hasActiveVideo: boolean;
    onRunPreflight: () => Promise<void> | void;
    onRunAutoQc: () => Promise<void> | void;
    onCancelAutoQc?: () => Promise<void> | void;
    onOpenSettings?: (subTab: 'accounts' | 'advanced') => void;
  }

  let {
    preflightReport,
    runningPreflight,
    autoQcReport,
    runningAutoQc,
    hasActiveVideo,
    onRunPreflight,
    onRunAutoQc,
    onCancelAutoQc,
    onOpenSettings,
  }: Props = $props();

  function statusTagClass(st: PreflightStatus): string {
    if (st === 'blocked') return 'tag-danger';
    if (st === 'needs_attention') return 'tag-amber';
    return 'tag-emerald';
  }

  function statusLabel(st: PreflightStatus): string {
    if (st === 'blocked') return i18n.t.studio.preflightBlockedBadge;
    if (st === 'needs_attention') return i18n.t.studio.preflightAttentionBadge;
    return i18n.t.studio.preflightReadyBadge;
  }

  function handleAction(action: string) {
    if (action === 'open_settings_accounts') {
      onOpenSettings?.('accounts');
    } else if (action === 'open_settings_storage') {
      onOpenSettings?.('advanced');
    }
  }
</script>

<div class="preflight-card">
  <div class="preflight-head">
    <div class="inline-row">
      <Icon name="shield" size={14} />
      <strong>{i18n.t.studio.preflightHeading}</strong>
      {#if preflightReport}
        <span class="tag {statusTagClass(preflightReport.overall_status)}">
          {statusLabel(preflightReport.overall_status)}
        </span>
      {/if}
    </div>
    <div class="preflight-actions">
      <button
        type="button"
        class="btn btn-sm"
        disabled={runningPreflight}
        onclick={() => void onRunPreflight()}
      >
        <Icon name="check" size={13} />
        <span>
          {runningPreflight ? i18n.t.studio.preflightRunningBtn : i18n.t.studio.preflightRunBtn}
        </span>
      </button>
      <button
        type="button"
        class="btn btn-sm"
        disabled={!hasActiveVideo || runningAutoQc}
        onclick={() => void onRunAutoQc()}
      >
        <Icon name="pulse" size={13} />
        <span>
          {runningAutoQc ? i18n.t.studio.autoQcRunningBtn : i18n.t.studio.autoQcBtn}
        </span>
      </button>
      {#if runningAutoQc && onCancelAutoQc}
        <button
          type="button"
          class="btn btn-sm btn-danger"
          onclick={() => void onCancelAutoQc()}
        >
          <Icon name="close" size={13} />
          <span>{i18n.t.studio.autoQcCancelBtn}</span>
        </button>
      {/if}
    </div>
  </div>

  {#if preflightReport}
    <div class="preflight-list">
      {#each preflightReport.checks as item (item.id)}
        <div class="pf-item {item.status}">
          <span class="pf-dot {item.status}" aria-hidden="true"></span>
          <div class="pf-copy">
            <div class="pf-title-row">
              <strong>{item.title}</strong>
              {#if item.action && onOpenSettings}
                <button
                  type="button"
                  class="btn btn-sm btn-ghost pf-act-btn"
                  onclick={() => handleAction(item.action!)}
                >
                  {i18n.t.studio.preflightOpenSettingsBtn}
                </button>
              {/if}
            </div>
            <p class="pf-detail">{item.detail}</p>
          </div>
        </div>
      {/each}
    </div>
  {:else}
    <p class="pf-empty">{i18n.t.studio.preflightEmptyHint}</p>
  {/if}

  {#if autoQcReport}
    <div class="qc-box {autoQcReport.status}">
      <div class="qc-head">
        <strong>Auto-QC</strong>
        <span class="tag {statusTagClass(autoQcReport.status)}">
          {statusLabel(autoQcReport.status)}
        </span>
      </div>
      <div class="qc-metrics mono">
        <span>
          {i18n.t.studio.autoQcMeanLabel}:
          <strong>
            {autoQcReport.mean_volume_db !== null ? `${autoQcReport.mean_volume_db.toFixed(1)} dB` : '-'}
          </strong>
        </span>
        <span>
          {i18n.t.studio.autoQcPeakLabel}:
          <strong>
            {autoQcReport.max_volume_db !== null ? `${autoQcReport.max_volume_db.toFixed(1)} dB` : '-'}
          </strong>
        </span>
        <span>
          {i18n.t.studio.autoQcBlackLabel}: <strong>{autoQcReport.black_segments.length}</strong>
        </span>
        <span>
          {i18n.t.studio.autoQcFreezeLabel}: <strong>{autoQcReport.freeze_segments.length}</strong>
        </span>
      </div>
      {#if autoQcReport.issues.length === 0}
        <p class="qc-ok">{i18n.t.studio.autoQcCleanMsg}</p>
      {:else}
        <ul class="qc-issues">
          {#each autoQcReport.issues as issue}
            <li>{issue}</li>
          {/each}
        </ul>
      {/if}
    </div>
  {/if}
</div>

<style>
  .preflight-card {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px;
    border-radius: var(--radius-md);
    background: var(--bg-surface);
    border: 1px solid var(--border);
  }

  .preflight-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
  }

  .inline-row {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    font-size: 13px;
  }

  .preflight-actions {
    display: inline-flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .pf-empty {
    margin: 0;
    font-size: 12px;
    color: var(--text-muted);
    line-height: 1.45;
  }

  .preflight-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .pf-item {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 7px 9px;
    border-radius: var(--radius-sm);
    background: var(--bg-inset);
    border: 1px solid var(--border);
  }

  .pf-item.blocked {
    border-color: var(--danger-border);
  }

  .pf-item.needs_attention {
    border-color: var(--amber-border);
  }

  .pf-dot {
    width: 8px;
    height: 8px;
    border-radius: 999px;
    margin-top: 5px;
    flex-shrink: 0;
    background: var(--emerald);
  }

  .pf-dot.needs_attention {
    background: var(--amber);
  }

  .pf-dot.blocked {
    background: var(--danger);
  }

  .pf-copy {
    flex: 1 1 auto;
    min-width: 0;
  }

  .pf-title-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    font-size: 12.5px;
  }

  .pf-detail {
    margin: 2px 0 0 0;
    font-size: 11.5px;
    color: var(--text-muted);
    line-height: 1.4;
    word-break: break-word;
  }

  .pf-act-btn {
    min-height: 24px;
    padding: 2px 8px;
    font-size: 11.5px;
  }

  .qc-box {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 9px 10px;
    border-radius: var(--radius-sm);
    background: var(--bg-inset);
    border: 1px solid var(--border);
  }

  .qc-box.blocked {
    border-color: var(--danger-border);
  }

  .qc-box.needs_attention {
    border-color: var(--amber-border);
  }

  .qc-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 12.5px;
  }

  .qc-metrics {
    display: flex;
    flex-wrap: wrap;
    gap: 8px 14px;
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .qc-ok {
    margin: 0;
    font-size: 12px;
    color: var(--emerald-text);
  }

  .qc-issues {
    margin: 0;
    padding-left: 16px;
    font-size: 12px;
    color: var(--text-secondary);
    line-height: 1.45;
  }
</style>
