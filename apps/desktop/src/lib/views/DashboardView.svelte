<script lang="ts">
  import { api, isTauriRuntime } from '../api';
  import HeatmapGrid from '../components/HeatmapGrid.svelte';
  import Icon from '../components/Icon.svelte';
  import RetentionChart from '../components/RetentionChart.svelte';
  import TimezoneQuickSelect from '../components/TimezoneQuickSelect.svelte';
  import { i18n } from '../i18n/index.svelte';
  import {
    formatTimezoneCompact,
    formatTimezoneShort,
    getAudienceToLocalHourDelta,
    shiftWeekdayHour,
  } from '../timezones';
  import type {
    AlgorithmReport,
    AnalyticsSyncSummary,
    Platform,
    PlatformCredentialStatus,
  } from '../types';

  interface Props {
    report: AlgorithmReport | null;
    credentials?: PlatformCredentialStatus[];
    loading: boolean;
    loadError: string | null;
    hasConnectedPlatform: boolean;
    ffmpegReady: boolean;
    connectedCount: number;
    totalPlatforms: number;
    aiOrWhisperReady: boolean;
    savingTimezone?: boolean;
    onRefresh: () => Promise<void>;
    onChangeTimezone?: (nextTz: string) => Promise<void>;
    onPickBestSlot: (weekday: number, hour: number) => void;
    onOpenSettings: () => void;
    onOpenAiSettings: () => void;
    onOpenStudio: () => void;
  }

  let {
    report,
    credentials = [],
    loading,
    loadError,
    hasConnectedPlatform,
    ffmpegReady,
    connectedCount,
    totalPlatforms,
    aiOrWhisperReady,
    savingTimezone = false,
    onRefresh,
    onChangeTimezone,
    onPickBestSlot,
    onOpenSettings,
    onOpenAiSettings,
    onOpenStudio,
  }: Props = $props();

  let syncing = $state(false);
  let syncResult = $state.raw<AnalyticsSyncSummary | null>(null);
  let syncError = $state<string | null>(null);
  let selectedTimingMode = $state<'account' | 'industry'>('account');
  let userPickedTimingMode = $state(false);

  let featuredRetention = $derived(
    report?.top_performing.find((v) => v.retention_curve.length >= 2)?.retention_curve ?? [],
  );

  let totalTrackedPosts = $derived(
    report?.platform_summaries.reduce((acc, item) => acc + item.tracked_posts, 0) ?? 0,
  );

  let isColdStart = $derived(totalTrackedPosts === 0);

  let hasAccountHeatmap = $derived.by(() => {
    if (!report) return false;
    if (report.best_slots.length > 0) return true;
    return report.heatmap_wib.some((row) => row.some((v) => v > 0));
  });

  let hasIndustryHeatmap = $derived(
    Boolean(report?.industry_heatmaps && Object.keys(report.industry_heatmaps).length > 0),
  );

  let activeTimingMode = $derived<'account' | 'industry'>(
    userPickedTimingMode
      ? selectedTimingMode
      : hasAccountHeatmap
        ? 'account'
        : hasIndustryHeatmap
          ? 'industry'
          : 'account',
  );

  const AUDIENCE_TZ_STORAGE_KEY = 'kanalcast.industry_audience_tz';

  function readSavedAudienceTz(): string {
    if (typeof window === 'undefined') return '';
    try {
      return window.localStorage.getItem(AUDIENCE_TZ_STORAGE_KEY)?.trim() ?? '';
    } catch {
      return '';
    }
  }

  let audienceTzOverride = $state<string>(readSavedAudienceTz());

  let effectiveAudienceTz = $derived(
    audienceTzOverride || report?.timezone || 'Asia/Jakarta',
  );

  let industryShiftHours = $derived(
    report ? getAudienceToLocalHourDelta(effectiveAudienceTz, report.timezone) : 0,
  );

  let isConvertedAudience = $derived(
    activeTimingMode === 'industry' &&
      Boolean(report) &&
      effectiveAudienceTz !== (report?.timezone ?? 'Asia/Jakarta'),
  );

  function handleAudienceTimezoneChange(nextTz: string) {
    const clean = nextTz.trim();
    const localTz = report?.timezone ?? 'Asia/Jakarta';
    audienceTzOverride = !clean || clean === localTz ? '' : clean;
    if (typeof window !== 'undefined') {
      try {
        if (audienceTzOverride) {
          window.localStorage.setItem(AUDIENCE_TZ_STORAGE_KEY, audienceTzOverride);
        } else {
          window.localStorage.removeItem(AUDIENCE_TZ_STORAGE_KEY);
        }
      } catch {
        // Ignore storage quota or private-mode restrictions.
      }
    }
  }

  let displayedBestSlots = $derived.by(() => {
    if (activeTimingMode !== 'industry') {
      return (report?.best_slots ?? []).map((s) => ({
        ...s,
        audienceWeekday: null as number | null,
        audienceHour: null as number | null,
      }));
    }
    const base = report?.industry_best_slots ?? [];
    if (!isConvertedAudience || industryShiftHours === 0) {
      return base.map((s) => ({
        ...s,
        audienceWeekday: null as number | null,
        audienceHour: null as number | null,
      }));
    }
    return base.map((s) => {
      const shifted = shiftWeekdayHour(s.weekday, s.hour_local, industryShiftHours);
      return {
        ...s,
        weekday: shifted.weekday,
        hour_local: shifted.hour,
        audienceWeekday: s.weekday,
        audienceHour: s.hour_local,
      };
    });
  });

  function setTimingMode(next: 'account' | 'industry') {
    userPickedTimingMode = true;
    selectedTimingMode = next;
  }

  function platformConnMeta(platform: Platform): {
    connected: boolean;
    dot: 'live' | 'warn' | 'idle';
    label: string;
    title: string;
  } {
    const cred = credentials.find((c) => c.platform === platform);
    if (cred?.configured && cred?.has_token) {
      return {
        connected: true,
        dot: 'live',
        label: i18n.t.dashboard.connConnected,
        title: i18n.t.dashboard.connConnectedTitle,
      };
    }
    if (cred?.has_token && !cred?.configured) {
      return {
        connected: false,
        dot: 'warn',
        label: i18n.t.dashboard.connCheckId,
        title: i18n.t.dashboard.connCheckIdTitle,
      };
    }
    if (cred?.configured && !cred?.has_token) {
      return {
        connected: false,
        dot: 'warn',
        label: i18n.t.dashboard.connNeedsLogin,
        title: i18n.t.dashboard.connNeedsLoginTitle,
      };
    }
    return {
      connected: false,
      dot: 'idle',
      label: i18n.t.dashboard.connNotSet,
      title: i18n.t.dashboard.connNotSetTitle,
    };
  }

  async function handleSync() {
    if (!isTauriRuntime()) {
      syncError = i18n.t.studio.errPreviewNoTauri;
      return;
    }
    syncing = true;
    syncError = null;
    try {
      syncResult = await api.syncAnalytics();
      await onRefresh();
    } catch (err) {
      syncError = String(err);
    } finally {
      syncing = false;
    }
  }

  function severityMeta(sev: string): { label: string; cls: string } {
    if (sev === 'good') return { label: i18n.t.dashboard.severityGood, cls: 'tag-accent' };
    if (sev === 'warn') return { label: i18n.t.dashboard.severityWarn, cls: 'tag-danger' };
    if (sev === 'tip') return { label: i18n.t.dashboard.severityTip, cls: 'tag-amber' };
    return { label: i18n.t.dashboard.severityInfo, cls: 'tag-neutral' };
  }
