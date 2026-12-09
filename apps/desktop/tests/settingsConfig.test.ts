import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import {
  baseUrlHostChangedWithoutNewKey,
  computeDirtyConfigSubTabs,
  computeDirtySubTabs,
  formatBytes,
  isLocalhostBaseUrl,
  normalizeConfig,
} from '../src/lib/settingsConfig.ts';
import type { AppConfig } from '../src/lib/types.ts';

function minimalConfig(overrides: Partial<AppConfig> = {}): AppConfig {
  return {
    ffmpeg_bin: '',
    ffprobe_bin: '',
    timezone: 'Asia/Jakarta',
    default_language: 'id',
    youtube_default_category_id: '27',
    youtube_audit_locked_private: false,
    tiktok_post_mode: 'UPLOAD',
    r2_account_id: '',
    r2_bucket: '',
    meta_page_id: '',
    meta_ig_user_id: '',
    threads_user_id: '',
    tiktok_open_id: '',
    llm_provider: 'gemini',
    llm_model: '',
    ...overrides,
  };
}

describe('settingsConfig helpers', () => {
  it('normalizes optional config fields and vision defaults cleanly', () => {
    const normalized = normalizeConfig(minimalConfig());
    assert.equal(normalized.timezone, 'Asia/Jakarta');
    assert.equal(normalized.default_language, 'id');
    assert.equal(normalized.trend_default_region, 'ID');
    assert.equal(normalized.whisper_mode, 'offline');
    assert.equal(normalized.whisper_offline_model, 'large-v3-turbo-q5_0');
    assert.equal(normalized.vision_subject_mode, 'auto');
    assert.equal(normalized.vision_model_tier, 'light');
    assert.equal(normalized.auto_whisper_on_import, true);
    assert.equal(normalized.brand_youtube_footer, '');
    assert.equal(normalized.oauth_https_redirect_uri, '');
  });

  it('validates localhost base URLs strictly and rejects credentials or remote hosts', () => {
    assert.equal(isLocalhostBaseUrl('http://127.0.0.1:11434/v1'), true);
    assert.equal(isLocalhostBaseUrl('http://localhost:1234/v1'), true);
    assert.equal(isLocalhostBaseUrl('http://[::1]:8000/v1'), true);
    assert.equal(isLocalhostBaseUrl('https://api.openai.com/v1'), false);
    assert.equal(isLocalhostBaseUrl('http://user:pass@localhost:11434/v1'), false);
    assert.equal(isLocalhostBaseUrl('ftp://localhost:11434/v1'), false);
    assert.equal(isLocalhostBaseUrl('not a url'), false);
  });

  it('tracks dirty subtabs across accounts, ai (including vision), brand, advanced, and secrets', () => {
    const base = normalizeConfig(minimalConfig());
    const edited = normalizeConfig({
      ...base,
      vision_model_tier: 'heavy',
      auto_whisper_on_import: false,
      brand_short_cta: 'Follow!',
    });

    const configDirty = computeDirtyConfigSubTabs(edited, base);
    assert.equal(configDirty.has('ai'), true);
    assert.equal(configDirty.has('brand'), true);
    assert.equal(configDirty.has('accounts'), false);
    assert.equal(configDirty.has('advanced'), false);

    const allDirty = computeDirtySubTabs(edited, base, ['YOUTUBE_CLIENT_ID', 'R2_BUCKET_EXTRA']);
    assert.equal(allDirty.has('ai'), true);
    assert.equal(allDirty.has('brand'), true);
    assert.equal(allDirty.has('accounts'), true);
    assert.equal(allDirty.has('advanced'), true);
  });

  it('guards against sending saved API keys to changed third-party hosts and formats bytes', () => {
    assert.equal(
      baseUrlHostChangedWithoutNewKey({
        draftUrl: 'https://evil.example/v1',
        savedUrl: 'https://api.openai.com/v1',
        hasUnsavedNewKey: false,
        isActiveKeySaved: true,
      }),
      true,
    );
    assert.equal(
      baseUrlHostChangedWithoutNewKey({
        draftUrl: 'https://api.openai.com/v2',
        savedUrl: 'https://api.openai.com/v1',
        hasUnsavedNewKey: false,
        isActiveKeySaved: true,
      }),
      false,
    );
    assert.equal(
      baseUrlHostChangedWithoutNewKey({
        draftUrl: 'http://127.0.0.1:11434/v1',
        savedUrl: 'https://api.openai.com/v1',
        hasUnsavedNewKey: false,
        isActiveKeySaved: true,
      }),
      false,
    );
    assert.equal(formatBytes(0), '0 B');
    assert.equal(formatBytes(1536), '1.5 KB');
    assert.equal(formatBytes(5 * 1024 * 1024), '5.0 MB');
  });
});
