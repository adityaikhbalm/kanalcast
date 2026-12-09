<script lang="ts">
  import { i18n } from '../../i18n/index.svelte';
  import {
    isJobDraggable,
    jobDisplayTitle,
    statusTagClass,
    type CalendarMonthCell,
    type CalendarWeekDay,
  } from '../../calendarModel';
  import type { ScheduledJob } from '../../types';

  interface Props {
    viewMode: 'week' | 'calendar';
    todayKey: string;
    selectedDateKey: string | null;
    weekDays: CalendarWeekDay[];
    weekRangeTitle: string;
    calendarCells: CalendarMonthCell[];
    monthTitle: string;
    conflictJobIds: Set<string>;
    onShiftWeek: (delta: number) => void;
    onJumpTodayWeek: () => void;
    onShiftMonth: (delta: number) => void;
    onJumpTodayMonth: () => void;
    onSelectDate: (dateKey: string | null) => void;
    onDropJobOnDay: (jobId: string, targetDayKey: string) => Promise<void> | void;
    onScheduleDate?: (dateKey: string) => void;
  }

  let {
    viewMode,
    todayKey,
    selectedDateKey,
    weekDays,
    weekRangeTitle,
    calendarCells,
    monthTitle,
    conflictJobIds,
    onShiftWeek,
    onJumpTodayWeek,
    onShiftMonth,
    onJumpTodayMonth,
    onSelectDate,
    onDropJobOnDay,
    onScheduleDate,
  }: Props = $props();

  let draggedJobId = $state<string | null>(null);
  let dropTargetDay = $state<string | null>(null);

  function jobShortPlatform(job: ScheduledJob): string {
    if (job.payload.kind === 'youtube' && job.payload.is_short) {
      return i18n.t.platformShort.youtube_shorts;
    }
    return i18n.t.platformShort[job.platform];
  }

  function handleJobDragStart(e: DragEvent, job: ScheduledJob) {
    if (!isJobDraggable(job)) {
      e.preventDefault();
      return;
    }
    draggedJobId = job.id;
    e.dataTransfer?.setData('text/plain', job.id);
    if (e.dataTransfer) e.dataTransfer.effectAllowed = 'move';
  }

  function handleDayDragOver(e: DragEvent, dayKey: string) {
    if (!draggedJobId) return;
    e.preventDefault();
    dropTargetDay = dayKey;
  }

  function handleDayDrop(e: DragEvent, targetDayKey: string) {
    e.preventDefault();
    const id = draggedJobId || e.dataTransfer?.getData('text/plain') || null;
    draggedJobId = null;
    dropTargetDay = null;
    if (!id) return;
    void onDropJobOnDay(id, targetDayKey);
  }
</script>

