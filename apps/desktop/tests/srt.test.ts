import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import {
  extractFirstSrtCue,
  parseSrtBlocks,
  parseTimestampSec,
  serializeSrt,
  srtToPlainText,
} from '../src/lib/srt.ts';

const SAMPLE_SRT = `1
00:00:01,250 --> 00:00:04,500
Halo semuanya
selamat datang

2
00:00:05,000 --> 00:00:08,100
Mari kita bahas topik ini.
`;

describe('srt pure helpers', () => {
  it('parses HH:MM:SS,mmm and MM:SS.mmm timestamps accurately', () => {
    assert.equal(parseTimestampSec('00:01:02,500'), 62.5);
    assert.equal(parseTimestampSec('01:00:00,000'), 3600);
    assert.equal(parseTimestampSec('02:15.250'), 135.25);
    assert.equal(parseTimestampSec('invalid'), 0);
  });

  it('roundtrips SRT cues and applies O(1) override edits on serialize', () => {
    const cues = parseSrtBlocks(SAMPLE_SRT);
    assert.equal(cues.length, 2);
    assert.equal(cues[0].text, 'Halo semuanya selamat datang');
    assert.equal(cues[1].startSec, 5);

    const overrides = new Map<number, string>([[2, 'Teks yang sudah diperbaiki.']]);
    const serialized = serializeSrt(cues, overrides);
    assert.ok(serialized.includes('Teks yang sudah diperbaiki.'));
    assert.ok(serialized.endsWith('\n'));
  });

  it('extracts first cue fast and strips timestamps to plain narration text', () => {
    assert.equal(extractFirstSrtCue(SAMPLE_SRT), 'Halo semuanya selamat datang');
    assert.equal(extractFirstSrtCue(''), '');
    assert.equal(
      srtToPlainText(SAMPLE_SRT),
      'Halo semuanya selamat datang Mari kita bahas topik ini.',
    );
  });
});
