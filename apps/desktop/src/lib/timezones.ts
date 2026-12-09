export interface TimezoneOption {
  id: string;
  label: string;
  shortTag: string;
}

export const INDONESIA_TIMEZONES: readonly TimezoneOption[] = [
  { id: 'Asia/Jakarta', label: 'WIB (UTC+7) - Asia/Jakarta', shortTag: 'WIB' },
  { id: 'Asia/Makassar', label: 'WITA (UTC+8) - Asia/Makassar', shortTag: 'WITA' },
  { id: 'Asia/Jayapura', label: 'WIT (UTC+9) - Asia/Jayapura', shortTag: 'WIT' },
];

export const INDONESIA_TZ_IDS = new Set(INDONESIA_TIMEZONES.map((t) => t.id));

const FALLBACK_WORLD_TIMEZONES = [
  'Asia/Singapore',
  'Asia/Kuala_Lumpur',
  'Asia/Bangkok',
  'Asia/Tokyo',
  'Asia/Seoul',
  'Asia/Shanghai',
  'Asia/Kolkata',
  'Asia/Dubai',
  'Europe/London',
  'Europe/Berlin',
  'America/New_York',
  'America/Chicago',
  'America/Los_Angeles',
  'Australia/Sydney',
  'UTC',
];

let cachedWorldTimezones: string[] | null = null;

export function getWorldTimezones(): string[] {
  if (cachedWorldTimezones) return cachedWorldTimezones;
  try {
    const intl = Intl as unknown as { supportedValuesOf?: (key: string) => string[] };
    if (typeof intl.supportedValuesOf === 'function') {
      const all = intl.supportedValuesOf('timeZone').filter((z) => !INDONESIA_TZ_IDS.has(z));
      if (all.length > 0) {
        cachedWorldTimezones = all;
        return all;
      }
    }
  } catch {
    // Fall back to curated global IANA list
  }
  cachedWorldTimezones = FALLBACK_WORLD_TIMEZONES;
  return FALLBACK_WORLD_TIMEZONES;
}

export function detectSystemTimezone(): string | null {
  try {
    const tz = Intl.DateTimeFormat().resolvedOptions().timeZone;
    return tz && tz.trim().length > 0 ? tz.trim() : null;
  } catch {
    return null;
  }
}

export function formatTimezoneCompact(tz: string): string {
  const idMatch = INDONESIA_TIMEZONES.find((item) => item.id === tz);
  if (idMatch) {
    return `${idMatch.shortTag} · ${idMatch.id}`;
  }
  return tz || 'Asia/Jakarta';
}

export function formatTimezoneShort(tz: string): string {
  const idMatch = INDONESIA_TIMEZONES.find((item) => item.id === tz);
  if (idMatch) return idMatch.shortTag;
  const clean = (tz || 'Asia/Jakarta').trim();
  const slash = clean.lastIndexOf('/');
  if (slash >= 0 && slash < clean.length - 1) {
    return clean.slice(slash + 1).replace(/_/g, ' ');
  }
  return clean;
}

export const POPULAR_AUDIENCE_MARKETS: readonly { id: string; idLabel: string; enLabel: string }[] =
  [
    { id: 'America/New_York', idLabel: 'AS Timur (New York)', enLabel: 'US East (New York)' },
    { id: 'America/Los_Angeles', idLabel: 'AS Barat (Los Angeles)', enLabel: 'US West (Los Angeles)' },
    { id: 'Europe/London', idLabel: 'Inggris (London)', enLabel: 'UK (London)' },
    { id: 'Europe/Berlin', idLabel: 'Eropa Tengah (Berlin)', enLabel: 'Central Europe (Berlin)' },
    { id: 'Asia/Singapore', idLabel: 'Singapura (SGT)', enLabel: 'Singapore (SGT)' },
    { id: 'Asia/Kuala_Lumpur', idLabel: 'Malaysia (MYT)', enLabel: 'Malaysia (MYT)' },
    { id: 'Asia/Tokyo', idLabel: 'Jepang (Tokyo)', enLabel: 'Japan (Tokyo)' },
    { id: 'Asia/Seoul', idLabel: 'Korea Selatan (Seoul)', enLabel: 'South Korea (Seoul)' },
    { id: 'Australia/Sydney', idLabel: 'Australia (Sydney)', enLabel: 'Australia (Sydney)' },
    { id: 'Asia/Kolkata', idLabel: 'India (IST)', enLabel: 'India (IST)' },
    { id: 'Asia/Dubai', idLabel: 'Timur Tengah (Dubai)', enLabel: 'Middle East (Dubai)' },
    { id: 'America/Sao_Paulo', idLabel: 'Brasil (Sao Paulo)', enLabel: 'Brazil (Sao Paulo)' },
  ];

export const POPULAR_MARKET_IDS = new Set(POPULAR_AUDIENCE_MARKETS.map((m) => m.id));

const MAX_TZ_FORMATTERS = 32;
const tzPartsFormatters = new Map<string, Intl.DateTimeFormat>();

function getTzPartsFormatter(tz: string, includeSeconds: boolean): Intl.DateTimeFormat {
  const key = `${tz}|${includeSeconds ? 's' : 'm'}`;
  const existing = tzPartsFormatters.get(key);
  if (existing) return existing;
  if (tzPartsFormatters.size >= MAX_TZ_FORMATTERS) {
    const oldest = tzPartsFormatters.keys().next().value;
    if (oldest !== undefined) tzPartsFormatters.delete(oldest);
  }
  const fmt = new Intl.DateTimeFormat('en-US', {
    timeZone: tz,
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
    ...(includeSeconds ? { second: '2-digit' } : {}),
    hourCycle: 'h23',
  });
  tzPartsFormatters.set(key, fmt);
  return fmt;
}

