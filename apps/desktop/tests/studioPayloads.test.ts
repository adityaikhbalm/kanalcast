import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import {
  buildStudioClipPresetPayload,
  buildStudioTargetDispatch,
  computeQuickScheduleLocal,
  formatActivePlatformCopy,
  normalizePlaylistId,
  splitThreadsChain,
  upsertChaptersInDescription,
  type StudioComposerFields,
  type StudioProClipFields,
} from '../src/lib/studioPayloads.ts';

function sampleComposer(): StudioComposerFields {
  return {
    ytTitle: 'Judul Utama',
    ytDescription: 'Deskripsi awal episode.',
    ytTagsText: 'edukasi, sains, sejarah',
    ytPrivacy: 'public',
    ytThumbPath: 'thumb.jpg',
    ytSrtPath: 'sub.srt',
    ytPlaylistId: 'https://www.youtube.com/playlist?list=PLabc123_XYZ',
    ytFirstComment: 'Komen pertama',
    shortsTitle: 'Hook Shorts',
    shortsDescription: 'Desc Shorts',
    shortsTagsText: 'shorts, edukasi',
    shortsRelatedVideoId: 'vid123',
    shortsFirstComment: '',
    igCaption: 'Caption IG',
    igFirstComment: 'Hashtag IG',
    ttCaption: 'Caption TikTok',
    fbTitle: 'Judul FB',
    fbCaption: 'Caption FB',
    fbAsReel: true,
    fbFirstComment: '',
    thText: 'Post pertama\n---\nBalasan kedua\n---\nBalasan ketiga',
    thAttachVideo: false,
    thTopicTag: '#Edukasi',
    thReplyControl: 'everyone',
    thIsMadeWithAi: true,
  };
}

function samplePro(): StudioProClipFields {
  return {
    clipStart: 10,
    clipEnd: 40,
    clipCropMode: 'pad_blur',
    clipPanX: 0.1,
    autoTrackFace: true,
    trackKeyframes: [{ time_sec: 0, center_x_norm: 0.5, confidence: 0.9, scene_cut: false }],
    burnSubtitles: true,
    karaokeSubtitles: true,
    subtitleStyle: 'cobalt',
    subtitleFont: 'Segoe UI',
    subtitlePosition: 'bottom_safe',
    subtitleFontSize: 60,
    subtitleMaxWords: 4,
    hookBannerText: '  Hook Atas  ',
    hookBannerSec: 3.2,
    outroCtaText: '',
    removeSilence: false,
    silenceThresholdDb: -34,
    silenceMinSec: 0.65,
    voiceEnhance: false,
    bgmPath: '',
    bgmVolume: 0.22,
    targetLufs: -14,
    showProgressBar: false,
    watermarkPath: '',
    watermarkOpacity: 0.65,
    watermarkPosition: 'top_right',
    splitFaceX: 0,
    splitFaceY: 0,
    splitFaceZoom: 1.5,
    outputFps: 30,
    hwEncoder: 'auto',
    visionSubjectMode: 'auto',
    visionModelTier: 'light',
  };
}

