import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import {
  computeMontageDurationSec,
  interpolatedCenterNorm,
  parseWorkspaceSnapshot,
  reorderMontageSegments,
  requiredVisionModelsFor,
  resolveTargetMediaChoice,
  sanitizeProjectFileBaseName,
  upsertManualTrackKeyframe,
} from '../src/lib/studioWorkspace.ts';
import type { ClipResult, ProjectImport } from '../src/lib/types.ts';

const sampleProject: ProjectImport = {
  id: 'proj-1',
  name: 'Tidak Tidur 24 Jam',
  root_dir: 'D:\\Videos',
  master_video_path: 'D:\\Videos\\master.mp4',
  share_video_path: null,
  narration_text: '',
  chapters: [],
  recommended_clips: [],
  probe: {
    path: 'D:\\Videos\\master.mp4',
    width: 1920,
    height: 1080,
    duration_sec: 306,
    fps: 30,
    video_codec: 'h264',
    audio_codec: 'aac',
    size_bytes: 50_000_000,
    bitrate_kbps: 1500,
  },
  created_at: '2026-12-01T00:00:00Z',
};

const sampleClip: ClipResult = {
  output_path: 'D:\\Videos\\kanalcast_exports\\clip_1.mp4',
  thumbnail_path: null,
  duration_sec: 28.1,
  width: 1080,
  height: 1920,
  size_bytes: 12_000_000,
  face_tracked: true,
  karaoke_burned: true,
};