/** Formats a Date into `<input type="datetime-local">` value (`YYYY-MM-DDTHH:MM`). */
export function formatDatetimeLocal(d: Date): string {
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

/** Builds a default local datetime string (`YYYY-MM-DDTHH:MM`) for a picked calendar date. */
export function buildCalendarDateDefaultLocal(dateKey: string, now = new Date()): string {
  const [y, m, d] = dateKey.split('-').map(Number);
  if (!y || !m || !d) return formatDatetimeLocal(now);
  const picked = new Date(y, m - 1, d, 19, 0, 0, 0);
  if (picked.getTime() <= now.getTime()) {
    const nextHour = new Date(now.getTime() + 60 * 60 * 1000);
    nextHour.setMinutes(0, 0, 0);
    return formatDatetimeLocal(nextHour);
  }
  return formatDatetimeLocal(picked);
}

/** Returns the current UTC offset in minutes for an IANA timezone (DST-aware). */
export function getTimezoneOffsetMinutes(tz: string, refDate = new Date()): number {
  try {
    const parts = getTzPartsFormatter(tz, true).formatToParts(refDate);
    const get = (t: string) => Number(parts.find((p) => p.type === t)?.value ?? 0);
    const asUtc = Date.UTC(
      get('year'),
      get('month') - 1,
      get('day'),
      get('hour'),
      get('minute'),
      get('second'),
    );
    return Math.round((asUtc - refDate.getTime()) / 60000);
  } catch {
    return 0;
  }
}

/**
 * Returns the hour shift (`localOffset - audienceOffset`, rounded to nearest hour) needed to
 * convert a clock hour in `audienceTz` into the user's display/PC timezone `localTz`.
 * Example: audience `America/New_York` (UTC-5) -> local `Asia/Jakarta` (UTC+7) yields `+12`.
 */
export function getAudienceToLocalHourDelta(
  audienceTz: string,
  localTz: string,
  refDate = new Date(),
): number {
  if (!audienceTz || !localTz || audienceTz === localTz) return 0;
  const localMin = getTimezoneOffsetMinutes(localTz, refDate);
  const audienceMin = getTimezoneOffsetMinutes(audienceTz, refDate);
  return Math.round((localMin - audienceMin) / 60);
}

export function formatHourDelta(deltaHours: number, locale: 'id' | 'en'): string {
  const sign = deltaHours >= 0 ? '+' : '';
  return locale === 'en' ? `${sign}${deltaHours}h` : `${sign}${deltaHours} jam`;
}

export function shiftWeekdayHour(
  weekdayMon0: number,
  hour: number,
  deltaHours: number,
): { weekday: number; hour: number } {
  const total = weekdayMon0 * 24 + hour + deltaHours;
  const weekday = ((Math.floor(total / 24) % 7) + 7) % 7;
  const nextHour = ((total % 24) + 24) % 24;
  return { weekday, hour: nextHour };
}

export function shiftHeatmapMatrix(matrix: number[][], deltaHours: number): number[][] {
  if (matrix.length !== 7 || deltaHours === 0) return matrix;
  const out: number[][] = Array.from({ length: 7 }, () => Array.from({ length: 24 }, () => 0));
  for (let d = 0; d < 7; d++) {
    for (let h = 0; h < 24; h++) {
      const { weekday, hour } = shiftWeekdayHour(d, h, deltaHours);
      out[weekday][hour] = matrix[d]?.[h] ?? 0;
    }
  }
  return out;
}

/**
 * Computes the next upcoming `(weekdayMon0, hourInTz:00)` instant interpreted in `targetTz`
 * and formats it as a local `<input type="datetime-local">` value (`YYYY-MM-DDTHH:MM`).
 */
export function computeNextSlotLocalDatetime(
  weekdayMon0: number,
  hourInTz: number,
  targetTz: string,
  now = new Date(),
): string {
  const safeHour = Math.max(0, Math.min(23, Math.floor(hourInTz)));
  const safeWd = ((Math.floor(weekdayMon0) % 7) + 7) % 7;

  const cleanTz = (targetTz || '').trim() || 'Asia/Jakarta';
  try {
    const parts = getTzPartsFormatter(cleanTz, false).formatToParts(now);
    const get = (t: string) => Number(parts.find((p) => p.type === t)?.value ?? 0);
    const y = get('year');
    const m = get('month');
    const d = get('day');
    const curHour = get('hour');
    const currentMon0 = (new Date(Date.UTC(y, m - 1, d)).getUTCDay() + 6) % 7;

    let deltaDays = (safeWd - currentMon0 + 7) % 7;
    if (deltaDays === 0 && curHour >= safeHour) {
      deltaDays = 7;
    }

    const wallUtcMs = Date.UTC(y, m - 1, d + deltaDays, safeHour, 0, 0, 0);
    const off1 = getTimezoneOffsetMinutes(cleanTz, new Date(wallUtcMs));
    let utcMs = wallUtcMs - off1 * 60_000;
    const off2 = getTimezoneOffsetMinutes(cleanTz, new Date(utcMs));
    utcMs = wallUtcMs - off2 * 60_000;

    return formatDatetimeLocal(new Date(utcMs));
  } catch {
    const currentMon0 = (now.getDay() + 6) % 7;
    let delta = (safeWd - currentMon0 + 7) % 7;
    if (delta === 0 && now.getHours() >= safeHour) delta = 7;
    const target = new Date(now);
    target.setDate(now.getDate() + delta);
    target.setHours(safeHour, 0, 0, 0);
    return formatDatetimeLocal(target);
  }
}