</script>

<div class="dash view-enter">
  <header class="page-head">
    <div>
      <h1 class="page-title">{i18n.t.dashboard.title}</h1>
      <p class="page-subtitle">
        {i18n.t.dashboard.subtitlePrefix}
        <strong>{report ? i18n.dataModeLabel(report.data_mode) : '...'}</strong>
        · {i18n.t.dashboard.timezoneLabel}
        <span class="mono">{report?.timezone ?? 'Asia/Jakarta'}</span>
        {#if report?.generated_at}
          · {i18n.t.dashboard.lastUpdatedLabel}:
          <span class="mono">{i18n.formatDateTime(report.generated_at)}</span>
        {/if}
      </p>
    </div>

    <div class="head-actions">
      {#if onChangeTimezone}
        <TimezoneQuickSelect
          timezone={report?.timezone ?? 'Asia/Jakarta'}
          saving={savingTimezone}
          onChange={onChangeTimezone}
        />
      {/if}
      <button
        type="button"
        class="btn {hasConnectedPlatform ? 'btn-primary' : ''}"
        onclick={handleSync}
        disabled={syncing}
      >
        <Icon name="refresh" size={15} />
        <span>{syncing ? i18n.t.dashboard.syncingBtn : i18n.t.dashboard.syncBtn}</span>
      </button>
    </div>
  </header>

  {#if syncError}
    <div class="banner banner-danger" role="alert">
      <div class="banner-body">
        <Icon name="alert" size={16} />
        <span>{syncError}</span>
      </div>
      <button type="button" class="btn btn-sm btn-ghost" onclick={() => (syncError = null)}>
        <Icon name="close" size={14} />
        <span class="sr-only">{i18n.t.chrome.dismissNotice}</span>
      </button>
    </div>
  {/if}

  {#if syncResult}
    <div class="banner banner-accent" role="status">
      <div>
        {i18n.t.dashboard.syncResultPrefix}
        <strong class="mono">{syncResult.synced_count}</strong>
        {i18n.t.dashboard.syncResultUnit}:
        {#each syncResult.per_platform as [plat, count, err]}
          <span class="mono sync-chip">
            {i18n.platformName(plat)}: {count}{err ? ` (${i18n.t.dashboard.syncSkipped})` : ''}
          </span>
        {/each}
      </div>
    </div>
  {/if}

  {#if loading && !report}
    <section class="panel state-box" aria-live="polite">
      <p class="state-title">{i18n.t.chrome.loadingWorkspace}</p>
    </section>
  {:else if loadError && !report}
    <section class="panel state-box" role="alert">
      <p class="state-title">{i18n.t.chrome.loadErrorPrefix}</p>
      <p class="state-desc mono">{loadError}</p>
      <button type="button" class="btn btn-primary" onclick={onRefresh}>{i18n.t.chrome.retry}</button>
    </section>
  {:else if report}
    <!-- Asymmetric Focal Overview: Health Lead + 4-Platform Telemetry Grid -->
    <section class="overview-grid">
      <div class="panel panel-hero health-panel">
        <div class="health-top">
          <span class="field-label">{i18n.t.dashboard.healthTitle}</span>
          <span class="tag {isColdStart ? 'tag-amber' : report.overall_health_score >= 75 ? 'tag-accent' : 'tag-amber'}">
            {#if isColdStart}
              {i18n.t.dashboard.healthBenchmarkLabel}
            {:else}
              {report.overall_health_score >= 75
                ? i18n.t.dashboard.healthStatusReady
                : i18n.t.dashboard.healthStatusOptimize}
            {/if}
          </span>
        </div>

        {#if isColdStart}
          <div class="benchmark-lead">
            <div class="benchmark-summary">
              <div class="benchmark-meter mono">--<span>/100</span></div>
              <p class="benchmark-note">{i18n.t.dashboard.healthBenchmarkNote}</p>
            </div>

            <div class="quick-start-block">
              <div class="quick-start-label">{i18n.t.dashboard.quickStartHeading}</div>
              <div class="quick-start-grid">
                <div class="quick-step">
                  <div class="quick-step-head">
                    <span class="quick-step-num mono">1</span>
                    <strong class="quick-step-title">{i18n.t.dashboard.stepStudioTitle}</strong>
                    <span class="tag {ffmpegReady ? 'tag-emerald' : 'tag-amber'}">
                      {ffmpegReady ? i18n.t.dashboard.stepReadyTag : i18n.t.chrome.ffmpegCheck}
                    </span>
                  </div>
                  <p class="quick-step-desc">{i18n.t.dashboard.stepStudioDesc}</p>
                  <button type="button" class="btn btn-primary btn-sm" onclick={onOpenStudio}>
                    <Icon name="frame" size={14} />
                    <span>{i18n.t.dashboard.openStudioCta}</span>
                  </button>
                </div>

                <div class="quick-step">
                  <div class="quick-step-head">
                    <span class="quick-step-num mono">2</span>
                    <strong class="quick-step-title">{i18n.t.dashboard.stepAccountsTitle}</strong>
                    <span class="tag {connectedCount > 0 ? 'tag-emerald' : 'tag-neutral'} mono">
                      {connectedCount}/{totalPlatforms}
                    </span>
                  </div>
                  <p class="quick-step-desc">{i18n.t.dashboard.stepAccountsDesc}</p>
                  <button type="button" class="btn btn-sm" onclick={onOpenSettings}>
                    <Icon name="key" size={14} />
                    <span>{i18n.t.dashboard.openSettingsCta}</span>
                  </button>
                </div>

                <div class="quick-step">
                  <div class="quick-step-head">
                    <span class="quick-step-num mono">3</span>
                    <strong class="quick-step-title">{i18n.t.dashboard.stepAiTitle}</strong>
                    <span class="tag {aiOrWhisperReady ? 'tag-emerald' : 'tag-neutral'}">
                      {aiOrWhisperReady
                        ? i18n.t.dashboard.stepReadyTag
                        : i18n.t.dashboard.stepOptionalTag}
                    </span>
                  </div>
                  <p class="quick-step-desc">{i18n.t.dashboard.stepAiDesc}</p>
                  <button type="button" class="btn btn-sm" onclick={onOpenAiSettings}>
                    <Icon name="sliders" size={14} />
                    <span>{i18n.t.dashboard.openAiCta}</span>
                  </button>
                </div>
              </div>
            </div>
          </div>
        {:else}
          <div class="score-display">
            <div class="score-val num">{report.overall_health_score}<span>/100</span></div>
            <div class="score-track" aria-hidden="true">
              <div class="score-fill" style={`width: ${report.overall_health_score}%;`}></div>
            </div>
          </div>
        {/if}
      </div>

      {#if isColdStart}
        <div class="panel platform-strip" aria-label={i18n.t.dashboard.coldStartPlatformsLabel}>
          <span class="strip-label">{i18n.t.dashboard.coldStartPlatformsLabel}:</span>
          <div class="strip-chips">
            {#each report.platform_summaries as ps}
              {@const conn = platformConnMeta(ps.platform)}
              <button
                type="button"
                class="strip-chip {conn.connected ? 'is-connected' : conn.dot === 'warn' ? 'is-warn' : ''}"
                title={conn.title}
                onclick={onOpenSettings}
              >
                <span class="plat-dot {conn.dot}" aria-hidden="true"></span>
                <span>{i18n.platformName(ps.platform)}</span>
                <span class="strip-chip-sub {conn.connected ? 'connected-text' : ''}">{conn.label}</span>
              </button>
            {/each}
          </div>
        </div>
      {:else}
        <div class="platform-grid">
          {#each report.platform_summaries as ps}
            {@const conn = platformConnMeta(ps.platform)}
            <article class="panel platform-card">
              <div class="plat-head">
                <span class="plat-name">{i18n.platformName(ps.platform)}</span>
                <span
                  class="plat-dot {ps.tracked_posts > 0 ? 'live' : conn.dot}"
                  title={conn.title}
                  aria-hidden="true"
                ></span>
              </div>

              {#if ps.tracked_posts > 0}
                <div class="plat-views num">{i18n.formatNumber(ps.total_views)}</div>
                <div class="plat-meta mono">
                  <span>{ps.tracked_posts} {i18n.t.dashboard.postsUnit}</span>
                  <span>{i18n.t.dashboard.engagementShort} {ps.avg_engagement_rate.toFixed(1)}%</span>
                  {#if ps.platform === 'youtube'}
                    <span>{i18n.t.dashboard.retentionShort} {ps.avg_view_percentage.toFixed(1)}%</span>
                  {/if}
                </div>
              {:else}
                <div class="plat-views muted-num num">0</div>
                <div class="plat-empty">
                  {conn.connected ? i18n.t.dashboard.connectedNoPostsYet : i18n.t.dashboard.noChannelDataYet}
                </div>
              {/if}
            </article>
          {/each}
        </div>
      {/if}
    </section>

    <!-- Asymmetric 2-Column Analytics Workspace (5/12 Left + 7/12 Right) -->
    <section class="analytics-bento">
      <div class="bento-col-left">
        <div class="panel">
          <RetentionChart points={featuredRetention} />
        </div>

        <div class="panel">
          <div class="block-head">
            <h2 class="section-title">{i18n.t.dashboard.diagnosticsTitle}</h2>
            <span class="mono count-chip">{report.diagnostics.length}</span>
          </div>

          <div class="diag-list">
            {#each report.diagnostics as rawDiag}
              {@const diag = i18n.localizeDiagnostic(rawDiag)}
              {@const sev = severityMeta(rawDiag.severity)}
              <article class="diag-item">
                <div class="diag-top">
                  <span class="tag {sev.cls}">{sev.label}</span>
                  <strong class="diag-metric">{diag.metric}</strong>
                  {#if rawDiag.platform}
                    <span class="tag tag-neutral">{i18n.platformName(rawDiag.platform)}</span>
                  {/if}
                </div>
                <p class="diag-summary">{diag.summary}</p>
                <p class="diag-action">
                  <span class="action-prefix">{i18n.t.dashboard.actionPrefix}</span>
                  {diag.action}
                </p>
              </article>
            {/each}
          </div>
        </div>
      </div>

      <div class="bento-col-right">
        <div class="panel">
          <HeatmapGrid
            heatmap={report.heatmap_wib}
            platformHeatmaps={report.platform_heatmaps}
            platformSources={report.platform_heatmap_sources}
            industryHeatmaps={report.industry_heatmaps}
            industrySources={report.industry_heatmap_sources}
            mode={activeTimingMode}
            onChangeMode={setTimingMode}
            audienceTimezone={effectiveAudienceTz}
            onChangeAudienceTimezone={handleAudienceTimezoneChange}
            igRealtimeUpdatedAt={report.instagram_online_updated_at}
            timezone={report.timezone}
            {savingTimezone}
            {onChangeTimezone}
            onSelectSlot={onPickBestSlot}
          />
        </div>

        <div class="panel">
          <div class="block-head">
            <h2 class="section-title">{i18n.t.dashboard.bestSlotsTitle}</h2>
            <div class="slot-head-chips">
              {#if hasIndustryHeatmap}
                <span class="tag {activeTimingMode === 'industry' ? 'tag-amber' : 'tag-emerald'}">
                  {activeTimingMode === 'industry'
                    ? i18n.t.heatmap.modeIndustryBtn
                    : i18n.t.heatmap.modeAccountBtn}
                </span>
              {/if}
              <span class="mono count-chip">{formatTimezoneCompact(report.timezone)}</span>
            </div>
          </div>

          {#if displayedBestSlots.length > 0}
            <div class="slot-list">
              {#each displayedBestSlots as s}
                <div class="slot-row">
                  <div class="slot-main">
                    <div class="slot-top">
                      <span class="tag tag-accent">{i18n.platformName(s.platform)}</span>
                      <strong class="slot-time">
                        {i18n.weekdayLabel(s.weekday)}, {String(s.hour_local).padStart(2, '0')}:00
                      </strong>
                      {#if s.audienceWeekday !== null && s.audienceHour !== null}
                        <span class="slot-aud-equiv mono">
                          (= {i18n.weekdayLabel(s.audienceWeekday, true)} {String(s.audienceHour).padStart(2, '0')}:00 {formatTimezoneShort(effectiveAudienceTz)})
                        </span>
                      {/if}
                    </div>
                    <div class="slot-src">{i18n.slotSourceLabel(s.source)}</div>
                  </div>

                  <div class="slot-right">
                    <div class="slot-score mono" title={i18n.t.dashboard.slotScoreLabel}>
                      {Math.round(s.score)}
                    </div>
                    <button
                      type="button"
                      class="btn btn-sm"
                      onclick={() => onPickBestSlot(s.weekday, s.hour_local)}
                    >
                      {i18n.t.dashboard.useSlotBtn}
                    </button>
                  </div>
                </div>
              {/each}
            </div>
          {:else}
            <div class="slot-empty" role="status">
              <div class="slot-empty-head">
                <Icon name="clock" size={16} />
                <strong>{i18n.t.dashboard.bestSlotsEmptyTitle}</strong>
              </div>
              <p class="slot-empty-body">{i18n.t.dashboard.bestSlotsEmptyBody}</p>
              {#if hasIndustryHeatmap && activeTimingMode === 'account'}
                <div class="slot-empty-actions">
                  <button
                    type="button"
                    class="btn btn-sm"
                    onclick={() => setTimingMode('industry')}
                  >
                    {i18n.t.heatmap.switchToIndustryBtn}
                  </button>
                </div>
              {/if}
            </div>
          {/if}
        </div>
      </div>
    </section>

    {#if report.top_performing.length > 0}
      <section class="panel">
        <div class="block-head">
          <h2 class="section-title">{i18n.t.dashboard.topVideosTitle}</h2>
          <span class="mono count-chip">{report.top_performing.length}</span>
        </div>
        <div class="top-table-scroll">
          <table class="top-tbl">
            <thead>
              <tr>
                <th>{i18n.t.calendar.colPlatform}</th>
                <th>{i18n.t.dashboard.topColVideo}</th>
                <th>{i18n.t.dashboard.topColViews}</th>
                <th>{i18n.t.dashboard.topColEng}</th>
                <th>{i18n.t.dashboard.topColRet}</th>
                <th>{i18n.t.dashboard.topColPublished}</th>
              </tr>
            </thead>
            <tbody>
              {#each report.top_performing as v (v.id)}
                {@const eng =
                  v.views > 0
                    ? (((v.likes + v.comments + v.shares + v.saves) / v.views) * 100).toFixed(1)
                    : '0.0'}
                <tr>
                  <td><span class="tag tag-neutral">{i18n.platformName(v.platform)}</span></td>
                  <td class="top-title">{v.title}</td>
                  <td class="mono">{i18n.formatNumber(v.views)}</td>
                  <td class="mono">{eng}%</td>
                  <td class="mono">
                    {v.avg_view_percentage > 0 ? `${v.avg_view_percentage.toFixed(1)}%` : '-'}
                  </td>
                  <td class="mono nowrap">{i18n.formatDateTime(v.published_at)}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      </section>
    {/if}
  {:else}
    <section class="panel state-box">
      <h2 class="state-title">{i18n.t.dashboard.emptyTitle}</h2>
      <p class="state-desc">{i18n.t.dashboard.emptyBody}</p>
      <button type="button" class="btn btn-primary" onclick={onOpenSettings}>
        {i18n.t.dashboard.openSettingsCta}
      </button>
    </section>
  {/if}
</div>

<style>
  .dash {
    display: flex;
    flex-direction: column;
    gap: 18px;
    min-width: 0;
  }

  .head-actions {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
    max-width: 100%;
  }

  .banner-body {
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }

  .sync-chip {
    display: inline-block;
    margin-left: 10px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .overview-grid {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .health-panel {
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    gap: 12px;
    border-color: var(--accent-border);
  }

  .health-top {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .health-top .field-label {
    margin: 0;
  }

  .benchmark-lead {
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: 14px;
  }

  .benchmark-summary {
    display: flex;
    align-items: baseline;
    flex-wrap: wrap;
    gap: 10px 18px;
  }

  .quick-start-block {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding-top: 12px;
    border-top: 1px solid var(--border);
  }

  .quick-start-label {
    font-size: 12px;
    font-weight: 700;
    color: var(--text-secondary);
  }

  .quick-start-grid {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 10px;
  }

  .quick-step {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 8px;
    padding: 12px 13px;
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    border: 1px solid var(--border);
  }

  .quick-step-head {
    display: flex;
    align-items: center;
    gap: 7px;
    width: 100%;
    flex-wrap: wrap;
  }

  .quick-step-num {
    width: 20px;
    height: 20px;
    border-radius: 50%;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    color: var(--text-secondary);
    font-size: 11px;
    font-weight: 700;
    display: grid;
    place-items: center;
    flex-shrink: 0;
  }

  .quick-step-title {
    font-size: 13px;
    font-weight: 700;
    color: var(--text);
    flex: 1;
    min-width: 0;
  }

  .quick-step-desc {
    margin: 0;
    font-size: 12px;
    color: var(--text-muted);
    line-height: 1.45;
    flex: 1;
  }

  .benchmark-meter {
    font-size: 34px;
    font-weight: 700;
    line-height: 1;
    color: var(--text-muted);
  }

  .benchmark-meter span {
    font-size: 15px;
    font-weight: 500;
    margin-left: 2px;
  }

  .benchmark-note {
    margin: 0;
    font-size: 12.5px;
    color: var(--text-muted);
    line-height: 1.45;
  }

  .score-display {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .score-val {
    font-size: 40px;
    font-weight: 800;
    line-height: 1;
    color: var(--accent);
    letter-spacing: -0.03em;
  }

  .score-val span {
    font-size: 16px;
    color: var(--text-muted);
    font-weight: 600;
    margin-left: 2px;
  }

  .score-track {
    width: 100%;
    height: 7px;
    border-radius: 999px;
    background: var(--bg-inset);
    border: 1px solid var(--border);
    overflow: hidden;
  }

  .score-fill {
    height: 100%;
    border-radius: 999px;
    background: var(--accent);
  }

  .platform-grid {
    display: grid;
    grid-template-columns: repeat(5, minmax(0, 1fr));
    gap: 12px;
  }

  .platform-card {
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    gap: 6px;
    padding: 15px 16px;
  }

  .plat-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 8px;
  }

  .plat-name {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .plat-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    flex-shrink: 0;
  }

  .plat-dot.live {
    background: var(--emerald);
  }

  .plat-dot.warn {
    background: var(--amber);
  }

  .plat-dot.idle {
    background: var(--border-strong);
  }

  .plat-views {
    font-size: 24px;
    font-weight: 700;
    letter-spacing: -0.02em;
    line-height: 1.15;
  }

  .muted-num {
    color: var(--text-muted);
  }

  .plat-meta {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 10px;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .plat-empty {
    font-size: 12px;
    color: var(--text-muted);
  }

  .platform-strip {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 10px 14px;
    padding: 11px 16px;
  }

  .strip-label {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-muted);
    white-space: nowrap;
  }

  .strip-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    flex: 1;
  }

  .strip-chip {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    min-height: 32px;
    padding: 4px 10px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border);
    background: var(--bg-inset);
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 600;
    transition: border-color 140ms ease, color 140ms ease, background-color 140ms ease;
  }

  .strip-chip:hover {
    border-color: var(--accent-border);
    background: var(--bg-hover);
    color: var(--text);
  }

  .strip-chip.is-connected {
    border-color: var(--emerald-border);
    background: var(--emerald-soft);
    color: var(--emerald-text);
  }

  .strip-chip.is-warn {
    border-color: var(--amber-border);
    background: var(--amber-soft);
    color: var(--text);
  }

  .strip-chip-sub {
    font-size: 11px;
    color: var(--text-muted);
  }

  .strip-chip-sub.connected-text {
    color: var(--emerald-text);
    font-weight: 700;
  }

  .slot-head-chips {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .slot-empty-actions {
    margin-top: 4px;
  }

  .analytics-bento {
    display: grid;
    grid-template-columns: minmax(0, 5fr) minmax(0, 7fr);
    gap: 16px;
    align-items: start;
  }

  .bento-col-left,
  .bento-col-right {
    display: flex;
    flex-direction: column;
    gap: 16px;
    min-width: 0;
  }

  .block-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 8px;
    margin-bottom: 14px;
  }

  .count-chip {
    font-size: 11.5px;
    color: var(--text-muted);
    background: var(--bg-inset);
    border: 1px solid var(--border);
    padding: 2px 8px;
    border-radius: var(--radius-sm);
  }

  .diag-list,
  .slot-list {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .diag-item {
    padding: 13px 14px;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .diag-top {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 7px;
  }

  .diag-metric {
    font-size: 13.5px;
    font-weight: 700;
  }

  .diag-summary {
    margin: 0;
    font-size: 13px;
    color: var(--text-secondary);
    line-height: 1.5;
  }

  .diag-action {
    margin: 0;
    font-size: 12.5px;
    color: var(--accent);
    line-height: 1.45;
  }

  .action-prefix {
    font-weight: 700;
  }

  .slot-row {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    padding: 11px 13px;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--bg-inset);
  }

  .slot-main {
    min-width: 0;
  }

  .slot-top {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }

  .slot-time {
    font-size: 13.5px;
  }

  .slot-aud-equiv {
    font-size: 11px;
    color: var(--amber);
    font-weight: 600;
  }

  .slot-src {
    font-size: 12px;
    color: var(--text-muted);
    margin-top: 3px;
  }

  .slot-right {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-shrink: 0;
  }

  .slot-score {
    font-size: 14px;
    font-weight: 700;
    color: var(--emerald-text);
    min-width: 28px;
    text-align: right;
  }

  .slot-empty {
    padding: 16px;
    border: 1px dashed var(--border-strong);
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .slot-empty-head {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 13.5px;
    color: var(--text);
  }

  .slot-empty-body {
    margin: 0;
    font-size: 12.5px;
    line-height: 1.5;
    color: var(--text-secondary);
  }

  .state-box {
    text-align: center;
    padding: 40px 24px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
  }

  .state-title {
    margin: 0;
    font-size: 16px;
    font-weight: 700;
  }

  .state-desc {
    margin: 0;
    color: var(--text-muted);
    max-width: 48ch;
  }

  .top-table-scroll {
    width: 100%;
    overflow-x: auto;
  }

  .top-tbl {
    width: 100%;
    border-collapse: collapse;
    min-width: 600px;
  }

  .top-tbl th,
  .top-tbl td {
    text-align: left;
    padding: 10px;
    border-bottom: 1px solid var(--border);
    font-size: 13px;
  }

  .top-tbl th {
    font-size: 12px;
    color: var(--text-muted);
    font-weight: 600;
  }

  .top-title {
    font-weight: 600;
    color: var(--text);
  }

  .nowrap {
    white-space: nowrap;
  }

  @media (max-width: 1120px) {
    .quick-start-grid {
      grid-template-columns: minmax(0, 1fr);
    }
    .platform-grid {
      grid-template-columns: repeat(auto-fit, minmax(175px, 1fr));
    }
    .analytics-bento {
      grid-template-columns: minmax(0, 1fr);
    }
  }

  @media (max-width: 600px) {
    .platform-grid {
      grid-template-columns: minmax(0, 1fr);
    }
    .slot-row {
      flex-direction: column;
      align-items: stretch;
    }
    .slot-right {
      justify-content: space-between;
    }
  }
</style>
