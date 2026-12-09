import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import {
  buildMonthCalendarCells,
  computeCalendarStats,
  computeDropRescheduleIso,
  detectScheduleConflicts,
  filterCalendarJobs,
  groupJobsByLocalDay,
  jobDisplayTitle,
  localDateKey,
  projectColorHue,
  startOfIsoWeek,
  statusTagClass,
} from '../src/lib/calendarModel.ts';
import type { ScheduledJob } from '../src/lib/types.ts';

function mkJob(overrides: Partial<ScheduledJob> = {}): ScheduledJob {
  return {
    id: overrides.id ?? 'job-1',
    project_id: overrides.project_id ?? null,
    profile_id: 'default',
    platform: overrides.platform ?? 'youtube',
    status: overrides.status ?? 'scheduled_queue',
    scheduled_for: overrides.scheduled_for ?? '2026-12-20T12:00:00.000Z',
    local_video_path: 'video.mp4',
    r2_object_key: null,
    remote_video_url: null,
    payload: overrides.payload ?? {
      kind: 'youtube',
      title: 'Episode 1',
      description: '',
      tags: [],
      category_id: '27',
      default_language: 'id',
      privacy_status: 'public',
      made_for_kids: false,
      contains_synthetic_media: false,
      thumbnail_path: null,
      caption_srt_path: null,
      playlist_id: null,
      publish_at: null,
      is_short: false,
      related_video_id: null,
      first_comment: null,
    },
    remote_post_id: null,
    release_url: null,
    error_message: null,
    error_category: null,
    attempts: 0,
    created_at: '2026-12-10T00:00:00.000Z',
    updated_at: '2026-12-10T00:00:00.000Z',
  };
}

describe('calendarModel pure helpers', () => {
  it('detects active same-platform schedule conflicts within 120 minutes', () => {
    const jobs = [
      mkJob({ id: 'a', platform: 'instagram', scheduled_for: '2026-12-20T10:00:00Z' }),
      mkJob({ id: 'b', platform: 'instagram', scheduled_for: '2026-12-20T11:30:00Z' }),
      mkJob({ id: 'c', platform: 'instagram', scheduled_for: '2026-12-20T15:00:00Z' }),
      // Different platform at same time must NOT conflict.
      mkJob({ id: 'd', platform: 'tiktok', scheduled_for: '2026-12-20T10:15:00Z' }),
      // Failed / published jobs must NOT trigger active conflict warnings.
      mkJob({
        id: 'e',
        platform: 'instagram',
        status: 'failed',
        scheduled_for: '2026-12-20T15:10:00Z',
      }),
    ];
    const conflicts = detectScheduleConflicts(jobs);
    assert.equal(conflicts.has('a'), true);
    assert.equal(conflicts.has('b'), true);
    assert.equal(conflicts.has('c'), false);
    assert.equal(conflicts.has('d'), false);
    assert.equal(conflicts.has('e'), false);
  });

  it('filters jobs by platform (including youtube_shorts) and status cleanly', () => {
    const ytLong = mkJob({ id: 'yt-1', platform: 'youtube', status: 'scheduled_native' });
    const ytShort = mkJob({
      id: 'sh-1',
      platform: 'youtube',
      status: 'needs_review',
      payload: {
        ...(ytLong.payload as Extract<ScheduledJob['payload'], { kind: 'youtube' }>),
        is_short: true,
        title: 'Short Hook',
      },
    });
    const igPub = mkJob({
      id: 'ig-1',
      platform: 'instagram',
      status: 'published',
      payload: {
        kind: 'instagram',
        caption: 'First line\nSecond line',
        share_to_feed: true,
        cover_url: null,
        thumb_offset_ms: 1500,
        is_trial_reel: false,
        is_ai_generated: false,
        first_comment: null,
      },
    });

    const list = [ytLong, ytShort, igPub];
    assert.deepEqual(
      filterCalendarJobs(list, 'youtube_shorts', 'all').map((j) => j.id),
      ['sh-1'],
    );
    assert.deepEqual(
      filterCalendarJobs(list, 'all', 'needs_review').map((j) => j.id),
      ['sh-1'],
    );
    assert.deepEqual(
      filterCalendarJobs(list, 'all', 'scheduled').map((j) => j.id),
      ['yt-1'],
    );

    const summary = computeCalendarStats(list);
    assert.equal(summary.stats.total, 3);
    assert.equal(summary.stats.scheduled, 1);
    assert.equal(summary.stats.published, 1);
    assert.equal(summary.stats.needsReview, 1);
    assert.equal(summary.byPlatform.youtube_shorts, 1);
    assert.equal(jobDisplayTitle(igPub), 'First line');
    assert.equal(statusTagClass('needs_review'), 'tag-amber');
    assert.ok(projectColorHue('proj-abc') >= 0 && projectColorHue('proj-abc') < 360);
  });

  it('builds complete Monday-aligned month grids and guards past drop targets', () => {
    const mon = startOfIsoWeek(new Date(2026, 11, 9)); // Wed Dec 9 2026
    assert.equal(mon.getDay(), 1);
    const byDay = groupJobsByLocalDay([
      mkJob({ id: 'j1', scheduled_for: new Date(2026, 11, 15, 19, 30).toISOString() }),
    ]);
    const cells = buildMonthCalendarCells(new Date(2026, 11, 1), localDateKey(new Date(2026, 11, 9)), byDay);
    assert.equal(cells.length % 7, 0);
    const dec15 = cells.find((c) => c.key === '2026-12-15');
    assert.equal(dec15?.jobs.length, 1);

    const nowMs = new Date(2026, 11, 15, 10, 0).getTime();
    const pastDrop = computeDropRescheduleIso(
      new Date(2026, 11, 15, 9, 0).toISOString(),
      '2026-12-14',
      nowMs,
    );
    assert.equal(pastDrop, null);

    const futureDrop = computeDropRescheduleIso(
      new Date(2026, 11, 15, 19, 30).toISOString(),
      '2026-12-22',
      nowMs,
    );
    assert.ok(futureDrop);
    assert.equal(localDateKey(futureDrop!), '2026-12-22');
  });
});
