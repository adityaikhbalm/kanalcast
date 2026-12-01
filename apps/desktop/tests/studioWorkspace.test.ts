import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import {
  parseWorkspaceSnapshot,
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

  it('parses valid workspace snapshots and rejects malformed payloads', () => {
    assert.equal(parseWorkspaceSnapshot('not json'), null);
    assert.equal(parseWorkspaceSnapshot(JSON.stringify({ schema_version: 1 })), null);
    const valid = parseWorkspaceSnapshot(
      JSON.stringify({ schema_version: 1, project: sampleProject }),
    );
    assert.equal(valid?.project.id, 'proj-1');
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
  });

  it('sanitizes project filenames safely for .kanalcast dialogs', () => {
    assert.equal(
      sanitizeProjectFileBaseName('Tidak Tidur 24 Jam: Ep/1?*'),
      'Tidak_Tidur_24_Jam_Ep_1',
    );
    assert.equal(sanitizeProjectFileBaseName('   '), 'kanalcast_project');
  });
});
