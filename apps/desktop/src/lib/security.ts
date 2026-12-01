export function validateExternalHttpsUrl(rawUrl: string): string {
  const trimmed = rawUrl.trim();
  let parsed: URL;
  try {
    parsed = new URL(trimmed);
  } catch {
    throw new Error('Blocked invalid external URL.');
  }
  if (parsed.protocol !== 'https:') {
    throw new Error(`Blocked non-HTTPS external URL protocol: ${parsed.protocol}`);
  }
  if (parsed.username || parsed.password) {
    throw new Error('Blocked external URL containing embedded credentials.');
  }
  return parsed.toString();
}

export function llmSecretKeyForProvider(provider: string | undefined): string {
  switch ((provider ?? '').trim().toLowerCase()) {
    case 'gemini':
      return 'LLM_API_KEY_GEMINI';
    case 'openai':
      return 'LLM_API_KEY_OPENAI';
    case 'openai_compatible':
      return 'LLM_API_KEY_COMPATIBLE';
    case 'anthropic':
      return 'LLM_API_KEY_ANTHROPIC';
    default:
      return 'LLM_API_KEY';
  }
}

export function isApiKeySecretName(key: string): boolean {
  return key.startsWith('LLM_API_KEY') || key === 'WHISPER_API_KEY';
}

export function looksLikeUrl(val: string): boolean {
  const lower = val.trim().toLowerCase();
  return lower.startsWith('http://') || lower.startsWith('https://');
}
