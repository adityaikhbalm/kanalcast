import type { DiagnosticFinding, PlatformCredentialStatus } from '../types';
import { enMessages } from './en';
import { idMessages } from './id';

export type Locale = 'id' | 'en';

const STORAGE_KEY = 'kanalcast.ui_language';

function readInitialLocale(): Locale {
  if (typeof window === 'undefined') return 'id';
  const saved = window.localStorage.getItem(STORAGE_KEY);
  if (saved === 'en' || saved === 'id') return saved;
  return 'id';
}

function applyLocaleToDom(loc: Locale) {
  if (typeof document === 'undefined') return;
  document.documentElement.lang = loc;
  document.title = loc === 'en' ? enMessages.appTitle : idMessages.appTitle;
}

class I18nStore {
  locale = $state<Locale>(readInitialLocale());

  constructor() {
    applyLocaleToDom(this.locale);
  }

  get t() {
    return this.locale === 'en' ? enMessages : idMessages;
  }

  get bcp47(): string {
    return this.locale === 'en' ? 'en-US' : 'id-ID';
  }

  set(next: Locale) {
    this.locale = next;
    if (typeof window !== 'undefined') {
      window.localStorage.setItem(STORAGE_KEY, next);
    }
    applyLocaleToDom(next);
  }

  syncFromConfig(configLang?: string) {
    if (typeof window !== 'undefined' && window.localStorage.getItem(STORAGE_KEY)) {
      return;
    }
    if (configLang === 'en' || configLang === 'id') {
      this.set(configLang);
    }
  }

  private numberFormatters = new Map<string, Intl.NumberFormat>();
  private dateTimeFormatters = new Map<string, Intl.DateTimeFormat>();
  private static readonly MAX_DATETIME_FORMATTERS = 32;

  private putDateTimeFormatter(key: string, fmt: Intl.DateTimeFormat) {
    if (this.dateTimeFormatters.size >= I18nStore.MAX_DATETIME_FORMATTERS) {
      const oldestKey = this.dateTimeFormatters.keys().next().value;
      if (oldestKey !== undefined) {
        this.dateTimeFormatters.delete(oldestKey);
      }
    }
    this.dateTimeFormatters.set(key, fmt);
  }

  formatNumber(value: number): string {
    const key = this.bcp47;
    let fmt = this.numberFormatters.get(key);
    if (!fmt) {
      fmt = new Intl.NumberFormat(key);
      this.numberFormatters.set(key, fmt);
    }
    return fmt.format(value);
  }

  formatDateTime(iso: string, timeZone?: string): string {
    try {
      const tz = timeZone?.trim() ?? '';
      const key = `${this.bcp47}|${tz}`;
      let fmt = this.dateTimeFormatters.get(key);
      if (!fmt) {
        const opts: Intl.DateTimeFormatOptions = {
          dateStyle: 'medium',
          timeStyle: 'short',
        };
        if (tz) {
          opts.timeZone = tz;
        }
        fmt = new Intl.DateTimeFormat(this.bcp47, opts);
        this.putDateTimeFormatter(key, fmt);
      }
      return fmt.format(new Date(iso));
    } catch {
      try {
        const fallbackKey = `${this.bcp47}|`;
        let fmt = this.dateTimeFormatters.get(fallbackKey);
        if (!fmt) {
          fmt = new Intl.DateTimeFormat(this.bcp47, {
            dateStyle: 'medium',
            timeStyle: 'short',
          });
          this.putDateTimeFormatter(fallbackKey, fmt);
        }
        return fmt.format(new Date(iso));
      } catch {
        return iso;
      }
    }
  }

  weekdayLabel(weekdayMon0: number, short = false): string {
    const idx = ((weekdayMon0 % 7) + 7) % 7;
    return short ? this.t.weekdaysShort[idx] : this.t.weekdaysLong[idx];
  }

  platformName(key: string): string {
    const map = this.t.platforms as Record<string, string>;
    return map[key] ?? key.replace(/_/g, ' ');
  }

  dataModeLabel(mode: string): string {
    if (mode === 'no_data') return this.t.dashboard.dataModeNoData;
    if (mode === 'market_realtime_only') return this.t.dashboard.dataModeMarketRealtime;
    if (mode === 'indonesia_educational_priors') return this.t.dashboard.dataModePriors;
    if (mode === 'hybrid_early_channel') return this.t.dashboard.dataModeHybrid;
    if (mode === 'channel_empirical') return this.t.dashboard.dataModeEmpirical;
    return mode;
  }

