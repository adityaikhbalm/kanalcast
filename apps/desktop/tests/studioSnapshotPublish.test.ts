import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { buildStudioClipPresetPayload } from '../src/lib/studioPayloads.ts';
import { buildBatchSchedulePlan, buildDripSchedulePlan } from '../src/lib/studioPublish.ts';
import {
  collectSnapshotMediaPaths,
  DEFAULT_CLIPS_PERSISTED_STATE,
  DEFAULT_COMPOSER_PERSISTED_STATE,
  DEFAULT_PRO_STATE,
  extractHydrationSlices,
  sanitizeHookBannerSec,
  serializeWorkspaceState,
} from '../src/lib/studioSnapshot.ts';
import { computeNextTabIndex } from '../src/lib/tablistNav.ts';
import type { ClipResult, ProjectImport, StudioWorkspaceSnapshot } from '../src/lib/types';

function sampleProject(): ProjectImport {
  return {
    id: 'proj-1',
    name: 'Episode 1',
    root_dir: 'D:/Videos/Ep1',
    master_video_path: 'D:/Videos/Ep1/master.mp4',
    share_video_path: null,
    narration_text: 'Narasi',
    probe: {
      path: 'D:/Videos/Ep1/master.mp4',
      width: 1920,
      height: 1080,
      duration_sec: 120,
      fps: 30,
      video_codec: 'h264',
      audio_codec: 'aac',
      size_bytes: 5_000_000,
      bitrate_kbps: 4000,
    },
    chapters: [],
    recommended_clips: [],
  };
}

function sampleClip(name: string): ClipResult {
  return {
    output_path: `D:/Videos/Ep1/${name}.mp4`,
    width: 1080,
    height: 1920,
    duration_sec: 30,
    size_bytes: 2_000_000,
    crop_mode: 'crop',
    burned_subtitles: true,
    thumbnail_path: `D:/Videos/Ep1/${name}.jpg`,
  };
}

describe('studioSnapshot pure serialization and hydration', () => {
  it('roundtrips workspace state cleanly and preserves all fields including previously missed ones', () => {
    const project = sampleProject();
    const payload = serializeWorkspaceState(
      {
        projectPathInput: 'D:/Videos/Ep1/master.mp4',
        project,
        seo: null,
        wordCount: 42,
        audioPeaks: [{ time_sec: 12, energy: 0.9 }],
        narrationSource: 'whisper_audio',
        scriptFileName: null,
        aiEnhanced: true,
        previewStageMode: 'split',
        leftToolTab: 'clips',
      },
      { ...DEFAULT_PRO_STATE, hookBannerSec: 4.5, subtitleFontSize: 64 },
      {
        ...DEFAULT_COMPOSER_PERSISTED_STATE,
        ytTitle: 'Judul',
        lastPublishedShortId: 'short-999',
      },
      {
        ...DEFAULT_CLIPS_PERSISTED_STATE,
        manualFocusCount: 3,
        renderedClips: [sampleClip('c1')],
        activeClipPath: 'D:/Videos/Ep1/c1.mp4',
      },
    );

    const snap: StudioWorkspaceSnapshot = { ...payload, saved_at: '2026-12-09T00:00:00Z' };
    const hydrated = extractHydrationSlices(snap);
    assert.equal(hydrated.core.projectPathInput, 'D:/Videos/Ep1/master.mp4');
    assert.equal(hydrated.core.audioPeaks.length, 1);
    assert.equal(hydrated.composer.lastPublishedShortId, 'short-999');
    assert.equal(hydrated.clips.manualFocusCount, 3);
    assert.equal(hydrated.pro.hookBannerSec, 4.5);

    const paths = collectSnapshotMediaPaths(snap);
    assert.deepEqual(paths, [
      'D:/Videos/Ep1/master.mp4',
      'D:/Videos/Ep1/c1.mp4',
      'D:/Videos/Ep1/c1.jpg',
    ]);
  });

  it('sanitizes null/NaN/out-of-range hookBannerSec safely', () => {
    assert.equal(sanitizeHookBannerSec(null), 3.2);
    assert.equal(sanitizeHookBannerSec(Number.NaN), 3.2);
    assert.equal(sanitizeHookBannerSec(0.2), 1);
    assert.equal(sanitizeHookBannerSec(20), 8);

    const preset = buildStudioClipPresetPayload(
      {
        ...DEFAULT_PRO_STATE,
        clipStart: 0,
        clipEnd: 20,
        clipCropMode: 'pad_blur',
        clipPanX: 0,
        autoTrackFace: false,
        trackKeyframes: [],
        visionSubjectMode: 'auto',
        visionModelTier: 'light',
        hookBannerSec: null as unknown as number,
      },
      {},
      null,
    );
    assert.equal(preset.hook_banner_sec, 3.2);
  });
});

describe('studioPublish pure schedule planners', () => {
  it('builds staggered batch schedule slots and rejects invalid baseMs', () => {
    const baseMs = Date.parse('2026-12-10T10:00:00.000Z');
    const plan = buildBatchSchedulePlan(['youtube', 'instagram', 'tiktok'], baseMs, 7200);
    assert.ok(Array.isArray(plan));
    assert.equal(plan.length, 3);
    assert.equal(plan[0].scheduledIso, '2026-12-10T10:00:00.000Z');
    assert.equal(plan[1].scheduledIso, '2026-12-10T12:00:00.000Z');
    assert.equal(plan[2].scheduledIso, '2026-12-10T14:00:00.000Z');

    const bad = buildBatchSchedulePlan(['youtube'], Number.NaN, 3600);
    assert.deepEqual(bad, { error: 'invalid_time' });
  });

  it('builds drip campaign slots reversing clip order and staggering +30m per platform', () => {
    const clips = [sampleClip('newest'), sampleClip('oldest')];
    const now = new Date('2026-12-10T08:15:00.000Z');
    const slots = buildDripSchedulePlan(clips, ['youtube_shorts', 'tiktok'], 2, 19, now);
    assert.equal(slots.length, 4);
    assert.equal(slots[0].clip.output_path, 'D:/Videos/Ep1/oldest.mp4');
    assert.equal(slots[2].clip.output_path, 'D:/Videos/Ep1/newest.mp4');
    const diffPlatformMs = Date.parse(slots[1].scheduledIso) - Date.parse(slots[0].scheduledIso);
    assert.equal(diffPlatformMs, 30 * 60 * 1000);
    const diffDayMs = Date.parse(slots[2].scheduledIso) - Date.parse(slots[0].scheduledIso);
    assert.equal(diffDayMs, 2 * 24 * 60 * 60 * 1000);
  });
});

describe('tablistNav roving keyboard navigation', () => {
  it('wraps ArrowLeft/ArrowRight and handles Home/End', () => {
    assert.equal(computeNextTabIndex('ArrowRight', 2, 3), 0);
    assert.equal(computeNextTabIndex('ArrowLeft', 0, 3), 2);
    assert.equal(computeNextTabIndex('Home', 2, 3), 0);
    assert.equal(computeNextTabIndex('End', 0, 3), 2);
    assert.equal(computeNextTabIndex('Enter', 1, 3), null);
  });
});