describe('studioPayloads pure helpers', () => {
  it('normalizes YouTube playlist URLs and raw IDs cleanly', () => {
    assert.equal(
      normalizePlaylistId('https://www.youtube.com/watch?v=abc&list=PL_12345'),
      'PL_12345',
    );
    assert.equal(normalizePlaylistId('PLrawID99'), 'PLrawID99');
    assert.equal(normalizePlaylistId('   '), '');
  });

  it('splits Threads chains on --- separators and trims empty blocks', () => {
    assert.deepEqual(splitThreadsChain('A\n---\n\n---\nB\nline2'), ['A', 'B\nline2']);
    assert.deepEqual(splitThreadsChain('   '), []);
  });

  it('upserts YouTube chapter blocks cleanly without duplicating existing headers', () => {
    const chaps = [
      { start_sec: 0, end_sec: 45, title: 'Pembukaan' },
      { start_sec: 45, end_sec: 120, title: 'Inti Pembahasan' },
    ];
    const added = upsertChaptersInDescription('Ringkasan video.', chaps, 'Daftar Bab:');
    assert.ok(added.includes('Daftar Bab:\n00:00 Pembukaan\n00:45 Inti Pembahasan'));

    const updated = upsertChaptersInDescription(
      added,
      [
        { start_sec: 0, end_sec: 30, title: 'Intro Baru' },
        { start_sec: 30, end_sec: 90, title: 'Bab Baru' },
      ],
      'Daftar Bab:',
    );
    assert.equal(updated.match(/Daftar Bab:/g)?.length, 1);
    assert.ok(updated.includes('00:30 Bab Baru'));
  });

  it('builds valid platform dispatch payloads and enforces video/text requirements', () => {
    const fields = sampleComposer();
    const yt = buildStudioTargetDispatch({
      target: 'youtube',
      videoPath: 'D:\\master.mp4',
      fields,
      config: null,
      errNoVideo: 'no-video',
      errNoThreadsText: 'no-text',
    });
    assert.ok(!('error' in yt));
    assert.equal(yt.payload.kind, 'youtube');
    if (yt.payload.kind === 'youtube') {
      assert.equal(yt.payload.playlist_id, 'PLabc123_XYZ');
      assert.deepEqual(yt.payload.tags, ['edukasi', 'sains', 'sejarah']);
    }

    const th = buildStudioTargetDispatch({
      target: 'threads',
      videoPath: null,
      fields,
      config: null,
      errNoVideo: 'no-video',
      errNoThreadsText: 'no-text',
    });
    assert.ok(!('error' in th));
    assert.equal(th.payload.kind, 'threads');
    if (th.payload.kind === 'threads') {
      assert.equal(th.payload.text, 'Post pertama');
      assert.deepEqual(th.payload.extra_posts, ['Balasan kedua', 'Balasan ketiga']);
      assert.equal(th.payload.topic_tag, 'Edukasi');
      assert.equal(th.payload.is_made_with_ai, true);
    }

    const missingVideo = buildStudioTargetDispatch({
      target: 'instagram',
      videoPath: null,
      fields,
      config: null,
      errNoVideo: 'no-video',
      errNoThreadsText: 'no-text',
    });
    assert.deepEqual(missingVideo, { error: 'no-video' });
  });

  it('builds ClipPreset forcing crop when autoTrackFace is enabled and computes quick schedules', () => {
    const preset = buildStudioClipPresetPayload(samplePro(), {}, 'sub.srt');
    assert.equal(preset.crop_mode, 'crop');
    assert.equal(preset.hook_banner_text, 'Hook Atas');
    assert.equal(preset.custom_track_keyframes?.length, 1);

    // Explicit null hook_banner_text on base preset must clear the hook instead of leaking state.
    const clearedHookPreset = buildStudioClipPresetPayload(
      samplePro(),
      { hook_banner_text: null },
      'sub.srt',
    );
    assert.equal(clearedHookPreset.hook_banner_text, null);

    // Platform AI/compliance disclosures propagate cleanly into dispatch payloads.
    const fields = {
      ...sampleComposer(),
      ytMadeForKids: true,
      ytContainsSyntheticMedia: true,
      igIsAiGenerated: true,
      igIsTrialReel: true,
      ttIsAigc: true,
    };
    const ytDisp = buildStudioTargetDispatch({
      target: 'youtube',
      videoPath: 'D:\\video.mp4',
      fields,
      config: null,
      errNoVideo: 'no-video',
      errNoThreadsText: 'no-text',
    });
    assert.ok(!('error' in ytDisp) && ytDisp.payload.kind === 'youtube');
    if (!('error' in ytDisp) && ytDisp.payload.kind === 'youtube') {
      assert.equal(ytDisp.payload.made_for_kids, true);
      assert.equal(ytDisp.payload.contains_synthetic_media, true);
    }
    const igDisp = buildStudioTargetDispatch({
      target: 'instagram',
      videoPath: 'D:\\clip.mp4',
      fields,
      config: null,
      errNoVideo: 'no-video',
      errNoThreadsText: 'no-text',
    });
    assert.ok(!('error' in igDisp) && igDisp.payload.kind === 'instagram');
    if (!('error' in igDisp) && igDisp.payload.kind === 'instagram') {
      assert.equal(igDisp.payload.is_ai_generated, true);
      assert.equal(igDisp.payload.is_trial_reel, true);
    }
    const ttDisp = buildStudioTargetDispatch({
      target: 'tiktok',
      videoPath: 'D:\\clip.mp4',
      fields,
      config: null,
      errNoVideo: 'no-video',
      errNoThreadsText: 'no-text',
    });
    assert.ok(!('error' in ttDisp) && ttDisp.payload.kind === 'tiktok');
    if (!('error' in ttDisp) && ttDisp.payload.kind === 'tiktok') {
      assert.equal(ttDisp.payload.is_aigc, true);
    }

    const copy = formatActivePlatformCopy('youtube', sampleComposer());
    assert.ok(copy.includes('Judul Utama'));
    assert.ok(copy.includes('Tags: edukasi, sains, sejarah'));

    const sched = computeQuickScheduleLocal('tomorrow19', new Date(2026, 11, 9, 10, 0));
    assert.equal(sched, '2026-12-10T19:00');
  });
});
