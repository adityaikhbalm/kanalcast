<script lang="ts">
  import { onMount } from 'svelte';
  import {
    api,
    buildBrowserPreviewTrendRadar,
    formatDuration,
    isTauriRuntime,
    openExternalUrl,
  } from '../api';
  import FloatingToast from '../components/FloatingToast.svelte';
  import Icon from '../components/Icon.svelte';
  import { i18n } from '../i18n/index.svelte';
  import type { AppConfig, TrendRadarReport, TrendingVideo } from '../types';

  interface Props {
    config: AppConfig | null;
    onOpenSettings: () => void;
    onUseIdeaInStudio: (titleHint: string, isShort: boolean) => void;
  }

  let { config, onOpenSettings, onUseIdeaInStudio }: Props = $props();

  let region = $state('ID');
  let categoryId = $state('0');
  let formatFilter = $state<'all' | 'shorts' | 'long'>('all');
  let keywordFilter = $state<string | null>(null);
  let initializedFromConfig = $state(false);

  let report = $state.raw<TrendRadarReport | null>(null);
  let loading = $state(false);
  let analyzingAi = $state(false);
  let errMsg = $state<string | null>(null);
  let failedThumbs = $state<Record<string, boolean>>({});
  let toast = $state<{ kind: 'ok' | 'err'; text: string } | null>(null);
  let refreshSeq = 0;

  $effect(() => {
    if (!initializedFromConfig && config) {
      region = config.trend_default_region || 'ID';
      initializedFromConfig = true;
    }
  });

  const regions = [
    { code: 'ID', label: 'Indonesia (ID)' },
    { code: 'US', label: 'United States (US)' },
    { code: 'SG', label: 'Singapore (SG)' },
    { code: 'MY', label: 'Malaysia (MY)' },
    { code: 'JP', label: 'Japan (JP)' },
    { code: 'KR', label: 'South Korea (KR)' },
    { code: 'GB', label: 'United Kingdom (GB)' },
    { code: 'AU', label: 'Australia (AU)' },
    { code: 'IN', label: 'India (IN)' },
  ];

  const categories = [
    { id: '0', idLabel: 'Semua Kategori', enLabel: 'All Categories' },
    { id: '27', idLabel: '27 - Edukasi', enLabel: '27 - Education' },
    { id: '28', idLabel: '28 - Sains & Teknologi', enLabel: '28 - Science & Tech' },
    { id: '24', idLabel: '24 - Hiburan', enLabel: '24 - Entertainment' },
    { id: '20', idLabel: '20 - Game', enLabel: '20 - Gaming' },
    { id: '26', idLabel: '26 - Panduan & Gaya', enLabel: '26 - Howto & Style' },
    { id: '1', idLabel: '1 - Film & Animasi', enLabel: '1 - Film & Animation' },
    { id: '10', idLabel: '10 - Musik', enLabel: '10 - Music' },
    { id: '25', idLabel: '25 - Berita & Politik', enLabel: '25 - News & Politics' },
  ];

  let visibleVideos = $derived.by(() => {
    const list = report?.videos ?? [];
    return list.filter((v) => {
      if (formatFilter === 'shorts' && !v.is_short) return false;
      if (formatFilter === 'long' && v.is_short) return false;
      if (keywordFilter) {
        const kw = keywordFilter.toLowerCase();
        const inTitle = v.title.toLowerCase().includes(kw);
        const inTags = v.tags.some((t) => t.toLowerCase().includes(kw));
        if (!inTitle && !inTags) return false;
      }
      return true;
    });
  });

  async function refreshTrends() {
    const seq = ++refreshSeq;
    loading = true;
    errMsg = null;
    keywordFilter = null;
    failedThumbs = {};
    if (!isTauriRuntime()) {
      const next = buildBrowserPreviewTrendRadar(region, categoryId);
      if (seq === refreshSeq) {
        report = next;
        loading = false;
      }
      return;
    }
    try {
      const fetched = await api.fetchTrendRadar(
        region,
        categoryId === '0' ? undefined : categoryId,
        30,
      );
      if (seq !== refreshSeq) return;
      report = fetched;
    } catch (e) {
      if (seq === refreshSeq) {
        errMsg = String(e);
      }
    } finally {
      if (seq === refreshSeq) {
        loading = false;
      }
    }
  }

  async function runAiTrendAnalysis() {
    const targetReport = report;
    if (!targetReport) return;
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const seq = refreshSeq;
    const fetchedAt = targetReport.fetched_at;
    analyzingAi = true;
    errMsg = null;
    try {
      const insight = await api.analyzeTrendsAi(targetReport);
      if (seq === refreshSeq && report?.fetched_at === fetchedAt) {
        report = { ...report, ai_insight: insight };
      }
    } catch (e) {
      if (seq === refreshSeq) {
        toast = { kind: 'err', text: String(e) };
      }
    } finally {
      if (seq === refreshSeq) {
        analyzingAi = false;
      }
    }
  }

  async function openVideo(v: TrendingVideo) {
    const safeId = encodeURIComponent(v.video_id);
    const url = v.is_short
      ? `https://www.youtube.com/shorts/${safeId}`
      : `https://www.youtube.com/watch?v=${safeId}`;
    try {
      await openExternalUrl(url);
    } catch (e) {
      toast = { kind: 'err', text: String(e) };
    }
  }

  onMount(() => {
    void refreshTrends();
  });