{#if viewMode === 'week'}
  <section class="panel cal-grid-panel">
    <div class="month-head">
      <div class="month-nav-group">
        <button
          type="button"
          class="btn btn-sm"
          aria-label={i18n.t.calendar.prevWeekAria}
          onclick={() => onShiftWeek(-1)}
        >
          &lt;
        </button>
        <button type="button" class="btn btn-sm" onclick={onJumpTodayWeek}>
          {i18n.t.calendar.todayBtn}
        </button>
        <button
          type="button"
          class="btn btn-sm"
          aria-label={i18n.t.calendar.nextWeekAria}
          onclick={() => onShiftWeek(1)}
        >
          &gt;
        </button>
      </div>
      <h2 class="section-title month-title">{weekRangeTitle}</h2>
    </div>
    <p class="drag-hint">{i18n.t.calendar.dragHint}</p>

    <div class="week-grid">
      {#each weekDays as day (day.key)}
        <div
          class="week-col {day.isToday ? 'today' : ''} {selectedDateKey === day.key ? 'selected' : ''} {dropTargetDay === day.key ? 'drop-hover' : ''}"
          ondragover={(e) => handleDayDragOver(e, day.key)}
          ondragleave={(e) => {
            if (!e.currentTarget.contains(e.relatedTarget as Node | null) && dropTargetDay === day.key) {
              dropTargetDay = null;
            }
          }}
          ondrop={(e) => handleDayDrop(e, day.key)}
          role="region"
          aria-label={day.label}
        >
          <button
            type="button"
            class="week-col-head"
            aria-pressed={selectedDateKey === day.key}
            onclick={() => onSelectDate(selectedDateKey === day.key ? null : day.key)}
          >
            <span class="week-day-label">{day.label}</span>
            {#if day.jobs.length > 0}
              <span class="day-count mono">{day.jobs.length}</span>
            {/if}
          </button>

          <div class="week-col-body">
            {#each day.jobs as wj (wj.id)}
              <button
                type="button"
                draggable={isJobDraggable(wj)}
                ondragstart={(e) => handleJobDragStart(e, wj)}
                ondragend={() => {
                  draggedJobId = null;
                  dropTargetDay = null;
                }}
                class="week-job-chip {statusTagClass(wj.status)} {isJobDraggable(wj) ? 'draggable-chip' : ''}"
                onclick={() => onSelectDate(day.key)}
                title={jobDisplayTitle(wj)}
              >
                <span class="week-job-plat">{jobShortPlatform(wj)}</span>
                <span class="week-job-title">{jobDisplayTitle(wj)}</span>
                {#if conflictJobIds.has(wj.id)}
                  <span class="conflict-dot" title={i18n.t.calendar.conflictWarningTitle}>!</span>
                {/if}
              </button>
            {/each}
          </div>

          {#if onScheduleDate && day.key >= todayKey}
            <button
              type="button"
              class="week-add-btn"
              onclick={() => onScheduleDate?.(day.key)}
            >
              {i18n.t.calendar.scheduleShortBtn}
            </button>
          {/if}
        </div>
      {/each}
    </div>
  </section>
{:else}
  <section class="panel cal-grid-panel">
    <div class="month-head">
      <div class="month-nav-group">
        <button
          type="button"
          class="btn btn-sm"
          aria-label={i18n.t.calendar.prevMonthAria}
          onclick={() => onShiftMonth(-1)}
        >
          &lt;
        </button>
        <button type="button" class="btn btn-sm" onclick={onJumpTodayMonth}>
          {i18n.t.calendar.todayBtn}
        </button>
        <button
          type="button"
          class="btn btn-sm"
          aria-label={i18n.t.calendar.nextMonthAria}
          onclick={() => onShiftMonth(1)}
        >
          &gt;
        </button>
      </div>
      <h2 class="section-title month-title">{monthTitle}</h2>
    </div>

    <div class="month-weekdays">
      {#each i18n.t.weekdaysShort as wd}
        <div class="wd-head">{wd}</div>
      {/each}
    </div>

    <div class="month-grid">
      {#each calendarCells as cell (cell.key)}
        <div
          class="day-cell {cell.inMonth ? '' : 'out-month'} {cell.isToday
            ? 'today'
            : ''} {selectedDateKey === cell.key ? 'selected' : ''} {dropTargetDay === cell.key
            ? 'drop-hover'
            : ''}"
          role="region"
          aria-label={cell.key}
          ondragover={(e) => handleDayDragOver(e, cell.key)}
          ondragleave={(e) => {
            if (!e.currentTarget.contains(e.relatedTarget as Node | null) && dropTargetDay === cell.key) {
              dropTargetDay = null;
            }
          }}
          ondrop={(e) => handleDayDrop(e, cell.key)}
        >
          <button
            type="button"
            class="day-top day-select-btn"
            aria-pressed={selectedDateKey === cell.key}
            onclick={() => onSelectDate(selectedDateKey === cell.key ? null : cell.key)}
          >
            <span class="day-num mono">{cell.day}</span>
            {#if cell.jobs.length > 0}
              <span class="day-count mono">{cell.jobs.length}</span>
            {/if}
          </button>
          <div class="day-pills">
            {#each cell.jobs.slice(0, 3) as cj (cj.id)}
              <button
                type="button"
                class="day-pill {statusTagClass(cj.status)} {isJobDraggable(cj) ? 'draggable-chip' : ''}"
                draggable={isJobDraggable(cj)}
                title={jobDisplayTitle(cj)}
                onclick={() => onSelectDate(cell.key)}
                ondragstart={(e) => handleJobDragStart(e, cj)}
                ondragend={() => {
                  draggedJobId = null;
                  dropTargetDay = null;
                }}
              >
                {jobShortPlatform(cj)}
              </button>
            {/each}
          </div>
        </div>
      {/each}
    </div>
  </section>
{/if}

<style>
  .cal-grid-panel {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .month-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 10px;
  }

  .month-nav-group {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .month-title {
    text-transform: capitalize;
  }

  .drag-hint {
    margin: 0;
    font-size: 12px;
    color: var(--text-muted);
  }

  .drop-hover {
    outline: 2px dashed var(--accent);
    outline-offset: -2px;
    background: var(--accent-soft) !important;
  }

  .draggable-chip {
    cursor: grab;
  }

  .conflict-dot {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 15px;
    height: 15px;
    border-radius: 999px;
    background: var(--amber);
    color: #0b0e14;
    font-size: 10px;
    font-weight: 800;
    flex-shrink: 0;
  }

  .month-weekdays,
  .month-grid {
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

  .week-grid {
    display: grid;
    grid-template-columns: repeat(7, minmax(0, 1fr));
    gap: 8px;
  }

  .week-col {
    min-height: 170px;
    padding: 10px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border);
    background: var(--bg-inset);
    display: flex;
    flex-direction: column;
    gap: 8px;
    transition: border-color 140ms ease, background-color 140ms ease;
  }

  .week-col.today {
    border-color: var(--accent);
  }

  .week-col.selected {
    background: var(--accent-soft);
    border-color: var(--accent);
  }

  .week-col-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    border: none;
    background: transparent;
    padding: 0;
    text-align: left;
  }

  .week-day-label {
    font-size: 12px;
    font-weight: 700;
    color: var(--text);
  }

  .week-col.today .week-day-label {
    color: var(--accent-text);
  }

  .week-col-body {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 5px;
    min-width: 0;
  }

  .week-job-chip {
    display: flex;
    flex-direction: column;
    gap: 1px;
    padding: 5px 7px;
    border-radius: var(--radius-sm);
    text-align: left;
    min-width: 0;
  }

  .week-job-plat {
    font-size: 10px;
    font-weight: 700;
    text-transform: uppercase;
  }

  .week-job-title {
    font-size: 11px;
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .week-add-btn {
    margin-top: auto;
    padding: 5px 8px;
    border-radius: var(--radius-sm);
    border: 1px dashed var(--border-strong);
    background: transparent;
    color: var(--text-muted);
    font-size: 11px;
    font-weight: 600;
    transition: border-color 140ms ease, color 140ms ease, background-color 140ms ease;
  }

  .week-add-btn:hover {
    border-color: var(--accent);
    background: var(--bg-surface);
    color: var(--accent-text);
  }

  .day-cell {
    min-height: 78px;
    padding: 7px 8px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border);
    background: var(--bg-inset);
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: 5px;
    text-align: left;
    transition: border-color 140ms ease, background-color 140ms ease;
  }

  .day-cell:hover {
    border-color: var(--accent-border);
    background: var(--bg-hover);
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

  .day-select-btn {
    width: 100%;
    padding: 0;
    border: 0;
    background: transparent;
    cursor: pointer;
    text-align: left;
  }

  .day-num {
    font-size: 12px;
    font-weight: 700;
    color: var(--text);
  }

  .day-count {
    font-size: 10.5px;
    color: var(--accent-text);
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

  @media (max-width: 960px) {
    .week-grid {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }

  @media (max-width: 820px) {
    .day-cell {
      min-height: 54px;
      padding: 4px;
    }
  }
</style>
