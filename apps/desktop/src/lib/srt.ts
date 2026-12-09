export interface SrtCueItem {
  index: number;
  startSec: number;
  endSec: number;
  startRaw: string;
  endRaw: string;
  text: string;
}

export function parseTimestampSec(raw: string): number {
  const clean = raw.trim().split(/\s+/)[0] ?? '';
  const [hms, msStr] = clean.includes(',') ? clean.split(',') : clean.split('.');
  if (!hms) return 0;
  const parts = hms.split(':').map((p) => Number(p) || 0);
  const ms = Number(msStr ?? 0) || 0;
  if (parts.length === 3) {
    return parts[0] * 3600 + parts[1] * 60 + parts[2] + ms / 1000;
  }
  if (parts.length === 2) {
    return parts[0] * 60 + parts[1] + ms / 1000;
  }
  return 0;
}

export function parseSrtBlocks(raw: string): SrtCueItem[] {
  const normalized = raw.replace(/\r\n/g, '\n').replace(/\r/g, '\n');
  const blocks = normalized.split(/\n{2,}/);
  const out: SrtCueItem[] = [];
  for (const block of blocks) {
    const lines = block
      .split('\n')
      .map((l) => l.trim())
      .filter(Boolean);
    const tsIdx = lines.findIndex((l) => l.includes('-->'));
    if (tsIdx < 0) continue;
    const [startRaw, endRaw] = lines[tsIdx].split('-->').map((s) => s.trim());
    if (!startRaw || !endRaw) continue;
    const text = lines
      .slice(tsIdx + 1)
      .join(' ')
      .trim();
    if (!text) continue;
    out.push({
      index: out.length + 1,
      startSec: parseTimestampSec(startRaw),
      endSec: parseTimestampSec(endRaw),
      startRaw,
      endRaw,
      text,
    });
  }
  return out;
}

export function serializeSrt(
  items: SrtCueItem[],
  overrides?: ReadonlyMap<number, string>,
): string {
  return items
    .map((c, idx) => {
      const text = (overrides?.get(c.index) ?? c.text).trim();
      return `${idx + 1}\n${c.startRaw} --> ${c.endRaw}\n${text}`;
    })
    .join('\n\n')
    .concat(items.length > 0 ? '\n' : '');
}

/** Fast O(1)-bounded sample of the first caption cue for live preview rendering. */
export function extractFirstSrtCue(raw: string): string {
  if (!raw || !raw.trim()) return '';
  const sample = raw.slice(0, 2048);
  const lines = sample.split(/\r?\n/);
  for (let i = 0; i < lines.length; i += 1) {
    const ln = lines[i].trim();
    if (ln.includes('-->')) {
      const textLines: string[] = [];
      for (let j = i + 1; j < lines.length; j += 1) {
        const t = lines[j].trim();
        if (!t) break;
        textLines.push(t);
      }
      if (textLines.length > 0) return textLines.join(' ');
    }
  }
  return '';
}

export function srtToPlainText(srt: string): string {
  return srt
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter((l) => l.length > 0 && !/^\d+$/.test(l) && !l.includes('-->'))
    .join(' ')
    .replace(/\s+/g, ' ')
    .trim();
}
