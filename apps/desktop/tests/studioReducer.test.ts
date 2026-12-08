import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import {
  appendSavedAtToJson,
  applyPresetToFramingState,
  buildClipExclusionList,
  buildMontageExclusionList,
  buildStudioDirtyFingerprint,
  hashStudioFingerprint,
  clampClipRange,
  computeSafeZoneBox,
  createManualClipPreset,
  createManualMontagePlan,
  mergeVariationClips,
  mergeVariationMontages,
  mutateMontageSegments,
  removeClipPreset,
  removeMontagePlan,
  syncMontagePlanSegments,
  updateClipPreset,
  updateMontagePlanMeta,
  type StudioFramingState,
} from '../src/lib/studioReducer.ts';
import type {
  ClipPreset,
  MontagePlan,
  ProjectImport,
  StudioWorkspaceSnapshot,
} from '../src/lib/types.ts';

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

    const h1 = hashStudioFingerprint(fp1);
    const h2 = hashStudioFingerprint(fp2);
    assert.equal(h1, hashStudioFingerprint(fp1));
    assert.notEqual(h1, h2);
    assert.ok(h1.length < 40, 'compact hash digest should not retain full JSON payload');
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

  it('merges clip variations without heavy overlap and resolves duplicate IDs', () => {
    const mkClip = (id: string, startSec: number, endSec: number, label = id): ClipPreset => ({
      id,
      label,
      start_sec: startSec,
      end_sec: endSec,
      crop_mode: 'pad_blur',
      crop_x_offset: 0,
      burn_subtitles: true,
      target_lufs: -14,
      reason: 'Hook',
    });

    const existing = [mkClip('ai-clip-1', 10, 42, 'Hook 1')];
    const incoming = [
      mkClip('ai-clip-1', 12, 44, 'Overlap dup'),
      mkClip('ai-clip-1', 90, 125, 'Fresh Clip'),
    ];
    const { merged, added } = mergeVariationClips(existing, incoming);
    assert.equal(merged.length, 2);
    assert.equal(added.length, 1);
    assert.equal(added[0].id, 'ai-clip-1-2');
    assert.equal(added[0].start_sec, 90);
  });

  it('removes clip preset cleanly and advances or preserves selection', () => {
    const mkClip = (id: string, startSec: number, endSec: number): ClipPreset => ({
      id,
      label: id,
      start_sec: startSec,
      end_sec: endSec,
      crop_mode: 'pad_blur',
      crop_x_offset: 0,
      burn_subtitles: true,
      target_lufs: -14,
      reason: '',
    });
    const list = [mkClip('c1', 0, 20), mkClip('c2', 30, 55), mkClip('c3', 70, 95)];

    const r1 = removeClipPreset(list, 'c1', 'c1');
    assert.equal(r1.removed?.id, 'c1');
    assert.equal(r1.clips.length, 2);
    assert.equal(r1.nextSelected?.id, 'c2');

    const r2 = removeClipPreset(r1.clips, 'c3', 'c2');
    assert.equal(r2.removed?.id, 'c3');
    assert.equal(r2.nextSelected?.id, 'c2');

    const r3 = removeClipPreset(r2.clips, 'c2', 'c2');
    assert.equal(r3.clips.length, 0);
    assert.equal(r3.nextSelected, null);
  });

  it('merges montage variations while deduplicating titles, overlaps, and IDs', () => {
    const mkPlan = (id: string, label: string, segs: Array<[number, number]>): MontagePlan => ({
      id,
      label,
      reason: 'Alur',
      score: 90,
      transition: 'cut',
      segments: segs.map(([s, e], i) => ({
        start_sec: s,
        end_sec: e,
        role: `Role ${i + 1}`,
        note: '',
      })),
    });

    const existing = [
      mkPlan('ai-montage-1', 'Montage Pembuka', [
        [0, 10],
        [40, 50],
        [90, 100],
      ]),
    ];
    const incoming = [
      mkPlan('m-dup-title', 'montage pembuka', [
        [15, 25],
        [60, 70],
      ]),
      mkPlan('m-heavy-ov', 'Versi Lain', [
        [0, 10],
        [40, 50],
      ]),
      mkPlan('ai-montage-1', 'Sudut Pandang Kedua', [
        [15, 25],
        [62, 72],
        [120, 130],
      ]),
    ];

    const { merged, added } = mergeVariationMontages(existing, incoming);
    assert.equal(merged.length, 2);
    assert.equal(added.length, 1);
    assert.equal(added[0].id, 'ai-montage-1-2');
    assert.equal(added[0].label, 'Sudut Pandang Kedua');
  });

  it('removes montage plan cleanly and combines active and dismissed exclusions', () => {
    const p1: MontagePlan = {
      id: 'm1',
      label: 'Plan 1',
      reason: '',
      transition: 'cut',
      segments: [
        { start_sec: 0, end_sec: 8, role: 'Hook', note: '' },
        { start_sec: 30, end_sec: 40, role: 'Inti', note: '' },
      ],
    };
    const p2: MontagePlan = {
      id: 'm2',
      label: 'Plan 2',
      reason: '',
      transition: 'crossfade',
      segments: [
        { start_sec: 60, end_sec: 70, role: 'Hook', note: '' },
        { start_sec: 100, end_sec: 112, role: 'Klimaks', note: '' },
      ],
    };

    const res = removeMontagePlan([p1, p2], 'm1', 'm1');
    assert.equal(res.removed?.id, 'm1');
    assert.equal(res.plans.length, 1);
    assert.equal(res.nextSelected?.id, 'm2');

    const clipExclusions = buildClipExclusionList(
      [
        {
          id: 'c1',
          label: 'Aktif',
          start_sec: 10,
          end_sec: 40,
          crop_mode: 'pad_blur',
          crop_x_offset: 0,
          burn_subtitles: true,
          target_lufs: -14,
          reason: '',
        },
      ],
      [
        { start_sec: 10, end_sec: 40, label: 'Duplikat' },
        { start_sec: 80, end_sec: 110, label: 'Dihapus' },
      ],
    );
    assert.equal(clipExclusions.length, 2);

    const montageExclusions = buildMontageExclusionList(res.plans, [
      {
        label: p1.label,
        segments: p1.segments.map((s) => ({ start_sec: s.start_sec, end_sec: s.end_sec, label: s.role })),
      },
    ]);
    assert.equal(montageExclusions.length, 2);
  });

  it('creates and updates manual clip presets cleanly with range clamping', () => {
    const first = createManualClipPreset([], 10, 42, 120, 'Klip Manual 1');
    assert.ok(first.created);
    assert.equal(first.clips.length, 1);
    assert.equal(first.created.start_sec, 10);
    assert.equal(first.created.end_sec, 42);

    const edited = updateClipPreset(
      first.clips,
      first.created.id,
      {
        label: '  Hook Baru  ',
        start_sec: 15,
        end_sec: 200,
        hook_banner_text: 'Fakta Mengejutkan',
      },
      120,
    );
    assert.equal(edited.updated?.label, 'Hook Baru');
    assert.equal(edited.updated?.start_sec, 15);
    assert.equal(edited.updated?.end_sec, 120);
    assert.equal(edited.updated?.hook_banner_text, 'Fakta Mengejutkan');
  });

  it('creates manual montage plans, syncs scene edits, and validates segment updates', () => {
    const created = createManualMontagePlan(
      [],
      'Montage Kustom 1',
      [{ start_sec: 5, end_sec: 14, role: 'Hook', note: 'Intro' }],
      'crossfade',
    );
    assert.equal(created.plans.length, 1);
    assert.equal(created.created.segments.length, 1);

    const renamed = updateMontagePlanMeta(created.plans, created.created.id, {
      label: 'Montage Produk',
      reason: 'Alur fokus demo',
    });
    assert.equal(renamed[0].label, 'Montage Produk');

    // Invalid end <= start + 0.5 should keep prior segment intact.
    const ignored = mutateMontageSegments(created.created.segments, {
      type: 'update',
      index: 0,
      patch: { start_sec: 20, end_sec: 20.1 },
    });
    assert.equal(ignored[0].start_sec, 5);

    const validSegs = mutateMontageSegments(ignored, {
      type: 'update',
      index: 0,
      patch: { start_sec: 6.23, end_sec: 16.47, role: 'Pembuka' },
    });
    assert.equal(validSegs[0].start_sec, 6.2);
    assert.equal(validSegs[0].end_sec, 16.5);
    assert.equal(validSegs[0].role, 'Pembuka');

    const synced = syncMontagePlanSegments(renamed, created.created.id, validSegs, 'cut');
    assert.equal(synced[0].transition, 'cut');
    assert.equal(synced[0].segments[0].role, 'Pembuka');
  });
});
