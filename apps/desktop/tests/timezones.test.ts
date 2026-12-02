import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import {
  computeNextSlotLocalDatetime,
  formatHourDelta,
  formatTimezoneCompact,
  formatTimezoneShort,
  getAudienceToLocalHourDelta,
  shiftHeatmapMatrix,
  shiftWeekdayHour,
} from '../src/lib/timezones.ts';

describe('timezones audience-to-PC conversion', () => {
  it('computes DST-aware deltas between New York, Tokyo, and Jakarta', () => {
    const winterDate = new Date('2026-01-15T12:00:00Z');
    const summerDate = new Date('2026-07-15T12:00:00Z');

    assert.equal(getAudienceToLocalHourDelta('America/New_York', 'Asia/Jakarta', winterDate), 12);
    assert.equal(getAudienceToLocalHourDelta('America/New_York', 'Asia/Jakarta', summerDate), 11);
    assert.equal(getAudienceToLocalHourDelta('Asia/Tokyo', 'Asia/Jakarta', winterDate), -2);
    assert.equal(getAudienceToLocalHourDelta('Asia/Jakarta', 'Asia/Jakarta', winterDate), 0);
  });

  it('wraps weekday and hour cleanly across midnight and week boundaries', () => {
    // Thursday (3) 16:00 + 12h -> Friday (4) 04:00
    assert.deepEqual(shiftWeekdayHour(3, 16, 12), { weekday: 4, hour: 4 });
    // Sunday (6) 22:00 + 5h -> Monday (0) 03:00
    assert.deepEqual(shiftWeekdayHour(6, 22, 5), { weekday: 0, hour: 3 });
    // Monday (0) 01:00 - 3h -> Sunday (6) 22:00
    assert.deepEqual(shiftWeekdayHour(0, 1, -3), { weekday: 6, hour: 22 });
  });

  it('shifts 7x24 heatmap matrices bijectively without losing intensity values', () => {
    const base = Array.from({ length: 7 }, () => Array.from({ length: 24 }, () => 0));
    base[3][16] = 1.0; // Thursday 16:00 peak
    base[6][23] = 0.75; // Sunday 23:00

    assert.equal(shiftHeatmapMatrix(base, 0), base);

    const shifted = shiftHeatmapMatrix(base, 12);
    assert.equal(shifted[4][4], 1.0); // Friday 04:00
    assert.equal(shifted[0][11], 0.75); // Monday 11:00
    assert.equal(shifted[3][16], 0);
  });

  it('formats timezone labels and delta badges for both ID and EN locales', () => {
    assert.equal(formatTimezoneShort('Asia/Jakarta'), 'WIB');
    assert.equal(formatTimezoneShort('America/New_York'), 'New York');
    assert.equal(formatTimezoneCompact('Asia/Makassar'), 'WITA · Asia/Makassar');
    assert.equal(formatHourDelta(12, 'id'), '+12 jam');
    assert.equal(formatHourDelta(-2, 'en'), '-2h');
  });

  it('computes next slot in target timezone and returns exact corresponding instant', () => {
    // 2026-01-15T12:00:00Z = Thursday 07:00 EST (New York) / Thursday 19:00 WIB (Jakarta)
    const ref = new Date('2026-01-15T12:00:00Z');

    // Thursday (3) 16:00 in America/New_York -> same day 21:00:00Z
    const nySameDay = computeNextSlotLocalDatetime(3, 16, 'America/New_York', ref);
    assert.equal(new Date(nySameDay).toISOString(), '2026-01-15T21:00:00.000Z');

    // Thursday (3) 19:00 in Asia/Jakarta when curHour is 19 -> wraps +7 days to next Thursday 12:00:00Z
    const jktNextWeek = computeNextSlotLocalDatetime(3, 19, 'Asia/Jakarta', ref);
    assert.equal(new Date(jktNextWeek).toISOString(), '2026-01-22T12:00:00.000Z');
  });
});