</script>

<div class="trends view-enter">
  <header class="page-head">
    <div>
      <h1 class="page-title">{i18n.t.trends.title}</h1>
      <p class="page-subtitle">
        {i18n.t.trends.subtitle}
        {#if report}
          · {i18n.t.trends.lastFetchedLabel}:
          <span class="mono">{i18n.formatDateTime(report.fetched_at)}</span>
        {/if}
      </p>
    </div>

    <div class="head-actions">
      <button
        type="button"
        class="btn"
        onclick={() => void runAiTrendAnalysis()}
        disabled={!report || analyzingAi || loading}
      >
        <Icon name="pulse" size={14} />
        <span>{analyzingAi ? i18n.t.trends.analyzingAiBtn : i18n.t.trends.analyzeAiBtn}</span>
      </button>
      <button
        type="button"
        class="btn btn-primary"
        onclick={() => void refreshTrends()}
        disabled={loading}
      >
        <Icon name="refresh" size={14} />
        <span>{loading ? i18n.t.trends.refreshingBtn : i18n.t.trends.refreshBtn}</span>
      </button>
    </div>
  </header>

  {#if report?.source === 'browser_preview_sample'}
    <div class="banner banner-amber" role="status">
      <div class="inline-row">
        <Icon name="alert" size={15} />
        <span>{i18n.t.trends.previewNote}</span>
      </div>
    </div>
  {:else if report?.source === 'youtube_category_rising_7d'}
    <div class="banner banner-accent" role="status">
      <div class="inline-row">
        <Icon name="info" size={15} />
        <span>{i18n.t.trends.sourceCategoryRising7d}</span>
      </div>
    </div>
  {/if}

  <!-- Filter & Refresh Controls -->
  <section class="panel controls-panel">
    <div class="controls-grid">
      <div>
        <label class="field-label" for="trend-region">{i18n.t.trends.regionLabel}</label>
        <select
          id="trend-region"
          class="select"
          bind:value={region}
          onchange={() => void refreshTrends()}
        >
          {#each regions as r}
            <option value={r.code}>{r.label}</option>
          {/each}
        </select>
      </div>
      <div>
        <label class="field-label" for="trend-cat">{i18n.t.trends.categoryLabel}</label>
        <select
          id="trend-cat"
          class="select"
          bind:value={categoryId}
          onchange={() => void refreshTrends()}
        >
          {#each categories as c}
            <option value={c.id}>{i18n.locale === 'id' ? c.idLabel : c.enLabel}</option>
          {/each}
        </select>
      </div>
      <div class="format-group">
        <span class="field-label">{i18n.t.trends.kpiFormatDominance}</span>
        <div class="format-pills" role="group" aria-label={i18n.t.trends.kpiFormatDominance}>
          <button
            type="button"
            class="pill-btn {formatFilter === 'all' ? 'active' : ''}"
            aria-pressed={formatFilter === 'all'}
            onclick={() => (formatFilter = 'all')}
          >
            {i18n.t.trends.formatAll}
          </button>
          <button
            type="button"
            class="pill-btn {formatFilter === 'shorts' ? 'active' : ''}"
            aria-pressed={formatFilter === 'shorts'}
            onclick={() => (formatFilter = 'shorts')}
          >
            {i18n.t.trends.formatShorts}
          </button>
          <button
            type="button"
            class="pill-btn {formatFilter === 'long' ? 'active' : ''}"
            aria-pressed={formatFilter === 'long'}
            onclick={() => (formatFilter = 'long')}
          >
            {i18n.t.trends.formatLong}
          </button>
        </div>
      </div>
    </div>
  </section>

  {#if errMsg}
    <section class="panel state-box" role="alert">
      <div class="state-title">{errMsg}</div>
      <p class="state-desc">{i18n.t.trends.emptyBody}</p>
      <div class="state-actions">
        <button type="button" class="btn btn-primary btn-sm" onclick={onOpenSettings}>
          <Icon name="key" size={14} />
          <span>{i18n.t.dashboard.openSettingsCta}</span>
        </button>
        <button type="button" class="btn btn-sm" onclick={() => void refreshTrends()}>
          {i18n.t.trends.refreshBtn}
        </button>
      </div>
    </section>
  {:else if report}
    <!-- KPI Breakdown Strip -->
    <section class="kpi-grid">
      <article class="panel kpi-card">
        <span class="kpi-label">{i18n.t.trends.kpiFormatDominance}</span>
        <strong class="kpi-val num">
          {report.breakdown.shorts_share_pct.toFixed(0)}%
          <span class="kpi-unit">Shorts</span>
        </strong>
        <span class="kpi-sub mono">
          {report.breakdown.shorts_count} Shorts · {report.breakdown.longform_count} Long-Form
        </span>
      </article>

      <article class="panel kpi-card">
        <span class="kpi-label">{i18n.t.trends.kpiAvgVelocity}</span>
        <strong class="kpi-val accent num">
          {i18n.formatNumber(Math.round(report.breakdown.avg_views_per_hour))}
        </strong>
        <span class="kpi-sub mono">{i18n.t.trends.viewsPerHourUnit}</span>
      </article>

      <article class="panel kpi-card">
        <span class="kpi-label">{i18n.t.trends.kpiAvgDuration}</span>
        <strong class="kpi-val num">
          {formatDuration(report.breakdown.avg_short_duration_sec)}
          <span class="kpi-unit">/ {formatDuration(report.breakdown.avg_long_duration_sec)}</span>
        </strong>
        <span class="kpi-sub mono">Shorts / Long-Form</span>
      </article>

      <article class="panel kpi-card">
        <span class="kpi-label">{i18n.t.trends.kpiPeakHours}</span>
        <div class="hour-chips">
          {#each report.breakdown.peak_publish_hours.slice(0, 4) as [hr, cnt]}
            <span class="tag tag-accent mono">
              {String(hr).padStart(2, '0')}:00 ({cnt})
            </span>
          {/each}
        </div>
      </article>
    </section>

    {#if report.breakdown.top_keywords.length > 0}
      <section class="panel kw-panel">
        <div class="block-head">
          <h2 class="section-title">{i18n.t.trends.keywordsHeading}</h2>
          {#if keywordFilter}
            <button type="button" class="btn btn-sm" onclick={() => (keywordFilter = null)}>
              {i18n.t.trends.clearFilterBtn}
            </button>
          {/if}
        </div>
        <div class="kw-row">
          {#each report.breakdown.top_keywords as [kw, cnt]}
            <button
              type="button"
              class="kw-chip {keywordFilter === kw ? 'active' : ''}"
              aria-pressed={keywordFilter === kw}
              onclick={() => (keywordFilter = keywordFilter === kw ? null : kw)}
            >
              <span>{kw}</span>
              <span class="mono kw-cnt">{cnt}</span>
            </button>
          {/each}
        </div>
      </section>
    {/if}

    {#if report.ai_insight}
      <section class="panel ai-panel">
        <div class="block-head">
          <h2 class="section-title">{i18n.t.trends.aiInsightHeading}</h2>
          <span class="tag tag-accent">AI</span>
        </div>
        <div class="ai-insight-text">{report.ai_insight}</div>
      </section>
    {/if}

    <!-- Trending Videos List -->
    {#if visibleVideos.length === 0 && report.videos.length > 0}
      <section class="panel state-box">
        <h2 class="state-title">{i18n.t.trends.filteredEmptyTitle}</h2>
        <button
          type="button"
          class="btn btn-sm"
          onclick={() => {
            formatFilter = 'all';
            keywordFilter = null;
          }}
        >
          {i18n.t.trends.resetFiltersBtn}
        </button>
      </section>
    {:else}
      <section class="video-grid">
      {#each visibleVideos as v, idx (v.video_id)}
        <article class="panel video-card">
          <div class="video-thumb-wrap">
            {#if v.thumbnail_url && !failedThumbs[v.video_id]}
              <img
                src={v.thumbnail_url}
                alt={v.title}
                width="320"
                height="180"
                loading="lazy"
                referrerpolicy="no-referrer"
                class="video-thumb"
                onerror={() => {
                  failedThumbs = { ...failedThumbs, [v.video_id]: true };
                }}
              />
            {:else}
              <div class="video-thumb-fallback">
                <Icon name="trend" size={24} />
                <span class="mono">#{idx + 1}</span>
              </div>
            {/if}
            <span class="dur-badge mono">{formatDuration(v.duration_sec)}</span>
            <span class="rank-badge mono">#{idx + 1}</span>
          </div>

          <div class="video-body">
            <div class="video-tags-row">
              <span class="tag {v.is_short ? 'tag-accent' : 'tag-neutral'}">
                {v.is_short ? 'SHORTS' : 'LONG-FORM'}
              </span>
              <span class="tag tag-amber mono">
                {i18n.formatNumber(Math.round(v.views_per_hour))} {i18n.t.trends.viewsPerHourUnit}
              </span>
            </div>

            <h3 class="video-title">{v.title}</h3>
            <div class="video-channel">{v.channel_title}</div>

            <div class="video-metrics mono">
              <span>{i18n.formatNumber(v.views)} {i18n.t.chrome.viewsUnit}</span>
              <span>Eng {v.engagement_rate.toFixed(1)}%</span>
              <span>{i18n.formatDateTime(v.published_at)}</span>
            </div>

            <div class="video-actions">
              <button
                type="button"
                class="btn btn-primary btn-sm"
                onclick={() => onUseIdeaInStudio(v.title, v.is_short)}
              >
                <Icon name="frame" size={13} />
                <span>{i18n.t.trends.useIdeaBtn}</span>
              </button>
              <button type="button" class="btn btn-sm" onclick={() => void openVideo(v)}>
                <Icon name="external" size={13} />
                <span>{i18n.t.trends.openYoutubeBtn}</span>
              </button>
            </div>
          </div>
        </article>
      {/each}
      </section>
    {/if}
  {:else}
    <section class="panel state-box">
      <h2 class="state-title">{i18n.t.trends.emptyTitle}</h2>
      <p class="state-desc">{i18n.t.trends.emptyBody}</p>
    </section>
  {/if}

  {#if toast}
    <FloatingToast kind={toast.kind} text={toast.text} onDismiss={() => (toast = null)} />
  {/if}
</div>

<style>
  .trends {
    display: flex;
    flex-direction: column;
    gap: 16px;
    min-width: 0;
  }

  .head-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .inline-row {
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }

  .controls-grid {
    display: grid;
    grid-template-columns: minmax(160px, 0.85fr) minmax(185px, 1fr) auto;
    gap: 12px;
    align-items: end;
  }

  .format-pills {
    display: flex;
    flex-wrap: nowrap;
    gap: 6px;
  }

  .pill-btn {
    min-height: 40px;
    padding: 6px 11px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border-strong);
    background: var(--bg-inset);
    color: var(--text-secondary);
    font-size: 12.5px;
    font-weight: 600;
    white-space: nowrap;
    transition: background-color 140ms ease, border-color 140ms ease, color 140ms ease;
  }

  .pill-btn:hover {
    color: var(--text);
    border-color: var(--accent);
  }

  .pill-btn.active {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--accent-ink);
    font-weight: 700;
  }

  .kpi-grid {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 12px;
  }

  .kpi-card {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 15px 16px;
  }

  .kpi-label {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-muted);
  }

  .kpi-val {
    font-size: 23px;
    font-weight: 800;
    line-height: 1.15;
    letter-spacing: -0.02em;
  }

  .kpi-val.accent {
    color: var(--accent-text);
  }

  .kpi-unit {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-muted);
  }

  .kpi-sub {
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .hour-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
    margin-top: 2px;
  }

  .block-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 8px;
    margin-bottom: 10px;
  }

  .kw-row {
    display: flex;
    flex-wrap: wrap;
    gap: 7px;
  }

  .kw-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 34px;
    padding: 4px 10px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border);
    background: var(--bg-inset);
    color: var(--text-secondary);
    font-size: 12.5px;
    font-weight: 600;
  }

  .kw-chip:hover {
    border-color: var(--accent);
    color: var(--text);
  }

  .kw-chip.active {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--accent-ink);
  }

  .kw-chip.active .kw-cnt {
    color: var(--accent-ink);
    opacity: 0.85;
  }

  .kw-cnt {
    font-size: 11px;
    color: var(--text-muted);
  }

  .ai-panel {
    border-color: var(--accent-border);
  }

  .ai-insight-text {
    white-space: pre-wrap;
    font-size: 13.5px;
    line-height: 1.6;
    color: var(--text-secondary);
  }

  .video-grid {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 14px;
  }

  .video-card {
    display: flex;
    flex-direction: column;
    padding: 0;
    overflow: hidden;
  }

  .video-thumb-wrap {
    position: relative;
    aspect-ratio: 16 / 9;
    background: var(--bg-inset);
    overflow: hidden;
  }

  .video-thumb {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .video-thumb-fallback {
    width: 100%;
    height: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 6px;
    color: var(--accent);
  }

  .dur-badge {
    position: absolute;
    right: 8px;
    bottom: 8px;
    padding: 2px 6px;
    border-radius: 4px;
    background: rgba(11, 13, 18, 0.88);
    color: #f4f6fa;
    font-size: 11px;
    font-weight: 600;
  }

  .rank-badge {
    position: absolute;
    left: 8px;
    top: 8px;
    padding: 2px 7px;
    border-radius: 4px;
    background: var(--accent);
    color: var(--accent-ink);
    font-size: 11px;
    font-weight: 700;
  }

  .video-body {
    padding: 14px 15px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    flex: 1;
  }

  .video-tags-row {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .video-title {
    margin: 0;
    font-size: 14px;
    font-weight: 700;
    line-height: 1.35;
    color: var(--text);
    display: -webkit-box;
    line-clamp: 2;
    -webkit-line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  .video-channel {
    font-size: 12px;
    color: var(--text-muted);
  }

  .video-metrics {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 10px;
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .video-actions {
    margin-top: auto;
    padding-top: 8px;
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .state-box {
    text-align: center;
    padding: 36px 20px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
  }

  .state-title {
    margin: 0;
    font-size: 15px;
    font-weight: 700;
  }

  .state-desc {
    margin: 0;
    color: var(--text-muted);
    max-width: 54ch;
    font-size: 13px;
  }

  .state-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 4px;
  }

  @media (max-width: 1160px) {
    .controls-grid {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
    .format-group {
      grid-column: 1 / -1;
    }
    .format-pills {
      flex-wrap: wrap;
    }
    .kpi-grid {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
    .video-grid {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }

  @media (max-width: 680px) {
    .controls-grid,
    .kpi-grid,
    .video-grid {
      grid-template-columns: minmax(0, 1fr);
    }
    .format-pills {
      flex-wrap: wrap;
    }
  }
</style>
