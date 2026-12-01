import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { enMessages } from '../src/lib/i18n/en.ts';
import { idMessages } from '../src/lib/i18n/id.ts';

function collectLeafEntries(obj: Record<string, unknown>, prefix = ''): Map<string, unknown> {
  const map = new Map<string, unknown>();
  for (const [key, value] of Object.entries(obj)) {
    const path = prefix ? `${prefix}.${key}` : key;
    if (value && typeof value === 'object' && !Array.isArray(value)) {
      for (const [k, v] of collectLeafEntries(value as Record<string, unknown>, path)) {
        map.set(k, v);
      }
    } else {
      map.set(path, value);
    }
  }
  return map;
}

function collectAllStrings(entries: Map<string, unknown>): Array<[string, string]> {
  const out: Array<[string, string]> = [];
  for (const [path, val] of entries) {
    if (typeof val === 'string') {
      out.push([path, val]);
    } else if (Array.isArray(val)) {
      val.forEach((item, idx) => {
        if (typeof item === 'string') out.push([`${path}[${idx}]`, item]);
      });
    }
  }
  return out;
}

describe('i18n localization integrity (ID & EN)', () => {
  const idEntries = collectLeafEntries(idMessages as unknown as Record<string, unknown>);
  const enEntries = collectLeafEntries(enMessages as unknown as Record<string, unknown>);

  it('keeps 100% key parity between Indonesian and English message catalogs', () => {
    const missingInEn = [...idEntries.keys()].filter((k) => !enEntries.has(k));
    const missingInId = [...enEntries.keys()].filter((k) => !idEntries.has(k));
    assert.deepEqual(missingInEn, [], `Missing keys in en.ts: ${missingInEn.join(', ')}`);
    assert.deepEqual(missingInId, [], `Missing keys in id.ts: ${missingInId.join(', ')}`);
  });

  it('contains zero em-dash characters across all localized UI copy', () => {
    const idViolations = collectAllStrings(idEntries).filter(([, s]) => s.includes('\u2014'));
    const enViolations = collectAllStrings(enEntries).filter(([, s]) => s.includes('\u2014'));
    assert.deepEqual(idViolations, [], 'Found em dash in id.ts');
    assert.deepEqual(enViolations, [], 'Found em dash in en.ts');
  });

  it('contains zero hardcoded personal callback URLs or personal brand leaks', () => {
    const forbidden = [/adityaikhbalm\.github\.io/i, /penalar/i];
    for (const [locale, entries] of [
      ['id', idEntries],
      ['en', enEntries],
    ] as const) {
      for (const [path, text] of collectAllStrings(entries)) {
        for (const rx of forbidden) {
          assert.equal(
            rx.test(text),
            false,
            `Forbidden personal reference matched ${rx} at ${locale}.${path}`,
          );
        }
      }
    }
  });
});
