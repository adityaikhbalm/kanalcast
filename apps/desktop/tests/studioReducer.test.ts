import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import {
  appendSavedAtToJson,
  applyPresetToFramingState,
  buildStudioDirtyFingerprint,
  clampClipRange,
  computeSafeZoneBox,
  mutateMontageSegments,
  type StudioFramingState,
} from '../src/lib/studioReducer.ts';
import type { ClipPreset, ProjectImport, StudioWorkspaceSnapshot } from '../src/lib/types.ts';

function baseFramingState(): StudioFramingState {
  return {
    selectedPresetId: null,
    clipStart: 0,
    clipEnd: 30,
    clipCropMode: 'pad_blur',
    clipPanX: 0,
    autoTrackFace: false,
    burnSubtitles: true,
    karaokeSubtitles: true,
    subtitleStyle: 'cobalt',
    hookBannerText: '',
  };
}

describe('studioReducer pure helpers', () => {
  it('clamps clip range against NaN, negative bounds, and duration limits', () => {
    assert.deepEqual(clampClipRange(-5, 999, 60), { startSec: 0, endSec: 60 });
    assert.deepEqual(clampClipRange(Number.NaN, Number.POSITIVE_INFINITY, 45), {
      startSec: 0,
      endSec: 45,
    });
    assert.deepEqual(clampClipRange(20, 10, 120), { startSec: 20, endSec: 21 });
  });

  it('computes normalized 9:16 safe-zone box and respects padding modes', () => {
    const centered = computeSafeZoneBox('crop', 0, 1920, 1080);
    assert.equal(centered.showSideDimmers, true);
    assert.ok(centered.widthFrac > 0.3 && centered.widthFrac < 0.35);

    const rightEdge = computeSafeZoneBox('crop', 5.0, 1920, 1080);
    assert.ok(Math.abs(rightEdge.leftFrac + rightEdge.widthFrac - 1) < 1e-6);

    const padBlur = computeSafeZoneBox('pad_blur', 0.8, 1920, 1080);
    assert.equal(padBlur.showSideDimmers, false);
    assert.equal(padBlur.widthFrac, 1);
  });

  it('mutates montage segments immutably across add, reorder, update, remove, and clear', () => {
    const s1 = { start_sec: 0, end_sec: 6, role: 'Hook', note: 'Opening' };
    const s2 = { start_sec: 15, end_sec: 25, role: 'Inti', note: 'Core' };
    const invalid = { start_sec: 10, end_sec: 10.2, role: 'TooShort', note: '' };

    let list = mutateMontageSegments([], { type: 'add', segment: s1 });
    list = mutateMontageSegments(list, { type: 'add', segment: invalid });
    assert.equal(list.length, 1);

    list = mutateMontageSegments(list, { type: 'add', segment: s2 });
    assert.equal(list.length, 2);

    const movedUp = mutateMontageSegments(list, { type: 'moveUp', index: 1 });
    assert.deepEqual(
      movedUp.map((s) => s.role),
      ['Inti', 'Hook'],
    );
    assert.deepEqual(
      list.map((s) => s.role),
      ['Hook', 'Inti'],
    );

    const movedDown = mutateMontageSegments(movedUp, { type: 'moveDown', index: 0 });
    assert.deepEqual(
      movedDown.map((s) => s.role),
      ['Hook', 'Inti'],
    );

    const updated = mutateMontageSegments(movedDown, {
      type: 'update',
      index: 1,
      patch: { role: 'Payoff' },
    });
    assert.equal(updated[1].role, 'Payoff');

    const removed = mutateMontageSegments(updated, { type: 'remove', index: 0 });
    assert.deepEqual(
      removed.map((s) => s.role),
      ['Payoff'],
    );

    const cleared = mutateMontageSegments(removed, { type: 'clear' });
    assert.equal(cleared.length, 0);
  });

  it('applies preset to framing state and forces crop when auto_track_face is active', () => {
    const preset: ClipPreset = {
      id: 'viral-1',
      label: 'Hook',
      start_sec: 12.04,
      end_sec: 250,
      crop_mode: 'pad_solid',
      crop_x_offset: 0.35,
      burn_subtitles: false,
      target_lufs: -14,
      reason: 'High audio peak',
      auto_track_face: true,
      karaoke_subtitles: false,
      subtitle_style: 'amber',
      hook_banner_text: 'Jangan Lewatkan Ini',
    };

    const next = applyPresetToFramingState(baseFramingState(), preset, 90);
    assert.equal(next.selectedPresetId, 'viral-1');
    assert.equal(next.clipStart, 12);
    assert.equal(next.clipEnd, 90);
    assert.equal(next.clipCropMode, 'crop');
    assert.equal(next.autoTrackFace, true);
    assert.equal(next.burnSubtitles, false);
    assert.equal(next.subtitleStyle, 'amber');
    assert.equal(next.hookBannerText, 'Jangan Lewatkan Ini');
  });

  it('builds deterministic dirty fingerprints across workspace edits', () => {
    const project: ProjectImport = {
      id: 'p1',
      name: 'Demo',
      root_dir: 'D:\\Videos',
      master_video_path: 'D:\\Videos\\demo.mp4',
      share_video_path: null,
      narration_text: '',
      chapters: [],
      recommended_clips: [],
      probe: null,
      created_at: '2026-12-01T00:00:00Z',
    };
    const base: Omit<StudioWorkspaceSnapshot, 'saved_at'> = {
      schema_version: 1,
      project_path_input: 'D:\\Videos\\demo.mp4',
      project,
      seo: null,
      word_timestamps: [],
      audio_peaks: [],
      narration_source: 'metadata',
      script_file_name: null,
      ai_enhanced: false,
      rendered_clips: [],
      active_clip_path: null,
      selected_preset_id: null,
      publish_media_overrides: {},
      active_target: 'youtube_shorts',
      preview_stage_mode: 'source',
      left_tool_tab: 'clips',
      schedule_local: '',
      clip_builder_mode: 'standalone',
      montage_plans: [],
      selected_montage_id: null,
      montage_segments: [],
      montage_transition: 'cut',
      clip_start: 0,
      clip_end: 30,
      clip_crop_mode: 'crop',
      clip_pan_x: 0,
      auto_track_face: false,
      track_keyframes: [],
      manual_focus_count: 0,
      burn_subtitles: true,
      karaoke_subtitles: true,
      subtitle_style: 'cobalt',
      subtitle_font: 'Segoe UI',
      subtitle_position: 'bottom_safe',
      subtitle_font_size: 60,
      subtitle_max_words: 4,
      hook_banner_text: '',
      hook_banner_sec: 3.2,
      outro_cta_text: '',
      remove_silence: false,
      silence_threshold_db: -34,
      silence_min_sec: 0.65,
      voice_enhance: false,
      bgm_path: '',
      bgm_volume: 0.22,
      target_lufs: -14,
      show_progress_bar: false,
      watermark_path: '',
      watermark_opacity: 0.65,
      watermark_position: 'top_right',
      split_face_x_offset: 0,
      split_face_y_offset: 0,
      split_face_zoom: 1.5,
      output_fps: 30,
      hw_encoder: 'auto',
      yt_title: 'Judul Awal',
      yt_description: '',
      yt_tags_text: '',
      yt_privacy: 'private',
      yt_thumb_path: '',
      yt_srt_path: '',
      yt_playlist_id: '',
      yt_first_comment: '',
      shorts_title: '',
      shorts_description: '',
      shorts_tags_text: '',
      shorts_related_video_id: '',
      shorts_first_comment: '',
      ig_caption: '',
      ig_first_comment: '',
      tt_caption: '',
      fb_title: '',
      fb_caption: '',
      fb_as_reel: true,
      fb_first_comment: '',
      th_text: '',
      th_attach_video: false,
      th_topic_tag: '',
      th_reply_control: 'everyone',
    };
    const fp1 = buildStudioDirtyFingerprint(base);
    const fp2 = buildStudioDirtyFingerprint({ ...base, yt_title: 'Judul Baru' });
    assert.equal(fp1, buildStudioDirtyFingerprint(base));
    assert.notEqual(fp1, fp2);
  });

  it('appends saved_at to pre-serialized workspace JSON without re-serializing', () => {
    const baseJson = JSON.stringify({ yt_title: 'Test', count: 3 });
    const stamped = appendSavedAtToJson(baseJson, '2026-12-01T10:00:00.000Z');
    const parsed = JSON.parse(stamped) as { yt_title: string; count: number; saved_at: string };
    assert.equal(parsed.yt_title, 'Test');
    assert.equal(parsed.count, 3);
    assert.equal(parsed.saved_at, '2026-12-01T10:00:00.000Z');
    assert.equal(appendSavedAtToJson('{}', '2026-12-01T10:00:00.000Z'), '{"saved_at":"2026-12-01T10:00:00.000Z"}');
  });
});