describe('studioWorkspace helpers', () => {
  it('resolves YouTube to 16:9 master and short-form targets with explicit clip/warnings', () => {
    const ytRes = resolveTargetMediaChoice({
      target: 'youtube',
      project: sampleProject,
      renderedClips: [sampleClip],
      activeClip: sampleClip,
      overrides: {},
    });
    assert.equal(ytRes.sourceKind, 'master_16x9');
    assert.equal(ytRes.path, sampleProject.master_video_path);
    assert.equal(ytRes.needsVerticalWarning, false);

    const shortsWithClip = resolveTargetMediaChoice({
      target: 'youtube_shorts',
      project: sampleProject,
      renderedClips: [sampleClip],
      activeClip: sampleClip,
      overrides: {},
    });
    assert.equal(shortsWithClip.sourceKind, 'rendered_clip');
    assert.equal(shortsWithClip.isVertical, true);
    assert.equal(shortsWithClip.needsVerticalWarning, false);

    const shortsWithoutClip = resolveTargetMediaChoice({
      target: 'youtube_shorts',
      project: sampleProject,
      renderedClips: [],
      activeClip: null,
      overrides: {},
    });
    assert.equal(shortsWithoutClip.sourceKind, 'master_16x9');
    assert.equal(shortsWithoutClip.needsVerticalWarning, true);

    const explicitMasterOnIg = resolveTargetMediaChoice({
      target: 'instagram',
      project: sampleProject,
      renderedClips: [sampleClip],
      activeClip: sampleClip,
      overrides: { instagram: 'master' },
    });
    assert.equal(explicitMasterOnIg.sourceKind, 'master_16x9');
    assert.equal(explicitMasterOnIg.needsVerticalWarning, true);
  });

  it('parses valid workspace snapshots from both JSON strings and pre-parsed objects', () => {
    assert.equal(parseWorkspaceSnapshot('not json'), null);
    assert.equal(parseWorkspaceSnapshot(JSON.stringify({ schema_version: 1 })), null);
    assert.equal(parseWorkspaceSnapshot({ schema_version: 1 }), null);
    const valid = parseWorkspaceSnapshot(
      JSON.stringify({ schema_version: 1, project: sampleProject }),
    );
    assert.equal(valid?.project.id, 'proj-1');
    const validObj = parseWorkspaceSnapshot({
      schema_version: 1,
      project: sampleProject,
      word_count: 142,
    });
    assert.equal(validObj?.project.id, 'proj-1');
    assert.equal(validObj?.word_count, 142);
  });

  it('inserts and replaces manual focus keyframes cleanly within 0.35s tolerance', () => {
    const initial = [
      { time_sec: 0, center_x_norm: 0.5, confidence: 0.8, scene_cut: false },
      { time_sec: 5, center_x_norm: 0.5, confidence: 0.8, scene_cut: false },
    ];
    const updated = upsertManualTrackKeyframe(initial, 5.1, 0.25, 30);
    assert.equal(updated.length, 2);
    assert.equal(updated[1].center_x_norm, 0.25);

    const clamped = upsertManualTrackKeyframe(updated, 12.0, 0.99, 30);
    assert.equal(clamped.length, 3);
    assert.equal(clamped[2].center_x_norm, 0.84);

    assert.equal(interpolatedCenterNorm(2.5, initial), 0.5);
    assert.equal(
      interpolatedCenterNorm(2.5, [
        { time_sec: 0, center_x_norm: 0.2, confidence: 1, scene_cut: false },
        { time_sec: 5, center_x_norm: 0.8, confidence: 1, scene_cut: false },
      ]),
      0.5,
    );
    assert.equal(
      interpolatedCenterNorm(2.5, [
        { time_sec: 0, center_x_norm: 0.2, confidence: 1, scene_cut: false },
        { time_sec: 5, center_x_norm: 0.8, confidence: 1, scene_cut: true },
      ]),
      0.2,
    );
  });

  it('sanitizes project filenames safely for .kanalcast dialogs', () => {
    assert.equal(
      sanitizeProjectFileBaseName('Tidak Tidur 24 Jam: Ep/1?*'),
      'Tidak_Tidur_24_Jam_Ep_1',
    );
    assert.equal(sanitizeProjectFileBaseName('   '), 'kanalcast_project');
  });

  it('computes montage duration for hard cuts and crossfade transitions', () => {
    const segs = [
      { start_sec: 0, end_sec: 8, role: 'Hook', note: '' },
      { start_sec: 45, end_sec: 60, role: 'Inti', note: '' },
      { start_sec: 110, end_sec: 122, role: 'Klimaks', note: '' },
    ];
    assert.equal(computeMontageDurationSec([], 'cut'), 0);
    assert.equal(computeMontageDurationSec(segs, 'cut'), 35);
    assert.equal(computeMontageDurationSec(segs, 'crossfade'), 34.6);
  });

  it('reorders montage segments safely without mutating input or breaking on bad indices', () => {
    const segs = [
      { start_sec: 0, end_sec: 5, role: 'Hook', note: 'A' },
      { start_sec: 10, end_sec: 20, role: 'Inti', note: 'B' },
      { start_sec: 30, end_sec: 40, role: 'Penutup', note: 'C' },
    ];
    const moved = reorderMontageSegments(segs, 2, 0);
    assert.deepEqual(
      moved.map((s) => s.role),
      ['Penutup', 'Hook', 'Inti'],
    );
    assert.deepEqual(
      segs.map((s) => s.role),
      ['Hook', 'Inti', 'Penutup'],
    );
    const noop = reorderMontageSegments(segs, -1, 5);
    assert.deepEqual(
      noop.map((s) => s.role),
      ['Hook', 'Inti', 'Penutup'],
    );
  });

  it('maps vision subject mode and tier to expected model packs', () => {
    assert.deepEqual(requiredVisionModelsFor('auto', 'light'), [
      'yunet_face',
      'yolox_nano',
      'anime_head_n',
    ]);
    assert.deepEqual(requiredVisionModelsFor('human_animal', 'heavy'), ['yunet_face', 'yolox_m']);
    assert.deepEqual(requiredVisionModelsFor('anime_character', 'medium'), ['anime_head_s']);
  });

  it('preserves highlight montage fields in workspace snapshots', () => {
    const raw = JSON.stringify({
      schema_version: 1,
      project: sampleProject,
      clip_builder_mode: 'montage',
      montage_transition: 'crossfade',
      montage_segments: [
        { start_sec: 1, end_sec: 6, role: 'Hook', note: 'Intro' },
        { start_sec: 20, end_sec: 32, role: 'Klimaks', note: 'Peak' },
      ],
    });
    const parsed = parseWorkspaceSnapshot(raw);
    assert.equal(parsed?.clip_builder_mode, 'montage');
    assert.equal(parsed?.montage_transition, 'crossfade');
    assert.equal(parsed?.montage_segments?.length, 2);
  });

  it('normalizes missing project arrays and narration_text in older snapshots', () => {
    const raw = JSON.stringify({
      schema_version: 1,
      project: {
        id: 'legacy-1',
        name: 'Legacy Project',
        root_dir: 'D:\\Videos',
        master_video_path: null,
        share_video_path: null,
        created_at: '2026-01-01T00:00:00Z',
      },
      th_is_made_with_ai: true,
    });
    const parsed = parseWorkspaceSnapshot(raw);
    assert.ok(parsed);
    assert.deepEqual(parsed.project.chapters, []);
    assert.deepEqual(parsed.project.recommended_clips, []);
    assert.equal(parsed.project.narration_text, '');
    assert.equal(parsed.th_is_made_with_ai, true);
  });
});
