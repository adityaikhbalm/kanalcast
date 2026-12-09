import type { JobStatus, ScheduledJob } from './types';

export type CalendarStatusFilter = 'all' | 'scheduled' | 'published' | 'needs_review' | 'failed';

export interface CalendarJobStats {
  total: number;
  scheduled: number;
  published: number;
  needsReview: number;
  failed: number;
}

export interface CalendarStatsSummary {
  stats: CalendarJobStats;
  byPlatform: Record<string, number>;
}

export interface CalendarMonthCell {
  key: string;
  day: number;
  inMonth: boolean;
  isToday: boolean;
  jobs: ScheduledJob[];
}

export interface CalendarWeekDay {
  key: string;
  label: string;
  isToday: boolean;
  jobs: ScheduledJob[];
}

export function startOfIsoWeek(base: Date): Date {
  const d = new Date(base.getFullYear(), base.getMonth(), base.getDate());
  const offset = (d.getDay() + 6) % 7; // Monday = 0
  d.setDate(d.getDate() - offset);
  return d;
}

export function localDateKey(isoOrDate: string | Date): string {
  const d = typeof isoOrDate === 'string' ? new Date(isoOrDate) : isoOrDate;
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

export function isActiveScheduledStatus(status: JobStatus): boolean {
  return (
    status === 'scheduled_native' ||
    status === 'scheduled_queue' ||
    status === 'publishing'
  );
}

export function isJobDraggable(job: ScheduledJob): boolean {
  return job.status === 'scheduled_queue' || job.status === 'failed';
}

export function filterCalendarJobs(
  jobs: ScheduledJob[],
  filterPlatform: string,
  filterStatus: CalendarStatusFilter,
): ScheduledJob[] {
  return jobs.filter((j) => {
    if (filterPlatform !== 'all') {
      if (filterPlatform === 'youtube_shorts') {
        if (!(j.payload.kind === 'youtube' && j.payload.is_short)) return false;
      } else if (j.platform !== filterPlatform) {
        return false;
      }
    }
    if (filterStatus === 'scheduled') {
      if (!isActiveScheduledStatus(j.status)) return false;
    } else if (filterStatus === 'published' && j.status !== 'published') {
      return false;
    } else if (filterStatus === 'needs_review' && j.status !== 'needs_review') {
      return false;
    } else if (filterStatus === 'failed' && j.status !== 'failed') {
      return false;
    }
    return true;
  });
}

export function groupJobsByLocalDay(jobs: ScheduledJob[]): Record<string, ScheduledJob[]> {
  const map: Record<string, ScheduledJob[]> = {};
  for (const j of jobs) {
    const k = localDateKey(j.scheduled_for);
    (map[k] ??= []).push(j);
  }
  return map;
}

export function computeCalendarStats(jobs: ScheduledJob[]): CalendarStatsSummary {
  let scheduled = 0;
  let published = 0;
  let needsReview = 0;
  let failed = 0;
  const byPlatform: Record<string, number> = {
    all: jobs.length,
    youtube: 0,
    youtube_shorts: 0,
    instagram: 0,
    tiktok: 0,
    facebook: 0,
    threads: 0,
  };
  for (const j of jobs) {
    if (isActiveScheduledStatus(j.status)) {
      scheduled += 1;
    } else if (j.status === 'published') {
      published += 1;
    } else if (j.status === 'needs_review') {
      needsReview += 1;
    } else if (j.status === 'failed') {
      failed += 1;
    }
    if (j.payload.kind === 'youtube' && j.payload.is_short) {
      byPlatform.youtube_shorts = (byPlatform.youtube_shorts ?? 0) + 1;
    }
    byPlatform[j.platform] = (byPlatform[j.platform] ?? 0) + 1;
  }
  return {
    stats: { total: jobs.length, scheduled, published, needsReview, failed },
    byPlatform,
  };
}

/**
 * Detects active scheduled slots on the same platform within `windowMinutes` (default 120m)
 * using O(N log N) sorting per platform.
 */
export function detectScheduleConflicts(
  jobs: ScheduledJob[],
  windowMinutes = 120,
): Set<string> {
  const conflicts = new Set<string>();
  const byPlatform = new Map<string, { id: string; ms: number }[]>();
  for (const j of jobs) {
    if (!isActiveScheduledStatus(j.status)) continue;
    const ms = new Date(j.scheduled_for).getTime();
    if (!Number.isFinite(ms)) continue;
    let bucket = byPlatform.get(j.platform);
    if (!bucket) {
      bucket = [];
      byPlatform.set(j.platform, bucket);
    }
    bucket.push({ id: j.id, ms });
  }
  const thresholdMs = windowMinutes * 60 * 1000;
  for (const items of byPlatform.values()) {
    if (items.length < 2) continue;
    items.sort((a, b) => a.ms - b.ms);
    for (let i = 1; i < items.length; i += 1) {
      if (items[i].ms - items[i - 1].ms < thresholdMs) {
        conflicts.add(items[i - 1].id);
        conflicts.add(items[i].id);
      }
    }
  }
  return conflicts;
}

export function buildMonthCalendarCells(
  monthDate: Date,
  todayKey: string,
  jobsByDay: Record<string, ScheduledJob[]>,
): CalendarMonthCell[] {
  const year = monthDate.getFullYear();
  const month = monthDate.getMonth();
  const first = new Date(year, month, 1);
  const startOffset = (first.getDay() + 6) % 7; // Monday = 0
  const daysInMonth = new Date(year, month + 1, 0).getDate();
  const totalCells = Math.ceil((startOffset + daysInMonth) / 7) * 7;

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
}

export function buildWeekCalendarDays(
  weekStart: Date,
  todayKey: string,
  bcp47: string,
  jobsByDay: Record<string, ScheduledJob[]>,
): CalendarWeekDay[] {
  return Array.from({ length: 7 }, (_, idx) => {
    const d = new Date(weekStart);
    d.setDate(weekStart.getDate() + idx);
    const key = localDateKey(d);
    const label = d.toLocaleDateString(bcp47, {
      weekday: 'short',
      day: 'numeric',
      month: 'short',
    });
    return {
      key,
      label,
      isToday: key === todayKey,
      jobs: jobsByDay[key] ?? [],
    };
  });
}

/**
 * Computes the new ISO timestamp when a job is dropped onto `targetDayKey`, preserving
 * its original local HH:MM. Returns `null` if the resulting slot is in the past (<= now + 2m).
 */
export function computeDropRescheduleIso(
  origScheduledForIso: string,
  targetDayKey: string,
  nowMs = Date.now(),
): string | null {
  const orig = new Date(origScheduledForIso);
  const [yr, mo, da] = targetDayKey.split('-').map(Number);
  if (!yr || !mo || !da || !Number.isFinite(orig.getTime())) return null;
  const moved = new Date(yr, mo - 1, da, orig.getHours(), orig.getMinutes(), 0, 0);
  if (!Number.isFinite(moved.getTime()) || moved.getTime() <= nowMs + 2 * 60_000) {
    return null;
  }
  return moved.toISOString();
}

export function projectColorHue(projectId: string): number {
  let hash = 0;
  for (let i = 0; i < projectId.length; i += 1) {
    hash = (hash * 31 + projectId.charCodeAt(i)) % 360;
  }
  return Math.abs(hash);
}

export function statusTagClass(st: JobStatus): string {
  if (st === 'published') return 'tag-emerald';
  if (st === 'scheduled_native') return 'tag-accent';
  if (st === 'scheduled_queue' || st === 'publishing' || st === 'needs_review') return 'tag-amber';
  if (st === 'failed') return 'tag-danger';
  return 'tag-neutral';
}

export function jobDisplayTitle(job: ScheduledJob): string {
  const p = job.payload;
  if (p.kind === 'youtube' || p.kind === 'facebook') return p.title;
  if (p.kind === 'threads') return p.text.split('\n')[0]?.slice(0, 72) || job.id;
  return p.caption.split('\n')[0]?.slice(0, 72) || job.id;
}
