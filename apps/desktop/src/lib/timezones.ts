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

export function getWorldTimezones(): string[] {
  try {
    const intl = Intl as unknown as { supportedValuesOf?: (key: string) => string[] };
    if (typeof intl.supportedValuesOf === 'function') {
      const all = intl.supportedValuesOf('timeZone').filter((z) => !INDONESIA_TZ_IDS.has(z));
      if (all.length > 0) return all;
    }
  } catch {
    // Fall back to curated global IANA list
  }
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