  private localizeSingleSource(source: string): string {
    if (source === 'Instagram online_followers (realtime)') {
      return this.t.heatmap.igRealtimeBadge;
    }
    if (source === 'industry_research:buffer_sprout_hootsuite_2025_2026') {
      return this.locale === 'en'
        ? 'Industry Research (Buffer, Sprout Social & Hootsuite 2025-2026 · Local Time)'
        : 'Riset Industri (Buffer, Sprout Social & Hootsuite 2025-2026 · Waktu Lokal)';
    }
    if (source === 'industry_research:buffer_sprout_2025_2026') {
      return this.locale === 'en'
        ? 'Industry Research (Buffer & Sprout Social 2025-2026 · Local Time)'
        : 'Riset Industri (Buffer & Sprout Social 2025-2026 · Waktu Lokal)';
    }
    const empirical = source.match(/^empirical \((\d+) posts\)$/);
    if (empirical) {
      return this.locale === 'en'
        ? `Channel data (${empirical[1]} posts)`
        : `Data channel (${empirical[1]} post)`;
    }
    const ytTrending = source.match(/^YouTube Trending ([A-Z]{2}) \((\d+) videos\)$/);
    if (ytTrending) {
      return this.locale === 'en'
        ? `YouTube Trending ${ytTrending[1]} (${ytTrending[2]} live videos)`
        : `YouTube Trending ${ytTrending[1]} (${ytTrending[2]} video realtime)`;
    }
    return source;
  }

  slotSourceLabel(source: string): string {
    if (source.includes(' + ')) {
      return source
        .split(' + ')
        .map((part) => this.localizeSingleSource(part.trim()))
        .join(' + ');
    }
    return this.localizeSingleSource(source);
  }

  localizeDiagnostic(d: DiagnosticFinding): { metric: string; summary: string; action: string } {
    if (this.locale === 'id') {
      return { metric: d.metric, summary: d.summary, action: d.action };
    }
    if (d.metric === 'Cold Start Mode') {
      return {
        metric: 'Cold Start Mode',
        summary: 'No analytics snapshots have been synced from the 5 platforms yet.',
        action:
          'Connect YouTube, Meta, Threads, or TikTok credentials in Settings, then click Sync Analytics to pull live metrics from your accounts.',
      };
    }
    if (d.metric === 'Strategi Launch Konten 3D Edukasi') {
      return {
        metric: '3D Educational Launch Strategy',
        summary:
          'Publish the main 16:9 YouTube episode first (Friday or Sunday 19:00 WIB), then release 2 to 3 vertical 9:16 clips (30-45s) across Shorts, Reels, and TikTok plus a discussion summary on Threads within 48 hours.',
        action:
          'Use 9:16 Auto-Clip on the opening hook and climax segments to funnel short-form viewers back to the full episode.',
      };
    }
    if (d.metric.startsWith('Avg View Percentage')) {
      if (d.severity === 'good') {
        return {
          metric: d.metric,
          summary: 'YouTube retention clears the Browse and Suggested distribution threshold (>=45%).',
          action:
            'Keep your cutaway pacing consistent and test A/B title and thumbnail variants to expand impressions.',
        };
      }
      return {
        metric: d.metric,
        summary: 'Average retention below 35% limits Browse algorithm reach.',
        action:
          'Inspect the first 30 seconds for drop-off, tighten the opening, and deliver the visual payoff within the first 5 seconds.',
      };
    }
    if (d.metric.startsWith('Intro Drop-Off')) {
      return {
        metric: d.metric.replace('tersisa', 'remaining'),
        summary: 'Early retention dropped by more than 38% during the opening 10% of the video.',
        action:
          'Align the first 10 seconds of narration directly with the promise made in your title and thumbnail.',
      };
    }
    if (d.metric.startsWith('Search ') && d.metric.includes('vs Browse')) {
      return {
        metric: d.metric,
        summary: 'Traffic relies mostly on search queries, leaving Browse and Suggested reach underused.',
        action:
          'Frame titles around broader curiosity rather than narrow keyword definitions, paired with a single-subject high-contrast thumbnail.',
      };
    }
    if (d.metric.startsWith('Save+Share Rate')) {
      if (d.severity === 'good') {
        return {
          metric: d.metric,
          summary: 'Reels distribution signals (Saves and DM Shares) are performing strongly.',
          action: 'Keep concise 30-45s visual explainers with readable callouts.',
        };
      }
      return {
        metric: d.metric,
        summary: 'Reels distribution weights Saves and Shares higher than passive Likes.',
        action: 'Close each Reel with a one-sentence takeaway worth saving or sending to a friend.',
      };
    }
    if (d.metric.startsWith('Engagement Rate')) {
      return {
        metric: d.metric,
        summary: 'TikTok interaction rate is currently below 3%.',
        action:
          'Open the first 2 seconds with your strongest visual contrast and keep hook text inside the upper safe zone.',
      };
    }
    if (d.metric.startsWith('Facebook Engagement')) {
      if (d.severity === 'good') {
        return {
          metric: d.metric,
          summary: 'Facebook Video/Reels interaction clears the Page distribution threshold (>=4%).',
          action:
            'Keep adding a conversation prompt near the end and reply early to comments to sustain Page momentum.',
        };
      }
      return {
        metric: d.metric,
        summary: 'Facebook Page interaction rate is currently low (<1.5%).',
        action:
          'Sharpen the first 3-second visual hook and pin a discussion question in the first comment.',
      };
    }
    if (d.metric.startsWith('Reply+Repost Rate')) {
      if (d.severity === 'good') {
        return {
          metric: d.metric,
          summary: 'Threads conversation signals (Replies, Reposts, Quotes) are driving feed reach.',
          action: 'Keep pairing one concise finding with one open question to spark organic discussion.',
        };
      }
      return {
        metric: d.metric,
        summary: 'Threads distribution depends heavily on replies during the first hour.',
        action: 'End posts with a concrete experience question and actively reply to the first 3-5 responses.',
      };
    }
    return { metric: d.metric, summary: d.summary, action: d.action };
  }

