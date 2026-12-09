import type { ClipResult, StudioTarget } from './types';

export interface BatchScheduleSlot {
  target: StudioTarget;
  scheduledIso: string;
}

export interface DripScheduleSlot {
  clip: ClipResult;
  target: StudioTarget;
  scheduledIso: string;
}

const MAX_STAGGER_SEC = 36_000_000;

/**
 * Computes deterministic staggered ISO-8601 timestamps for a multi-platform batch dispatch.
 */
export function buildBatchSchedulePlan(
  selectedTargets: StudioTarget[],
  baseMs: number,
  staggerSeconds: number,
): BatchScheduleSlot[] | { error: 'invalid_time' } {
  if (!Number.isFinite(baseMs)) {
    return { error: 'invalid_time' };
  }
  const safeStaggerSec = Number.isFinite(staggerSeconds)
    ? Math.max(0, Math.min(MAX_STAGGER_SEC, Math.floor(staggerSeconds)))
    : 0;

  const slots: BatchScheduleSlot[] = [];
  for (let idx = 0; idx < selectedTargets.length; idx += 1) {
    const targetMs = baseMs + idx * safeStaggerSec * 1000;
    const targetDate = new Date(targetMs);
    if (!Number.isFinite(targetMs) || Number.isNaN(targetDate.getTime())) {
      return { error: 'invalid_time' };
    }
    slots.push({
      target: selectedTargets[idx],
      scheduledIso: targetDate.toISOString(),
    });
  }
  return slots;
}

/**
 * Computes deterministic multi-day drip campaign slots across rendered 9:16 clips
 * and selected short-form targets, staggering platforms by +30 minutes per clip day.
 */
export function buildDripSchedulePlan(
  renderedClips: ClipResult[],
  shortTargets: StudioTarget[],
  intervalDays: number,
  hourLocal: number,
  now = new Date(),
): DripScheduleSlot[] {
  const safeInterval = Number.isFinite(intervalDays) ? Math.max(1, Math.floor(intervalDays)) : 1;
  const safeHour = Number.isFinite(hourLocal) ? Math.min(23, Math.max(0, Math.floor(hourLocal))) : 19;

  const startDate = new Date(now.getTime());
  startDate.setDate(startDate.getDate() + 1);
  startDate.setHours(safeHour, 0, 0, 0);

  const orderedClips = [...renderedClips].reverse();
  const slots: DripScheduleSlot[] = [];

  for (let cIdx = 0; cIdx < orderedClips.length; cIdx += 1) {
    const clip = orderedClips[cIdx];
    const dayOffset = cIdx * safeInterval;
    for (let pIdx = 0; pIdx < shortTargets.length; pIdx += 1) {
      const slotDate = new Date(startDate.getTime());
      slotDate.setDate(slotDate.getDate() + dayOffset);
      slotDate.setMinutes(slotDate.getMinutes() + pIdx * 30);
      slots.push({
        clip,
        target: shortTargets[pIdx],
        scheduledIso: slotDate.toISOString(),
      });
    }
  }
  return slots;
}
