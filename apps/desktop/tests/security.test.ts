import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import {
  isApiKeySecretName,
  llmSecretKeyForProvider,
  looksLikeUrl,
  validateExternalHttpsUrl,
} from '../src/lib/security.ts';

describe('frontend security & credential validation helpers', () => {
  it('allows clean https URLs and blocks unsafe schemes or embedded credentials', () => {
    assert.equal(
      validateExternalHttpsUrl(' https://github.com/adityaikhbalm/kanalcast '),
      'https://github.com/adityaikhbalm/kanalcast',
    );
    assert.throws(() => validateExternalHttpsUrl('http://example.com'), /non-HTTPS/i);
    assert.throws(() => validateExternalHttpsUrl('javascript:alert(1)'), /non-HTTPS/i);
    assert.throws(() => validateExternalHttpsUrl('file:///C:/Windows/win.ini'), /non-HTTPS/i);
    assert.throws(
      () => validateExternalHttpsUrl('https://user:pass@example.com/path'),
      /embedded credentials/i,
    );
    assert.throws(() => validateExternalHttpsUrl('not a url'), /invalid external URL/i);
  });

  it('maps each LLM provider to its isolated secret key slot', () => {
    assert.equal(llmSecretKeyForProvider('gemini'), 'LLM_API_KEY_GEMINI');
    assert.equal(llmSecretKeyForProvider('openai'), 'LLM_API_KEY_OPENAI');
    assert.equal(llmSecretKeyForProvider('openai_compatible'), 'LLM_API_KEY_COMPATIBLE');
    assert.equal(llmSecretKeyForProvider('anthropic'), 'LLM_API_KEY_ANTHROPIC');
    assert.equal(llmSecretKeyForProvider('unknown'), 'LLM_API_KEY');
    assert.equal(llmSecretKeyForProvider(undefined), 'LLM_API_KEY');
  });

  it('flags URLs accidentally pasted into LLM or Whisper API key fields', () => {
    assert.equal(isApiKeySecretName('LLM_API_KEY_COMPATIBLE'), true);
    assert.equal(isApiKeySecretName('WHISPER_API_KEY'), true);
    assert.equal(isApiKeySecretName('YOUTUBE_CLIENT_ID'), false);

    assert.equal(looksLikeUrl('https://api.inferhub.dev/v1'), true);
    assert.equal(looksLikeUrl('HTTP://127.0.0.1:11434/v1'), true);
    assert.equal(looksLikeUrl('sk-demo-key-1234567890'), false);
  });
});
