<script lang="ts">
  import { api, isTauriRuntime, openExternalUrl, saveLogExportDialog } from '../api';
  import FloatingToast from '../components/FloatingToast.svelte';
  import Icon from '../components/Icon.svelte';
  import { i18n } from '../i18n/index.svelte';
  import type {
    JobAttemptRecord,
    JobStatus,
    PublishErrorCategory,
    QueueRunSummary,
    ScheduledJob,
  } from '../types';

  interface Props {
    jobs: ScheduledJob[];
    onRefresh: () => Promise<void>;
    onOpenStudio: () => void;
    onScheduleDate?: (dateKey: string) => void;
    onOpenSettings?: (subTab: 'accounts' | 'advanced') => void;
  }

  let { jobs, onRefresh, onOpenStudio, onScheduleDate, onOpenSettings }: Props = $props();

  let viewMode = $state<'list' | 'week' | 'calendar'>('list');
  let filterPlatform = $state<string>('all');
  let filterStatus = $state<'all' | 'scheduled' | 'published' | 'needs_review' | 'failed'>('all');
  let selectedDateKey = $state<string | null>(null);
  let currentMonthDate = $state.raw(new Date(new Date().getFullYear(), new Date().getMonth(), 1));
  let currentWeekStart = $state.raw(startOfIsoWeek(new Date()));
  let draggedJobId = $state<string | null>(null);
  let dropTargetDay = $state<string | null>(null);
  let exportingLogs = $state(false);
  let inspectedJob = $state.raw<ScheduledJob | null>(null);
  let inspectedAttempts = $state.raw<JobAttemptRecord[]>([]);
  let loadingAttempts = $state(false);
  let inspectSeq = 0;
  let resolveUrlInput = $state('');
  let resolvingJob = $state(false);
  let inspectCardEl = $state<HTMLDivElement | null>(null);
  let inspectCloseBtnEl = $state<HTMLButtonElement | null>(null);
  let inspectReturnFocusEl: HTMLElement | null = null;
  const JOBS_PER_PAGE = 50;
  let jobsPage = $state(0);

  function startOfIsoWeek(base: Date): Date {
    const d = new Date(base.getFullYear(), base.getMonth(), base.getDate());
    const offset = (d.getDay() + 6) % 7; // Monday = 0
    d.setDate(d.getDate() - offset);
    return d;
  }

  let running = $state(false);
  let retryingId = $state<string | null>(null);
  let reschedulingId = $state<string | null>(null);
  let rescheduleValue = $state('');
  let savingReschedule = $state(false);
  let confirmingCancelId = $state<string | null>(null);
  let confirmingDeleteId = $state<string | null>(null);
  let runSummary = $state.raw<QueueRunSummary | null>(null);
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

  let nowDateKey = $state(localDateKey(new Date()));
  let todayKey = $derived(nowDateKey);

  let baseFilteredJobs = $derived.by(() => {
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
      } else if (filterStatus === 'needs_review' && j.status !== 'needs_review') {
        return false;
      } else if (filterStatus === 'failed' && j.status !== 'failed') {
        return false;
      }
      return true;
    });
  });

  let jobsByDay = $derived.by(() => {
    const map: Record<string, ScheduledJob[]> = {};
    for (const j of baseFilteredJobs) {
      const k = localDateKey(j.scheduled_for);
      (map[k] ??= []).push(j);
    }
    return map;
  });

  let filteredJobs = $derived.by(() => {
    if (!selectedDateKey) return baseFilteredJobs;
    return jobsByDay[selectedDateKey] ?? [];
  });

  let totalJobPages = $derived(Math.max(1, Math.ceil(filteredJobs.length / JOBS_PER_PAGE)));
  let clampedJobPage = $derived(Math.min(jobsPage, totalJobPages - 1));
  let pagedFilteredJobs = $derived.by(() => {
    const start = clampedJobPage * JOBS_PER_PAGE;
    return filteredJobs.slice(start, start + JOBS_PER_PAGE);
  });

  $effect(() => {
    if (inspectedJob) {
      queueMicrotask(() => inspectCloseBtnEl?.focus());
    }
  });

  function closeInspectModal() {
    inspectedJob = null;
    const prev = inspectReturnFocusEl;
    inspectReturnFocusEl = null;
    queueMicrotask(() => prev?.focus());
  }

  function handleInspectKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      closeInspectModal();
      return;
    }
    if (e.key === 'Tab' && inspectCardEl) {
      const focusables = Array.from(
        inspectCardEl.querySelectorAll<HTMLElement>(
          'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])',
        ),
      );
      if (focusables.length === 0) return;
      const first = focusables[0];
      const last = focusables[focusables.length - 1];
      if (e.shiftKey && document.activeElement === first) {
        e.preventDefault();
        last.focus();
      } else if (!e.shiftKey && document.activeElement === last) {
        e.preventDefault();
        first.focus();
      }
    }
  }

  let statsAndCounts = $derived.by(() => {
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
      if (
        j.status === 'scheduled_native' ||
        j.status === 'scheduled_queue' ||
        j.status === 'publishing'
      ) {
        scheduled++;
      } else if (j.status === 'published') {
        published++;
      } else if (j.status === 'needs_review') {
        needsReview++;
      } else if (j.status === 'failed') {
        failed++;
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
  });

  // Detect active scheduled slots on the same platform within 120 minutes using O(N log N) sorting.
  let conflictJobIds = $derived.by(() => {
    const conflicts = new Set<string>();
    const byPlatform = new Map<string, { id: string; ms: number }[]>();
    for (const j of jobs) {
      if (
        j.status !== 'scheduled_native' &&
        j.status !== 'scheduled_queue' &&
        j.status !== 'publishing'
      ) {
        continue;
      }
      const ms = new Date(j.scheduled_for).getTime();
      if (!Number.isFinite(ms)) continue;
      let bucket = byPlatform.get(j.platform);
      if (!bucket) {
        bucket = [];
        byPlatform.set(j.platform, bucket);
      }
      bucket.push({ id: j.id, ms });
    }
    const TWO_HOURS_MS = 120 * 60 * 1000;
    for (const items of byPlatform.values()) {
      if (items.length < 2) continue;
      items.sort((a, b) => a.ms - b.ms);
      for (let i = 1; i < items.length; i++) {
        if (items[i].ms - items[i - 1].ms < TWO_HOURS_MS) {
          conflicts.add(items[i - 1].id);
          conflicts.add(items[i].id);
        }
      }
    }
    return conflicts;
  });

  function isJobDraggable(job: ScheduledJob): boolean {
    return job.status === 'scheduled_queue' || job.status === 'failed';
  }

  function projectColorHue(projectId: string): number {
    let hash = 0;
    for (let i = 0; i < projectId.length; i++) {
      hash = (hash * 31 + projectId.charCodeAt(i)) % 360;
    }
    return Math.abs(hash);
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

  async function handleDayDrop(e: DragEvent, targetDayKey: string) {
    e.preventDefault();
    const id = draggedJobId || e.dataTransfer?.getData('text/plain') || null;
    draggedJobId = null;
    dropTargetDay = null;
    if (!id) return;
    if (targetDayKey < todayKey) {
      toast = { kind: 'err', text: i18n.t.calendar.dragPastBlocked };
      return;
    }
    const job = jobs.find((j) => j.id === id);
    if (!job || !isJobDraggable(job)) return;
    if (localDateKey(job.scheduled_for) === targetDayKey) return;
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const orig = new Date(job.scheduled_for);
    const [yr, mo, da] = targetDayKey.split('-').map(Number);
    const moved = new Date(yr, mo - 1, da, orig.getHours(), orig.getMinutes(), 0, 0);
    if (!Number.isFinite(moved.getTime()) || moved.getTime() <= Date.now() + 2 * 60_000) {
      toast = { kind: 'err', text: i18n.t.calendar.dragPastBlocked };
      return;
    }
    try {
      await api.rescheduleJob(job.id, moved.toISOString());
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

  async function openInspectModal(job: ScheduledJob) {
    if (!inspectedJob && typeof document !== 'undefined') {
      inspectReturnFocusEl = document.activeElement as HTMLElement | null;
    }
    const seq = ++inspectSeq;
    inspectedJob = job;
    resolveUrlInput = job.release_url ?? '';
    inspectedAttempts = [];
    if (!isTauriRuntime()) return;
    loadingAttempts = true;
    try {
      const attempts = await api.listJobAttempts(job.id);
      if (seq === inspectSeq && inspectedJob?.id === job.id) {
        inspectedAttempts = attempts;
      }
    } catch (err) {
      if (seq === inspectSeq) {
        toast = { kind: 'err', text: String(err) };
      }
    } finally {
      if (seq === inspectSeq) {
        loadingAttempts = false;
      }
    }
  }

  async function handleResolveNeedsReview(markPublished: boolean) {
    const target = inspectedJob;
    if (!target) return;
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const targetId = target.id;
    const seq = ++inspectSeq;
    resolvingJob = true;
    try {
      const updated = await api.resolveNeedsReviewJob(
        targetId,
        markPublished,
        markPublished ? resolveUrlInput.trim() || null : null,
      );
      if (seq === inspectSeq && inspectedJob?.id === targetId) {
        inspectedJob = updated;
        inspectedAttempts = await api.listJobAttempts(updated.id);
      }
      await onRefresh();
      toast = {
        kind: 'ok',
        text: markPublished
          ? i18n.t.calendar.resolvedPublishedMsg
          : i18n.t.calendar.resolvedUnlockedMsg,
      };
    } catch (err) {
      toast = { kind: 'err', text: String(err) };
    } finally {
      if (seq === inspectSeq) {
        resolvingJob = false;
      }
    }
  }

  async function handleDismissNeedsReview() {
    const target = inspectedJob;
    if (!target || target.status !== 'needs_review') return;
    if (!isTauriRuntime()) {
      toast = { kind: 'err', text: i18n.t.studio.errPreviewNoTauri };
      return;
    }
    const targetId = target.id;
    const seq = ++inspectSeq;
    resolvingJob = true;
    try {
      const cancelled = await api.cancelJob(targetId);
      if (seq === inspectSeq && inspectedJob?.id === targetId) {
        inspectedJob = cancelled;
      }
      await onRefresh();
      toast = { kind: 'ok', text: i18n.t.calendar.cancelSuccess };
    } catch (err) {
      toast = { kind: 'err', text: String(err) };
    } finally {
      if (seq === inspectSeq) {
        resolvingJob = false;
      }
    }
  }

  function remediationHintFor(cat: PublishErrorCategory | null | undefined): string {
    if (cat === 'auth_expired') {
      return i18n.locale === 'en'
        ? 'Reconnect OAuth token in Settings -> Accounts.'
        : 'Sambungkan ulang token OAuth di Pengaturan -> Akun & OAuth.';
    }
    if (cat === 'rate_limited') {
      return i18n.locale === 'en'
        ? 'Spread scheduled slots further apart and wait before retrying.'
        : 'Beri jarak waktu lebih longgar antar jadwal lalu ulangi nanti.';
    }
    if (cat === 'media_invalid') {
      return i18n.locale === 'en'
        ? 'Verify video codec (H.264), duration, aspect ratio, or file path.'
        : 'Periksa codec video (H.264), durasi, rasio layar, atau keberadaan file.';
    }
    if (cat === 'network_ambiguous') {
      return i18n.locale === 'en'
        ? 'Check the platform first to verify whether the post went live before retrying.'
        : 'Cek platform tujuan terlebih dahulu apakah post sudah tayang sebelum retry.';
    }
    if (cat === 'quota_exceeded') {
      return i18n.locale === 'en'
        ? 'Rolling 24h API quota reached; reschedule to the next window.'
        : 'Kuota API 24 jam tercapai; pindahkan jadwal ke jendela waktu berikutnya.';
    }
    if (cat === 'permission_denied') {
      return i18n.locale === 'en'
        ? 'Check platform API permissions, privacy lock, or app audit status.'
        : 'Periksa izin API platform, kunci privasi, atau status audit aplikasi.';
    }
    return i18n.locale === 'en'
      ? 'Inspect the attempt log details below and retry when ready.'
      : 'Periksa detail riwayat percobaan di bawah lalu ulangi jika siap.';
  }

  let stats = $derived(statsAndCounts.stats);

  function countForFilter(key: string): number {
    return statsAndCounts.byPlatform[key] ?? 0;
  }

  let selectedDateIsPast = $derived(selectedDateKey !== null && selectedDateKey < todayKey);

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

  let weekDays = $derived.by(() => {
    return Array.from({ length: 7 }, (_, idx) => {
      const d = new Date(currentWeekStart);
      d.setDate(currentWeekStart.getDate() + idx);
      const key = localDateKey(d);
      const label = d.toLocaleDateString(i18n.bcp47, {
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
  });

  let weekRangeTitle = $derived.by(() => {
    const start = weekDays[0];
    const end = weekDays[6];
    if (!start || !end) return '';
    return `${start.label} - ${end.label}`;
  });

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

  function statusClass(st: JobStatus): string {
    if (st === 'published') return 'tag-emerald';
    if (st === 'scheduled_native') return 'tag-accent';
    if (st === 'scheduled_queue' || st === 'publishing' || st === 'needs_review') return 'tag-amber';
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

<svelte:window
  onfocus={() => (nowDateKey = localDateKey(new Date()))}
  onkeydown={(e) => {
    if (inspectedJob && e.key === 'Escape') {
      e.preventDefault();
      inspectedJob = null;
    }
  }}
/>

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

  <!-- Visual Weekly Calendar Strip -->
  {#if viewMode === 'week'}
    <section class="panel cal-grid-panel">
      <div class="month-head">
        <div class="month-nav-group">
          <button
            type="button"
            class="btn btn-sm"
            aria-label={i18n.t.calendar.prevWeekAria}
            onclick={() => shiftWeek(-1)}
          >
            &lt;
          </button>
          <button type="button" class="btn btn-sm" onclick={jumpToTodayWeek}>
            {i18n.t.calendar.todayBtn}
          </button>
          <button
            type="button"
            class="btn btn-sm"
            aria-label={i18n.t.calendar.nextWeekAria}
            onclick={() => shiftWeek(1)}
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
            ondragleave={() => {
              if (dropTargetDay === day.key) dropTargetDay = null;
            }}
            ondrop={(e) => void handleDayDrop(e, day.key)}
            role="region"
            aria-label={day.label}
          >
            <button
              type="button"
              class="week-col-head"
              aria-pressed={selectedDateKey === day.key}
              onclick={() => (selectedDateKey = selectedDateKey === day.key ? null : day.key)}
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
                  class="week-job-chip {statusClass(wj.status)} {isJobDraggable(wj) ? 'draggable-chip' : ''}"
                  onclick={() => (selectedDateKey = day.key)}
                  title={jobTitle(wj)}
                >
                  <span class="week-job-plat">{jobShortPlatform(wj)}</span>
                  <span class="week-job-title">{jobTitle(wj)}</span>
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
  {/if}

  <!-- Visual Monthly Calendar Grid -->
  {#if viewMode === 'calendar'}
    <section class="panel cal-grid-panel">
      <div class="month-head">
        <div class="month-nav-group">
          <button
            type="button"
            class="btn btn-sm"
            aria-label={i18n.t.calendar.prevMonthAria}
            onclick={() => shiftMonth(-1)}
          >
            &lt;
          </button>
          <button type="button" class="btn btn-sm" onclick={jumpToTodayMonth}>
            {i18n.t.calendar.todayBtn}
          </button>
          <button
            type="button"
            class="btn btn-sm"
            aria-label={i18n.t.calendar.nextMonthAria}
            onclick={() => shiftMonth(1)}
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
              ondragleave={() => {
                if (dropTargetDay === cell.key) dropTargetDay = null;
              }}
              ondrop={(e) => void handleDayDrop(e, cell.key)}
            >
              <button
                type="button"
                class="day-top day-select-btn"
                aria-pressed={selectedDateKey === cell.key}
                onclick={() => (selectedDateKey = selectedDateKey === cell.key ? null : cell.key)}
              >
                <span class="day-num mono">{cell.day}</span>
                {#if cell.jobs.length > 0}
                  <span class="day-count mono">{cell.jobs.length}</span>
                {/if}
              </button>
              <div class="day-pills" role="list">
                {#each cell.jobs.slice(0, 3) as cj}
                  <span
                    class="day-pill {statusClass(cj.status)} {isJobDraggable(cj) ? 'draggable-chip' : ''}"
                    draggable={isJobDraggable(cj)}
                    role="listitem"
                    ondragstart={(e) => handleJobDragStart(e, cj)}
                    ondragend={() => {
                      draggedJobId = null;
                      dropTargetDay = null;
                    }}
                  >
                    {jobShortPlatform(cj)}
                  </span>
                {/each}
              </div>
            </div>
        {/each}
      </div>
    </section>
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
                    <span>{jobTitle(job)}</span>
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
                    {#if job.status === 'needs_review' || job.status === 'failed' || job.attempts > 0}
                      <button
                        type="button"
                        class="btn btn-sm {job.status === 'needs_review' ? 'btn-amber' : ''}"
                        onclick={() => void openInspectModal(job)}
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

  {#if inspectedJob}
    <div
      class="inspect-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label={i18n.t.calendar.inspectModalTitle}
      tabindex="-1"
      onclick={(e) => {
        if (e.target === e.currentTarget) closeInspectModal();
      }}
      onkeydown={handleInspectKeydown}
    >
      <div bind:this={inspectCardEl} class="inspect-card panel">
        <div class="inspect-head">
          <div>
            <h3 class="section-title">{i18n.t.calendar.inspectModalTitle}</h3>
            <p class="inspect-sub">
              {jobPlatformLabel(inspectedJob)} · {jobTitle(inspectedJob)}
            </p>
          </div>
          <button
            bind:this={inspectCloseBtnEl}
            type="button"
            class="btn btn-sm btn-ghost"
            onclick={closeInspectModal}
            aria-label={i18n.t.chrome.closeBtn}
          >
            <Icon name="close" size={15} />
          </button>
        </div>

        {#if inspectedJob.status === 'needs_review'}
          <div class="banner banner-amber">
            <div>
              <strong>{i18n.t.calendar.statusLabels.needs_review}</strong>
              <p class="inspect-note">{i18n.t.calendar.needsReviewBanner}</p>
              <div class="resolve-form">
                <input
                  class="input mono"
                  bind:value={resolveUrlInput}
                  placeholder={i18n.t.calendar.releaseUrlOptionalPlaceholder}
                />
                <div class="resolve-btns">
                  <button
                    type="button"
                    class="btn btn-sm btn-primary"
                    disabled={resolvingJob}
                    onclick={() => void handleResolveNeedsReview(true)}
                  >
                    {i18n.t.calendar.markPublishedBtn}
                  </button>
                  <button
                    type="button"
                    class="btn btn-sm btn-amber"
                    disabled={resolvingJob}
                    onclick={() => void handleResolveNeedsReview(false)}
                  >
                    {i18n.t.calendar.unlockRetryBtn}
                  </button>
                  <button
                    type="button"
                    class="btn btn-sm btn-ghost"
                    disabled={resolvingJob}
                    onclick={() => void handleDismissNeedsReview()}
                  >
                    {i18n.t.calendar.cancelBtn}
                  </button>
                </div>
              </div>
            </div>
          </div>
        {/if}

        {#if inspectedJob.error_category || inspectedJob.error_message}
          <div class="remediation-box">
            <div class="remediation-head">
              <strong>{i18n.t.calendar.remediationLabel}</strong>
              {#if inspectedJob.error_category}
                <span class="tag tag-danger mono">{inspectedJob.error_category}</span>
              {/if}
            </div>
            <p class="inspect-note">{remediationHintFor(inspectedJob.error_category)}</p>
            {#if inspectedJob.error_category === 'auth_expired' && onOpenSettings}
              <button
                type="button"
                class="btn btn-sm btn-primary"
                onclick={() => {
                  inspectedJob = null;
                  onOpenSettings?.('accounts');
                }}
              >
                {i18n.t.calendar.openAccountsSettingsBtn}
              </button>
            {/if}
          </div>
        {/if}

        <div class="attempts-section">
          <h4 class="attempts-title">{i18n.t.calendar.attemptsHeading}</h4>
          {#if loadingAttempts}
            <p class="inspect-note">...</p>
          {:else if inspectedAttempts.length === 0}
            <p class="inspect-note">{i18n.t.calendar.attemptsEmpty}</p>
          {:else}
            <div class="attempts-list">
              {#each inspectedAttempts as att (att.id)}
                <div class="attempt-row">
                  <div class="attempt-top mono">
                    <span>#{att.attempt_no} · {i18n.formatDateTime(att.attempted_at)}</span>
                    <span
                      class="tag {att.outcome === 'ok'
                        ? 'tag-emerald'
                        : att.outcome === 'needs_review'
                          ? 'tag-amber'
                          : 'tag-danger'}"
                    >
                      {att.outcome}{att.http_status ? ` (${att.http_status})` : ''}
                    </span>
                  </div>
                  <p class="attempt-msg">{att.message}</p>
                </div>
              {/each}
            </div>
          {/if}
        </div>
      </div>
    </div>
  {/if}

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

  .inspect-backdrop {
    position: fixed;
    inset: 0;
    z-index: 95;
    background: rgba(6, 9, 14, 0.72);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 20px;
  }

  .inspect-card {
    width: min(640px, 100%);
    max-height: 88vh;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .inspect-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
  }

  .inspect-sub {
    margin: 4px 0 0 0;
    font-size: 12.5px;
    color: var(--text-muted);
  }

  .inspect-note {
    margin: 5px 0 0 0;
    font-size: 12.5px;
    color: var(--text-secondary);
    line-height: 1.45;
  }

  .resolve-form {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin-top: 10px;
  }

  .resolve-btns {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .remediation-box {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 8px;
    padding: 11px 12px;
    border-radius: var(--radius-md);
    background: var(--bg-surface);
    border: 1px solid var(--border);
  }

  .remediation-head {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 13px;
  }

  .attempts-section {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .attempts-title {
    margin: 0;
    font-size: 13px;
    font-weight: 700;
  }

  .attempts-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .attempt-row {
    padding: 9px 11px;
    border-radius: var(--radius-sm);
    background: var(--bg-inset);
    border: 1px solid var(--border);
  }

  .attempt-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .attempt-msg {
    margin: 5px 0 0 0;
    font-size: 12px;
    color: var(--text-secondary);
    word-break: break-word;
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
    color: var(--accent-text);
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
    background: var(--accent);
    border-color: var(--accent);
    color: var(--accent-ink);
  }

  .filter-btn.active .filter-count {
    background: rgba(255, 255, 255, 0.22);
    border-color: transparent;
    color: var(--accent-ink);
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

  @media (max-width: 960px) {
    .week-grid {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }

  @media (max-width: 820px) {
    .summary-strip {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
    .delivery-cards {
      grid-template-columns: minmax(0, 1fr);
    }
    .day-cell {
      min-height: 54px;
      padding: 4px;
    }
  }
</style>
