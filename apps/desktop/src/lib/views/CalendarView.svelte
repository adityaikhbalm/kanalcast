<script lang="ts">
  import { api, isTauriRuntime, openExternalUrl, saveLogExportDialog } from '../api';
  import {
    buildMonthCalendarCells,
    buildWeekCalendarDays,
    computeCalendarStats,
    computeDropRescheduleIso,
    detectScheduleConflicts,
    filterCalendarJobs,
    groupJobsByLocalDay,
    isJobDraggable,
    jobDisplayTitle,
    localDateKey,
    projectColorHue,
    startOfIsoWeek,
    statusTagClass,
    type CalendarStatusFilter,
  } from '../calendarModel';
  import CalendarGridPanel from '../components/calendar/CalendarGridPanel.svelte';
  import JobInspectModal from '../components/calendar/JobInspectModal.svelte';
  import FloatingToast from '../components/FloatingToast.svelte';
  import Icon from '../components/Icon.svelte';
  import { i18n } from '../i18n/index.svelte';
  import { formatDatetimeLocal } from '../timezones';
  import type { JobStatus, QueueRunSummary, ScheduledJob } from '../types';

  interface Props {
    jobs: ScheduledJob[];
    onRefresh: () => Promise<void>;
    onOpenStudio: () => void;
    onScheduleDate?: (dateKey: string) => void;
    onOpenSettings?: (subTab: 'accounts' | 'advanced') => void;
  }

  let { jobs, onRefresh, onOpenStudio, onScheduleDate, onOpenSettings }: Props = $props();

  const JOBS_PER_PAGE = 50;
  const filterKeys = [
    'all',
    'youtube',
    'youtube_shorts',
    'instagram',
    'tiktok',
    'facebook',
    'threads',
  ] as const;

  let viewMode = $state<'list' | 'week' | 'calendar'>('list');
  let filterPlatform = $state<string>('all');
  let filterStatus = $state<CalendarStatusFilter>('all');
  let selectedDateKey = $state<string | null>(null);
  let currentMonthDate = $state.raw(new Date(new Date().getFullYear(), new Date().getMonth(), 1));
  let currentWeekStart = $state.raw(startOfIsoWeek(new Date()));
  let exportingLogs = $state(false);
  let inspectedJob = $state.raw<ScheduledJob | null>(null);
  let jobsPage = $state(0);

  let running = $state(false);
  let retryingId = $state<string | null>(null);
  let reschedulingId = $state<string | null>(null);
  let rescheduleValue = $state('');
  let savingReschedule = $state(false);
  let confirmingCancelId = $state<string | null>(null);
  let confirmingDeleteId = $state<string | null>(null);
  let runSummary = $state.raw<QueueRunSummary | null>(null);
  let toast = $state<{ kind: 'ok' | 'err'; text: string } | null>(null);

  let nowDateKey = $state(localDateKey(new Date()));
  let todayKey = $derived(nowDateKey);

  let baseFilteredJobs = $derived(filterCalendarJobs(jobs, filterPlatform, filterStatus));
  let jobsByDay = $derived(groupJobsByLocalDay(baseFilteredJobs));
  let filteredJobs = $derived(
    selectedDateKey ? (jobsByDay[selectedDateKey] ?? []) : baseFilteredJobs,
  );
  let totalJobPages = $derived(Math.max(1, Math.ceil(filteredJobs.length / JOBS_PER_PAGE)));
  let clampedJobPage = $derived(Math.min(jobsPage, totalJobPages - 1));
  let pagedFilteredJobs = $derived(
    filteredJobs.slice(clampedJobPage * JOBS_PER_PAGE, (clampedJobPage + 1) * JOBS_PER_PAGE),
  );

  let statsAndCounts = $derived(computeCalendarStats(jobs));
  let stats = $derived(statsAndCounts.stats);
  let conflictJobIds = $derived(detectScheduleConflicts(jobs));
  let selectedDateIsPast = $derived(selectedDateKey !== null && selectedDateKey < todayKey);

  let monthTitle = $derived(
    currentMonthDate.toLocaleDateString(i18n.bcp47, { month: 'long', year: 'numeric' }),
  );
  let calendarCells = $derived(buildMonthCalendarCells(currentMonthDate, todayKey, jobsByDay));
  let weekDays = $derived(
    buildWeekCalendarDays(currentWeekStart, todayKey, i18n.bcp47, jobsByDay),
  );
  let weekRangeTitle = $derived(
    weekDays[0] && weekDays[6] ? `${weekDays[0].label} - ${weekDays[6].label}` : '',
  );

  function countForFilter(key: string): number {
    return statsAndCounts.byPlatform[key] ?? 0;
  }

  function shiftMonth(delta: number) {
    currentMonthDate = new Date(
      currentMonthDate.getFullYear(),
      currentMonthDate.getMonth() + delta,
      1,
    );
    selectedDateKey = null;
  }

  function jumpToTodayMonth() {
    const now = new Date();
    currentMonthDate = new Date(now.getFullYear(), now.getMonth(), 1);
    selectedDateKey = localDateKey(now);
  }

  function shiftWeek(deltaWeeks: number) {
    const d = new Date(currentWeekStart);
    d.setDate(d.getDate() + deltaWeeks * 7);
    currentWeekStart = d;
    selectedDateKey = null;
  }

  function jumpToTodayWeek() {
    const now = new Date();
    currentWeekStart = startOfIsoWeek(now);
    selectedDateKey = localDateKey(now);
  }

  async function handleDropJobOnDay(jobId: string, targetDayKey: string) {
    if (targetDayKey < todayKey) {
      toast = { kind: 'err', text: i18n.t.calendar.dragPastBlocked };
      return;
    }
    const job = jobs.find((j) => j.id === jobId);
    if (!job || !isJobDraggable(job)) return;
    if (localDateKey(job.scheduled_for) === targetDayKey) return;
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const nextIso = computeDropRescheduleIso(job.scheduled_for, targetDayKey);
    if (!nextIso) {
      toast = { kind: 'err', text: i18n.t.calendar.dragPastBlocked };
      return;
    }
    try {
      await api.rescheduleJob(job.id, nextIso);
      await onRefresh();
      toast = { kind: 'ok', text: i18n.t.calendar.rescheduleSuccess };
    } catch (err) {
      toast = { kind: 'err', text: String(err) };
    }
  }

  async function handleExportLogs(format: 'json' | 'csv') {
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const dest = await saveLogExportDialog(format);
    if (!dest) return;
    exportingLogs = true;
    try {
      await api.exportPublishingLogs(dest, format);
      toast = { kind: 'ok', text: `${i18n.t.calendar.exportLogsSuccess} ${dest}` };
    } catch (err) {
      toast = { kind: 'err', text: String(err) };
    } finally {
      exportingLogs = false;
    }
  }

  async function runNow() {
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    running = true;
    toast = null;
    try {
      runSummary = await api.runQueueNow();
      await onRefresh();
    } catch (e) {
      toast = { kind: 'err', text: String(e) };
    } finally {
      running = false;
    }
  }

  async function cancelJob(id: string) {
    if (confirmingCancelId !== id) {
      confirmingCancelId = id;
      confirmingDeleteId = null;
      return;
    }
    confirmingCancelId = null;
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    try {
      await api.cancelJob(id);
      await onRefresh();
    } catch (e) {
      toast = { kind: 'err', text: String(e) };
    }
  }

  async function retryJob(id: string) {
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    retryingId = id;
    toast = null;
    try {
      const updated = await api.retryJob(id);
      await onRefresh();
      toast = {
        kind: 'ok',
        text: `${i18n.t.calendar.retrySuccessPrefix} ${i18n.platformName(updated.platform)} (${updated.status})`,
      };
    } catch (e) {
      toast = { kind: 'err', text: String(e) };
    } finally {
      retryingId = null;
    }
  }

  function startReschedule(job: ScheduledJob) {
    reschedulingId = job.id;
    rescheduleValue = formatDatetimeLocal(new Date(job.scheduled_for));
  }

  async function saveReschedule(id: string) {
    if (!rescheduleValue.trim()) return;
    const parsed = new Date(rescheduleValue);
    const parsedMs = parsed.getTime();
    if (!Number.isFinite(parsedMs) || parsedMs <= Date.now() + 60_000) {
      toast = { kind: 'err', text: i18n.t.calendar.dragPastBlocked };
      return;
    }
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    savingReschedule = true;
    try {
      await api.rescheduleJob(id, parsed.toISOString());
      reschedulingId = null;
      await onRefresh();
      toast = { kind: 'ok', text: i18n.t.calendar.rescheduleSuccess };
    } catch (e) {
      toast = { kind: 'err', text: String(e) };
    } finally {
      savingReschedule = false;
    }
  }

  async function removeJob(id: string) {
    if (confirmingDeleteId !== id) {
      confirmingDeleteId = id;
      confirmingCancelId = null;
      return;
    }
    confirmingDeleteId = null;
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    try {
      await api.deleteJob(id);
      await onRefresh();
    } catch (e) {
      toast = { kind: 'err', text: String(e) };
    }
  }

  async function handleOpenPost(url: string) {
    try {
      await openExternalUrl(url);
    } catch (e) {
      toast = { kind: 'err', text: String(e) };
    }
  }

  function statusLabel(st: JobStatus): string {
    return i18n.t.calendar.statusLabels[st] ?? st;
  }

  function jobPlatformLabel(job: ScheduledJob): string {
    if (job.payload.kind === 'youtube' && job.payload.is_short) {
      return i18n.t.platforms.youtube_shorts;
    }
    return i18n.platformName(job.platform);
  }

  function deliveryModeLabel(job: ScheduledJob): string {
    if (job.status === 'scheduled_queue') return i18n.t.calendar.modeCron;
    if (job.status === 'scheduled_native') return i18n.t.calendar.modeNative;
    if (job.r2_object_key) return i18n.t.calendar.modeCron;
    if (job.status === 'published') return i18n.t.calendar.modeDirect;
    return job.platform === 'youtube' || job.platform === 'facebook'
      ? i18n.t.calendar.modeNative
      : i18n.t.calendar.modeDirect;
  }