  localizeServiceMeta(cred: PlatformCredentialStatus): { mode: string; details: string } {
    if (this.locale === 'en') {
      return { mode: cred.mode, details: cred.details };
    }
    let mode = cred.mode;
    let details = cred.details;
    if (mode === 'Pre-Audit (Private Lock)') mode = 'Pre-Audit (Kunci Private)';
    else if (mode === 'Verified (Public + Native publishAt)') mode = 'Terverifikasi (Publik + Native publishAt)';
    else if (mode === 'Graph v25.0 Reels (Direct Binary + R2 Cron)')
      mode = 'Graph v25.0 Reels (Upload Langsung + R2 Cron)';
    else if (mode === 'Graph v25.0 Direct Upload + Native Schedule')
      mode = 'Graph v25.0 Upload Langsung + Native Schedule';
    else if (mode === 'Threads API v1.0 (Text Direct / Video via R2)')
      mode = 'Threads API v1.0 (Teks Langsung / Video via R2)';
    else if (mode === 'Private Bucket Queue + Temp Media') mode = 'Antrean Bucket Privat + Media Sementara';
    else if (mode === 'Encrypted Queue (AES-256-GCM) + Temp Media')
      mode = 'Antrean Terenkripsi (AES-256-GCM) + Media Sementara';

    if (details === 'Set META_IG_USER_ID + R2 staging URL') details = 'Isi META_IG_USER_ID dan URL R2';
    else if (details === 'Set META_IG_USER_ID (R2 optional, cron only)')
      details = 'Isi META_IG_USER_ID (R2 opsional, hanya untuk jadwal cron)';
    else if (details === 'Set META_PAGE_ID' || details === 'Set META_PAGE_ID (no R2 needed)')
      details = 'Isi META_PAGE_ID (tanpa butuh R2)';
    else if (details === 'Set THREADS_USER_ID (separate Meta Threads App)')
      details = 'Isi THREADS_USER_ID (App Meta Threads terpisah)';
    else if (details === 'Optional AI title/hook/tag enhancer') details = 'Penguat judul, hook, dan tag AI opsional';
    else if (details === 'Chunked FILE_UPLOAD (10 MB chunks)') details = 'Upload bertahap FILE_UPLOAD (10 MB/bagian)';
    return { mode, details };
  }

  localizeWhisperModelLabel(id: string, fallback: string): string {
    if (this.locale === 'en') return fallback;
    if (id === 'large-v3-turbo-q5_0') {
      return 'Large v3 Turbo Q5 (~547 MB) - Terbaik Multibahasa & Indonesia';
    }
    if (id === 'small-q5_1') {
      return 'Small Q5 (~190 MB) - Ringan & Cepat';
    }
    if (id === 'base') {
      return 'Base (~142 MB) - Sangat Ringan (Draf)';
    }
    return fallback;
  }
}

export const i18n = new I18nStore();
