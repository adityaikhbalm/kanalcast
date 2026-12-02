<script lang="ts">
  import { api, isTauriRuntime, openExternalUrl } from '../api';
  import FloatingToast from '../components/FloatingToast.svelte';
  import Icon from '../components/Icon.svelte';
  import { i18n } from '../i18n/index.svelte';
  import type { JobStatus, QueueRunSummary, ScheduledJob } from '../types';

  interface Props {
    jobs: ScheduledJob[];
    onRefresh: () => Promise<void>;
    onOpenStudio: () => void;
  }

  let { jobs, onRefresh, onOpenStudio }: Props = $props();

  let viewMode = $state<'list' | 'calendar'>('list');
  let filterPlatform = $state<string>('all');
  let filterStatus = $state<'all' | 'scheduled' | 'published' | 'failed'>('all');
  let selectedDateKey = $state<string | null>(null);
  let currentMonthDate = $state(new Date(new Date().getFullYear(), new Date().getMonth(), 1));

  let running = $state(false);
  let retryingId = $state<string | null>(null);
  let reschedulingId = $state<string | null>(null);
  let rescheduleValue = $state('');
  let savingReschedule = $state(false);
  let confirmingCancelId = $state<string | null>(null);
  let confirmingDeleteId = $state<string | null>(null);
  let runSummary = $state<QueueRunSummary | null>(null);
  let toast = $state<{ kind: 'ok' | 'err'; text: string } | null>(null);

  function localDateKey(isoOrDate: string | Date): string {
    const d = typeof isoOrDate === 'string' ? new Date(isoOrDate) : isoOrDate;
    const pad = (n: number) => String(n).padStart(2, '0');
    return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
  }

  function toDatetimeLocalValue(iso: string): string {
    const d = new Date(iso);
    const pad = (n: number) => String(n).padStart(2, '0');
    return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
  }

  let filteredJobs = $derived.by(() => {
    return jobs.filter((j) => {
      if (filterPlatform !== 'all') {
        if (filterPlatform === 'youtube_shorts') {
          if (!(j.payload.kind === 'youtube' && j.payload.is_short)) return false;
        } else if (j.platform !== filterPlatform) {
          return false;
        }
      }
      if (filterStatus === 'scheduled') {
        if (
          j.status !== 'scheduled_native' &&
          j.status !== 'scheduled_queue' &&
          j.status !== 'publishing'
        ) {
          return false;
        }
      } else if (filterStatus === 'published' && j.status !== 'published') {
        return false;
      } else if (filterStatus === 'failed' && j.status !== 'failed') {
        return false;
      }
      if (selectedDateKey && localDateKey(j.scheduled_for) !== selectedDateKey) {
        return false;
      }
      return true;
    });
  });

  function countForFilter(key: string): number {
    if (key === 'all') return jobs.length;
    if (key === 'youtube_shorts') {
      return jobs.filter((j) => j.payload.kind === 'youtube' && j.payload.is_short).length;
    }
    return jobs.filter((j) => j.platform === key).length;
  }

  let stats = $derived.by(() => {
    let scheduled = 0;
    let published = 0;
    let failed = 0;
    for (const j of jobs) {
      if (
        j.status === 'scheduled_native' ||
        j.status === 'scheduled_queue' ||
        j.status === 'publishing'
      ) {
        scheduled++;
      } else if (j.status === 'published') {
        published++;
      } else if (j.status === 'failed') {
        failed++;
      }
    }
    return { total: jobs.length, scheduled, published, failed };
  });

  let jobsByDay = $derived.by(() => {
    const map: Record<string, ScheduledJob[]> = {};
    for (const j of jobs) {
      const k = localDateKey(j.scheduled_for);
      (map[k] ??= []).push(j);
    }
    return map;
  });

  let monthTitle = $derived(
    currentMonthDate.toLocaleDateString(i18n.bcp47, { month: 'long', year: 'numeric' }),
  );

  let calendarCells = $derived.by(() => {
    const year = currentMonthDate.getFullYear();
    const month = currentMonthDate.getMonth();
    const first = new Date(year, month, 1);
    const startOffset = (first.getDay() + 6) % 7; // Monday = 0
    const daysInMonth = new Date(year, month + 1, 0).getDate();
    const totalCells = Math.ceil((startOffset + daysInMonth) / 7) * 7;
    const todayKey = localDateKey(new Date());

    return Array.from({ length: totalCells }, (_, idx) => {
      const dayNum = idx - startOffset + 1;
      const d = new Date(year, month, dayNum);
      const key = localDateKey(d);
      return {
        key,
        day: d.getDate(),
        inMonth: dayNum >= 1 && dayNum <= daysInMonth,
        isToday: key === todayKey,
        jobs: jobsByDay[key] ?? [],
      };
    });
  });

  function shiftMonth(delta: number) {
    currentMonthDate = new Date(
      currentMonthDate.getFullYear(),
      currentMonthDate.getMonth() + delta,
      1,
    );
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
    rescheduleValue = toDatetimeLocalValue(job.scheduled_for);
  }

  async function saveReschedule(id: string) {
    if (!rescheduleValue.trim()) return;
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    savingReschedule = true;
    try {
      await api.rescheduleJob(id, new Date(rescheduleValue).toISOString());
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

  function statusClass(st: JobStatus): string {
    if (st === 'published' || st === 'scheduled_native') return 'tag-accent';
    if (st === 'scheduled_queue' || st === 'publishing') return 'tag-amber';
    if (st === 'failed') return 'tag-danger';
    return 'tag-neutral';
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

  function jobShortPlatform(job: ScheduledJob): string {
    if (job.payload.kind === 'youtube' && job.payload.is_short) {
      return i18n.t.platformShort.youtube_shorts;
    }
    return i18n.t.platformShort[job.platform];
  }

  function jobTitle(job: ScheduledJob): string {
    const p = job.payload;
    if (p.kind === 'youtube' || p.kind === 'facebook') return p.title;
    if (p.kind === 'threads') return p.text.split('\n')[0]?.slice(0, 72) || job.id;
    return p.caption.split('\n')[0]?.slice(0, 72) || job.id;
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

  const filterKeys = [
    'all',
    'youtube',
    'youtube_shorts',
    'instagram',
    'tiktok',
    'facebook',
    'threads',
  ] as const;
</script>

<div class="cal view-enter">
  <header class="page-head">
    <div>
      <h1 class="page-title">{i18n.t.calendar.title}</h1>
      <p class="page-subtitle">{i18n.t.calendar.subtitle}</p>
    </div>

    <div class="head-actions">
      <div class="view-switch" role="group" aria-label="View mode">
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
          class="view-opt {viewMode === 'calendar' ? 'active' : ''}"
          aria-pressed={viewMode === 'calendar'}
          onclick={() => (viewMode = 'calendar')}
        >
          <Icon name="grid" size={14} />
          <span>{i18n.t.calendar.viewCalendarBtn}</span>
        </button>
      </div>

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
      <strong class="sum-val num accent">{stats.published}</strong>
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

  <!-- Visual Monthly Calendar Grid -->
  {#if viewMode === 'calendar'}
    <section class="panel cal-grid-panel">
      <div class="month-head">
        <button
          type="button"
          class="btn btn-sm"
          aria-label={i18n.t.calendar.prevMonthAria}
          onclick={() => shiftMonth(-1)}
        >
          &lt;
        </button>
        <h2 class="section-title month-title">{monthTitle}</h2>
        <button
          type="button"
          class="btn btn-sm"
          aria-label={i18n.t.calendar.nextMonthAria}
          onclick={() => shiftMonth(1)}
        >
          &gt;
        </button>
      </div>

      <div class="month-weekdays">
        {#each i18n.t.weekdaysShort as wd}
          <div class="wd-head">{wd}</div>
        {/each}
      </div>

      <div class="month-grid">
        {#each calendarCells as cell (cell.key)}
          <button
            type="button"
            class="day-cell {cell.inMonth ? '' : 'out-month'} {cell.isToday
              ? 'today'
              : ''} {selectedDateKey === cell.key ? 'selected' : ''}"
            onclick={() => (selectedDateKey = selectedDateKey === cell.key ? null : cell.key)}
          >
            <div class="day-top">
              <span class="day-num mono">{cell.day}</span>
              {#if cell.jobs.length > 0}
                <span class="day-count mono">{cell.jobs.length}</span>
              {/if}
            </div>
            <div class="day-pills">
              {#each cell.jobs.slice(0, 3) as cj}
                <span class="day-pill {statusClass(cj.status)}">
                  {jobShortPlatform(cj)}
                </span>
              {/each}
            </div>
          </button>
        {/each}
      </div>

      {#if selectedDateKey}
        <div class="day-filter-bar">
          <span>
            {i18n.t.calendar.selectedDayLabel}: <strong class="mono">{selectedDateKey}</strong>
          </span>
          <button type="button" class="btn btn-sm" onclick={() => (selectedDateKey = null)}>
            {i18n.t.calendar.showAllDaysBtn}
          </button>
        </div>
      {/if}
    </section>
  {/if}

  <section class="panel table-panel">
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
        <button type="button" class="btn btn-primary" onclick={onOpenStudio}>
          <Icon name="frame" size={15} />
          <span>{i18n.t.calendar.emptyCta}</span>
        </button>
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
            {#each filteredJobs as job (job.id)}
              <tr>
                <td>
                  <span class="tag tag-neutral">{jobPlatformLabel(job)}</span>
                </td>
                <td>
                  <div class="title-cell">{jobTitle(job)}</div>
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
                  <span class="tag {statusClass(job.status)}">{statusLabel(job.status)}</span>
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
                    {#if job.status === 'failed' || job.status === 'publishing'}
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
                    {#if job.status === 'failed' || job.status === 'cancelled' || job.status === 'published' || job.status === 'scheduled_native' || job.status === 'publishing'}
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
                    {:else if job.status !== 'scheduled_queue' && !job.release_url}
                      <span class="muted">-</span>
                    {/if}
                  </div>
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}
  </section>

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
    grid-template-columns: repeat(4, minmax(0, 1fr));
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

  .sum-val.accent {
    color: var(--accent);
  }

  .sum-val.amber {
    color: var(--amber);
  }

  .sum-val.danger {
    color: var(--danger);
  }

  .run-notes {
    margin-top: 8px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .cal-grid-panel {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .month-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }

  .month-title {
    text-transform: capitalize;
  }

  .month-weekdays {
    display: grid;
    grid-template-columns: repeat(7, minmax(0, 1fr));
    gap: 6px;
  }

  .wd-head {
    text-align: center;
    font-size: 11.5px;
    font-weight: 700;
    color: var(--text-muted);
  }

  .month-grid {
    display: grid;
    grid-template-columns: repeat(7, minmax(0, 1fr));
    gap: 6px;
  }

  .day-cell {
    min-height: 76px;
    padding: 6px 7px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border);
    background: var(--bg-inset);
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: 5px;
    text-align: left;
  }

  .day-cell.out-month {
    opacity: 0.45;
  }

  .day-cell.today {
    border-color: var(--accent);
  }

  .day-cell.selected {
    background: var(--accent-soft);
    border-color: var(--accent);
  }

  .day-top {
    display: flex;
    justify-content: space-between;
    align-items: center;
  }

  .day-num {
    font-size: 12px;
    font-weight: 700;
    color: var(--text);
  }

  .day-count {
    font-size: 10.5px;
    color: var(--accent);
    font-weight: 700;
  }

  .day-pills {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .day-pill {
    font-size: 10px;
    font-weight: 700;
    padding: 1px 5px;
    border-radius: 4px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .day-filter-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
    padding-top: 8px;
    border-top: 1px solid var(--border);
    font-size: 12.5px;
  }

  .table-panel {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  .filters-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 10px;
  }

  .filter-row {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .status-filter-wrap {
    min-width: 168px;
  }

  .status-select {
    min-height: 36px;
    padding-top: 6px;
    padding-bottom: 6px;
  }

  .filter-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 36px;
    padding: 6px 12px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border);
    background: var(--bg-inset);
    color: var(--text-secondary);
    font-size: 12.5px;
    font-weight: 600;
    transition: background-color 140ms ease, border-color 140ms ease, color 140ms ease;
  }

  .filter-count {
    font-size: 11px;
    padding: 1px 6px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border);
    color: var(--text-muted);
  }

  .filter-btn:hover {
    border-color: var(--border-strong);
    color: var(--text);
  }

  .filter-btn.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent);
  }

  .table-scroll {
    width: 100%;
    overflow-x: auto;
  }

  .tbl {
    width: 100%;
    border-collapse: collapse;
    min-width: 660px;
  }

  th,
  td {
    text-align: left;
    padding: 12px 10px;
    border-bottom: 1px solid var(--border);
    vertical-align: middle;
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
    color: var(--amber);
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
    padding: 40px 20px;
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    gap: 10px;
  }

  .empty-icon {
    width: 48px;
    height: 48px;
    border-radius: var(--radius-lg);
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--accent);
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
    max-width: 44ch;
    font-size: 13px;
  }

  @media (max-width: 820px) {
    .summary-strip {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
    .day-cell {
      min-height: 54px;
      padding: 4px;
    }
  }
</style>