</script>

<svelte:window onfocus={() => (nowDateKey = localDateKey(new Date()))} />

<div class="cal view-enter">
  <header class="page-head">
    <div>
      <h1 class="page-title">{i18n.t.calendar.title}</h1>
      <p class="page-subtitle">{i18n.t.calendar.subtitle}</p>
    </div>

    <div class="head-actions">
      <div class="view-switch" role="group" aria-label={i18n.t.chrome.viewModeAria}>
        <button
          type="button"
          class="view-opt {viewMode === 'list' ? 'active' : ''}"
          aria-pressed={viewMode === 'list'}
          onclick={() => (viewMode = 'list')}
        >
          <Icon name="list" size={14} />
          <span>{i18n.t.calendar.viewListBtn}</span>
        </button>
        <button
          type="button"
          class="view-opt {viewMode === 'week' ? 'active' : ''}"
          aria-pressed={viewMode === 'week'}
          onclick={() => (viewMode = 'week')}
        >
          <Icon name="calendar" size={14} />
          <span>{i18n.t.calendar.viewWeekBtn}</span>
        </button>
        <button
          type="button"
          class="view-opt {viewMode === 'calendar' ? 'active' : ''}"
          aria-pressed={viewMode === 'calendar'}
          onclick={() => (viewMode = 'calendar')}
        >
          <Icon name="grid" size={14} />
          <span>{i18n.t.calendar.viewCalendarBtn}</span>
        </button>
      </div>

      <button
        type="button"
        class="btn btn-sm"
        disabled={exportingLogs}
        onclick={() => void handleExportLogs('json')}
      >
        <span>{i18n.t.calendar.exportJsonBtn}</span>
      </button>
      <button
        type="button"
        class="btn btn-sm"
        disabled={exportingLogs}
        onclick={() => void handleExportLogs('csv')}
      >
        <span>{i18n.t.calendar.exportCsvBtn}</span>
      </button>

      <button type="button" class="btn btn-primary" onclick={runNow} disabled={running}>
        <Icon name="send" size={14} />
        <span>{running ? i18n.t.calendar.runningBtn : i18n.t.calendar.runDueBtn}</span>
      </button>
    </div>
  </header>

  <section class="summary-strip">
    <div class="panel summary-item">
      <span class="sum-label">{i18n.t.calendar.summaryTotal}</span>
      <strong class="sum-val num">{stats.total}</strong>
    </div>
    <div class="panel summary-item">
      <span class="sum-label">{i18n.t.calendar.summaryScheduled}</span>
      <strong class="sum-val num amber">{stats.scheduled}</strong>
    </div>
    <div class="panel summary-item">
      <span class="sum-label">{i18n.t.calendar.summaryPublished}</span>
      <strong class="sum-val num emerald">{stats.published}</strong>
    </div>
    <div class="panel summary-item">
      <span class="sum-label">{i18n.t.calendar.summaryNeedsReview}</span>
      <strong class="sum-val num amber">{stats.needsReview}</strong>
    </div>
    <div class="panel summary-item">
      <span class="sum-label">{i18n.t.calendar.summaryFailed}</span>
      <strong class="sum-val num danger">{stats.failed}</strong>
    </div>
  </section>

  {#if runSummary}
    <div class="banner banner-accent" role="status">
      <div>
        {i18n.t.calendar.checkedLabel}: <strong class="mono">{runSummary.checked}</strong> ·
        {i18n.t.calendar.publishedLabel}: <strong class="mono">{runSummary.published}</strong> ·
        {i18n.t.calendar.failedLabel}: <strong class="mono">{runSummary.failed}</strong>
        {#if runSummary.notes.length > 0}
          <div class="mono run-notes">
            {#each runSummary.notes as n}
              <div>{n}</div>
            {/each}
          </div>
        {/if}
      </div>
    </div>
  {/if}

  {#if viewMode === 'week' || viewMode === 'calendar'}
    <CalendarGridPanel
      {viewMode}
      {todayKey}
      {selectedDateKey}
      {weekDays}
      {weekRangeTitle}
      {calendarCells}
      {monthTitle}
      {conflictJobIds}
      onShiftWeek={shiftWeek}
      onJumpTodayWeek={jumpToTodayWeek}
      onShiftMonth={shiftMonth}
      onJumpTodayMonth={jumpToTodayMonth}
      onSelectDate={(k) => (selectedDateKey = k)}
      onDropJobOnDay={handleDropJobOnDay}
      {onScheduleDate}
    />
  {/if}

  <section class="panel table-panel">
    {#if selectedDateKey}
      <div class="day-filter-bar">
        <span>
          {i18n.t.calendar.selectedDayLabel}: <strong class="mono">{selectedDateKey}</strong>
          <span class="day-filter-count mono">({(jobsByDay[selectedDateKey] ?? []).length})</span>
        </span>
        <div class="day-filter-actions">
          {#if onScheduleDate && !selectedDateIsPast}
            <button
              type="button"
              class="btn btn-primary btn-sm"
              onclick={() => onScheduleDate?.(selectedDateKey!)}
            >
              <Icon name="plus" size={13} />
              <span>{i18n.t.calendar.scheduleOnDateBtn}</span>
            </button>
          {/if}
          <button type="button" class="btn btn-sm" onclick={() => (selectedDateKey = null)}>
            {i18n.t.calendar.showAllDaysBtn}
          </button>
        </div>
      </div>
    {/if}

    <div class="filters-bar">
      <div class="filter-row" role="group" aria-label={i18n.t.platforms.all}>
        {#each filterKeys as key}
          {@const cnt = countForFilter(key)}
          <button
            type="button"
            class="filter-btn {filterPlatform === key ? 'active' : ''}"
            aria-pressed={filterPlatform === key}
            onclick={() => (filterPlatform = key)}
          >
            <span>{i18n.platformName(key)}</span>
            {#if cnt > 0}
              <span class="filter-count mono">{cnt}</span>
            {/if}
          </button>
        {/each}
      </div>

      <div class="status-filter-wrap">
        <select
          class="select status-select"
          aria-label={i18n.t.calendar.colStatus}
          bind:value={filterStatus}
        >
          <option value="all">{i18n.t.calendar.statusAll}</option>
          <option value="scheduled">{i18n.t.calendar.summaryScheduled}</option>
          <option value="published">{i18n.t.calendar.summaryPublished}</option>
          <option value="needs_review">{i18n.t.calendar.summaryNeedsReview}</option>
          <option value="failed">{i18n.t.calendar.summaryFailed}</option>
        </select>
      </div>
    </div>

    {#if filteredJobs.length === 0}
      <div class="empty-state">
        <div class="empty-icon">
          <Icon name="calendar" size={24} />
        </div>
        <h2 class="empty-title">{i18n.t.calendar.emptyTitle}</h2>
        <p class="empty-body">{i18n.t.calendar.emptyBody}</p>
        <div class="empty-actions">
          {#if selectedDateKey && onScheduleDate && !selectedDateIsPast}
            <button
              type="button"
              class="btn btn-primary"
              onclick={() => onScheduleDate?.(selectedDateKey!)}
            >
              <Icon name="plus" size={15} />
              <span>{i18n.t.calendar.scheduleOnDateBtn} ({selectedDateKey})</span>
            </button>
          {:else}
            <button type="button" class="btn btn-primary" onclick={onOpenStudio}>
              <Icon name="frame" size={15} />
              <span>{i18n.t.calendar.emptyCta}</span>
            </button>
          {/if}
          {#if jobs.length > 0 && (selectedDateKey || filterPlatform !== 'all' || filterStatus !== 'all')}
            <button
              type="button"
              class="btn"
              onclick={() => {
                selectedDateKey = null;
                filterPlatform = 'all';
                filterStatus = 'all';
              }}
            >
              {i18n.t.calendar.showAllDaysBtn}
            </button>
          {/if}
        </div>
        <div class="delivery-cards">
          <div class="delivery-card">
            <span class="delivery-ico accent"><Icon name="send" size={16} /></span>
            <div>
              <strong class="delivery-title">{i18n.t.calendar.nativeCardTitle}</strong>
              <p class="delivery-desc">{i18n.t.calendar.nativeCardDesc}</p>
            </div>
          </div>
          <div class="delivery-card">
            <span class="delivery-ico emerald"><Icon name="refresh" size={16} /></span>
            <div>
              <strong class="delivery-title">{i18n.t.calendar.cronCardTitle}</strong>
              <p class="delivery-desc">{i18n.t.calendar.cronCardDesc}</p>
            </div>
          </div>
        </div>
      </div>
    {:else}
      <div class="table-scroll">
        <table class="tbl">
          <thead>
            <tr>
              <th>{i18n.t.calendar.colPlatform}</th>
              <th>{i18n.t.calendar.colContent}</th>
              <th>{i18n.t.calendar.colSchedule}</th>
              <th>{i18n.t.calendar.colMode}</th>
              <th>{i18n.t.calendar.colStatus}</th>
              <th>{i18n.t.calendar.colAction}</th>
            </tr>
          </thead>
          <tbody>
            {#each pagedFilteredJobs as job (job.id)}
              <tr>
                <td>
                  <span class="tag tag-neutral">{jobPlatformLabel(job)}</span>
                </td>
                <td>
                  <div class="title-cell">
                    <span>{jobDisplayTitle(job)}</span>
                    {#if job.project_id}
                      <span
                        class="proj-pill mono"
                        style={`--proj-hue: ${projectColorHue(job.project_id)}`}
                        title={`${i18n.t.calendar.projectGroupBadgePrefix}: ${job.project_id}`}
                      >
                        {job.project_id.slice(0, 6)}
                      </span>
                    {/if}
                    {#if conflictJobIds.has(job.id)}
                      <span
                        class="tag tag-amber conflict-badge"
                        title={i18n.t.calendar.conflictWarningTitle}
                      >
                        {i18n.t.calendar.conflictWarningBadge}
                      </span>
                    {/if}
                  </div>
                  {#if job.error_message}
                    <div class="note-txt">{job.error_message}</div>
                  {/if}
                  {#if reschedulingId === job.id}
                    <div class="resched-row">
                      <input
                        class="input mono resched-input"
                        type="datetime-local"
                        bind:value={rescheduleValue}
                      />
                      <button
                        type="button"
                        class="btn btn-primary btn-sm"
                        disabled={savingReschedule}
                        onclick={() => void saveReschedule(job.id)}
                      >
                        {i18n.t.calendar.saveScheduleBtn}
                      </button>
                      <button
                        type="button"
                        class="btn btn-sm btn-ghost"
                        aria-label={i18n.t.calendar.cancelBtn}
                        onclick={() => (reschedulingId = null)}
                      >
                        <Icon name="close" size={13} />
                      </button>
                    </div>
                  {/if}
                </td>
                <td class="mono nowrap">{i18n.formatDateTime(job.scheduled_for)}</td>
                <td>
                  <span class="mode-txt">{deliveryModeLabel(job)}</span>
                </td>
                <td>
                  <span class="tag {statusTagClass(job.status)}">{statusLabel(job.status)}</span>
                </td>
                <td>
                  <div class="row-actions">
                    {#if job.release_url}
                      <button
                        type="button"
                        class="btn btn-sm"
                        onclick={() => handleOpenPost(job.release_url!)}
                      >
                        <Icon name="external" size={13} />
                        <span>{i18n.t.calendar.openPost}</span>
                      </button>
                    {/if}
                    {#if job.status === 'scheduled_queue' || job.status === 'failed'}
                      <button
                        type="button"
                        class="btn btn-sm"
                        onclick={() => startReschedule(job)}
                      >
                        <Icon name="clock" size={13} />
                        <span>{i18n.t.calendar.rescheduleBtn}</span>
                      </button>
                    {/if}
                    {#if job.status === 'needs_review' || job.status === 'failed' || job.attempts > 0}
                      <button
                        type="button"
                        class="btn btn-sm {job.status === 'needs_review' ? 'btn-amber' : ''}"
                        onclick={() => (inspectedJob = job)}
                      >
                        <Icon name="shield" size={13} />
                        <span>{i18n.t.calendar.inspectJobBtn}</span>
                      </button>
                    {/if}
                    {#if job.status === 'failed'}
                      <button
                        type="button"
                        class="btn btn-sm btn-amber"
                        onclick={() => void retryJob(job.id)}
                        disabled={retryingId === job.id}
                      >
                        <Icon name="refresh" size={13} />
                        <span>
                          {retryingId === job.id
                            ? i18n.t.calendar.retryingBtn
                            : i18n.t.calendar.retryBtn}
                        </span>
                      </button>
                    {/if}
                    {#if job.status === 'scheduled_queue'}
                      <button
                        type="button"
                        class="btn btn-sm btn-danger"
                        onclick={() => cancelJob(job.id)}
                      >
                        {confirmingCancelId === job.id
                          ? i18n.t.calendar.confirmCancelBtn
                          : i18n.t.calendar.cancelBtn}
                      </button>
                    {/if}
                    {#if job.status === 'failed' || job.status === 'cancelled' || job.status === 'published' || job.status === 'scheduled_native'}
                      <button
                        type="button"
                        class="btn btn-sm {confirmingDeleteId === job.id
                          ? 'btn-danger'
                          : 'btn-ghost'}"
                        onclick={() => void removeJob(job.id)}
                      >
                        {confirmingDeleteId === job.id
                          ? i18n.t.calendar.confirmDeleteBtn
                          : i18n.t.calendar.deleteBtn}
                      </button>
                    {:else if job.status !== 'scheduled_queue' && job.status !== 'needs_review' && !job.release_url}
                      <span class="muted">-</span>
                    {/if}
                  </div>
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
      {#if totalJobPages > 1}
        <div class="jobs-pager">
          <button
            type="button"
            class="btn btn-sm btn-ghost"
            disabled={clampedJobPage <= 0}
            onclick={() => (jobsPage = Math.max(0, clampedJobPage - 1))}
          >
            {i18n.t.chrome.prevPageBtn}
          </button>
          <span class="mono jobs-page-meta">{clampedJobPage + 1} / {totalJobPages}</span>
          <button
            type="button"
            class="btn btn-sm btn-ghost"
            disabled={clampedJobPage >= totalJobPages - 1}
            onclick={() => (jobsPage = Math.min(totalJobPages - 1, clampedJobPage + 1))}
          >
            {i18n.t.chrome.nextPageBtn}
          </button>
        </div>
      {/if}
    {/if}
  </section>

  <JobInspectModal
    job={inspectedJob}
    onClose={() => (inspectedJob = null)}
    onUpdated={(updated) => (inspectedJob = updated)}
    {onRefresh}
    onToast={(t) => (toast = t)}
    {onOpenSettings}
  />

  {#if toast}
    <FloatingToast kind={toast.kind} text={toast.text} onDismiss={() => (toast = null)} />
  {/if}
</div>

<style>
  .cal {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  .head-actions {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 10px;
  }

  .view-switch {
    display: inline-flex;
    padding: 3px;
    border-radius: var(--radius-md);
    background: var(--bg-surface);
    border: 1px solid var(--border);
    gap: 3px;
  }

  .view-opt {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 34px;
    padding: 5px 11px;
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-secondary);
    font-size: 12.5px;
    font-weight: 600;
  }

  .view-opt.active {
    background: var(--accent);
    color: var(--accent-ink);
    font-weight: 700;
  }

  .summary-strip {
    display: grid;
    grid-template-columns: repeat(5, minmax(0, 1fr));
    gap: 12px;
  }

  .summary-item {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    gap: 10px;
    padding: 14px 16px;
  }

  .sum-label {
    font-size: 12.5px;
    color: var(--text-muted);
    font-weight: 600;
  }

  .sum-val {
    font-size: 22px;
    font-weight: 700;
  }

  .sum-val.emerald {
    color: var(--emerald-text);
  }

  .sum-val.amber {
    color: var(--amber-text);
  }

  .sum-val.danger {
    color: var(--danger-text);
  }

  .run-notes {
    margin-top: 8px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .proj-pill {
    display: inline-flex;
    align-items: center;
    padding: 1px 6px;
    margin-left: 6px;
    border-radius: 999px;
    font-size: 10.5px;
    background: hsla(var(--proj-hue, 210), 65%, 52%, 0.16);
    border: 1px solid hsla(var(--proj-hue, 210), 65%, 52%, 0.42);
    color: var(--text-secondary);
  }

  .conflict-badge {
    margin-left: 6px;
    font-size: 10.5px;
  }

  .day-filter-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 10px;
    padding: 10px 12px;
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    border: 1px solid var(--border);
    font-size: 12.5px;
  }

  .day-filter-count {
    color: var(--text-muted);
    margin-left: 4px;
  }

  .day-filter-actions {
    display: inline-flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }

  .table-panel {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .filters-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 10px;
  }

  .status-filter-wrap {
    min-width: 170px;
  }

  .status-select {
    min-height: 36px;
    padding: 6px 10px;
    font-size: 12.5px;
  }

  .filter-row {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .filter-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 34px;
    padding: 6px 11px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border);
    background: var(--bg-inset);
    color: var(--text-secondary);
    font-size: 12.5px;
    font-weight: 600;
  }

  .filter-btn.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-text);
  }

  .filter-count {
    font-size: 11px;
    opacity: 0.85;
  }

  .table-scroll {
    overflow-x: auto;
  }

  .tbl {
    width: 100%;
    border-collapse: collapse;
    font-size: 13px;
  }

  th,
  td {
    text-align: left;
    padding: 10px 12px;
    border-bottom: 1px solid var(--border);
    vertical-align: top;
  }

  th {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-muted);
  }

  .title-cell {
    font-weight: 600;
    color: var(--text);
  }

  .note-txt {
    font-size: 12px;
    color: var(--amber-text);
    margin-top: 3px;
  }

  .resched-row {
    margin-top: 8px;
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
  }

  .resched-input {
    max-width: 220px;
    min-height: 34px;
    padding: 5px 9px;
    font-size: 12px;
  }

  .mode-txt {
    font-size: 12.5px;
    color: var(--text-secondary);
    white-space: nowrap;
  }

  .nowrap {
    white-space: nowrap;
    font-size: 12.5px;
  }

  .muted {
    color: var(--text-muted);
  }

  .row-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
  }

  .empty-state {
    padding: 36px 20px;
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    border: 1px dashed var(--border-strong);
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    gap: 10px;
  }

  .empty-actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 8px;
    margin-top: 2px;
  }

  .delivery-cards {
    margin-top: 10px;
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 12px;
    width: 100%;
    max-width: 680px;
    text-align: left;
  }

  .delivery-card {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 12px 14px;
    border-radius: var(--radius-md);
    background: var(--bg-surface);
    border: 1px solid var(--border);
  }

  .delivery-ico {
    width: 32px;
    height: 32px;
    border-radius: var(--radius-sm);
    display: grid;
    place-items: center;
    flex-shrink: 0;
  }

  .delivery-ico.accent {
    background: var(--accent-soft);
    color: var(--accent-text);
  }

  .delivery-ico.emerald {
    background: var(--emerald-soft);
    color: var(--emerald-text);
  }

  .delivery-title {
    display: block;
    font-size: 12.5px;
    font-weight: 700;
    color: var(--text);
  }

  .delivery-desc {
    margin: 3px 0 0;
    font-size: 12px;
    color: var(--text-muted);
    line-height: 1.45;
  }

  .empty-icon {
    width: 48px;
    height: 48px;
    border-radius: var(--radius-lg);
    background: var(--bg-surface);
    border: 1px solid var(--border);
    color: var(--accent-text);
    display: grid;
    place-items: center;
  }

  .empty-title {
    margin: 2px 0 0 0;
    font-size: 16px;
    font-weight: 700;
  }

  .empty-body {
    margin: 0 0 6px 0;
    color: var(--text-muted);
    max-width: 48ch;
    font-size: 13px;
  }

  .jobs-pager {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 10px;
    padding: 10px 14px;
    border-top: 1px solid var(--border);
    background: var(--bg-inset);
  }

  .jobs-page-meta {
    font-size: 12px;
    color: var(--text-muted);
  }

  @media (max-width: 820px) {
    .summary-strip {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
    .delivery-cards {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
