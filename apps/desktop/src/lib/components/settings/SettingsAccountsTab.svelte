<script lang="ts">
  import { onDestroy } from 'svelte';
  import { api, isTauriRuntime, openExternalUrl } from '../../api';
  import CredentialInputRow from '../CredentialInputRow.svelte';
  import Icon from '../Icon.svelte';
  import { i18n } from '../../i18n/index.svelte';
  import {
    TREND_REGIONS,
    YT_CATEGORIES,
    YT_CATEGORY_ID_SET,
    YT_REDIRECT_URI,
  } from '../../settingsConfig';
  import type { AppConfig, OAuthManualStart, SystemStatus } from '../../types';

  interface Props {
    status: SystemStatus | null;
    draft: AppConfig | null;
    inlineSecrets: Record<string, string>;
    savedSecretSet: Set<string>;
    savedSecretHints: Record<string, string>;
    savingSecretKey: string | null;
    discoveringMetaIds: boolean;
    discoveringThreadsId: boolean;
    onInlineSecretChange: (key: string, value: string) => void;
    onSaveSecret: (key: string, value: string) => Promise<boolean> | void;
    onFlushAccountSecrets: (keys: string[]) => Promise<void>;
    onSyncRedirectUri: (uri: string) => void;
    onDiscoverMetaIds: () => Promise<void> | void;
    onDiscoverThreadsId: () => Promise<void> | void;
    onRefresh: () => Promise<void>;
    onToast: (toast: { kind: 'ok' | 'err'; text: string } | null) => void;
  }

  let {
    status,
    draft = $bindable(),
    inlineSecrets,
    savedSecretSet,
    savedSecretHints,
    savingSecretKey,
    discoveringMetaIds,
    discoveringThreadsId,
    onInlineSecretChange,
    onSaveSecret,
    onFlushAccountSecrets,
    onSyncRedirectUri,
    onDiscoverMetaIds,
    onDiscoverThreadsId,
    onRefresh,
    onToast,
  }: Props = $props();

  let oauthLocalBusy = $state<'youtube' | 'meta' | null>(null);
  let manualSession = $state.raw<OAuthManualStart | null>(null);
  let manualCodeInput = $state('');
  let manualBusy = $state(false);
  let refreshingThreads = $state(false);
  let copiedUri = $state<string | null>(null);
  let copiedUriTimer: ReturnType<typeof setTimeout> | null = null;
  let ytCatCustomMode = $state(false);

  $effect(() => {
    const cat = draft?.youtube_default_category_id?.trim() ?? '';
    if (cat && !YT_CATEGORY_ID_SET.has(cat)) {
      ytCatCustomMode = true;
    }
  });

  onDestroy(() => {
    if (oauthLocalBusy !== null && isTauriRuntime()) {
      void api.oauthCancelLocalhost();
    }
    if (manualSession !== null) {
      manualSession = null;
      manualCodeInput = '';
      if (isTauriRuntime()) {
        void api.oauthCancelManual();
      }
    }
    if (copiedUriTimer) clearTimeout(copiedUriTimer);
  });

  let httpsRedirectUri = $derived(draft?.oauth_https_redirect_uri ?? '');

  function setHttpsRedirectUri(val: string) {
    if (draft) {
      draft.oauth_https_redirect_uri = val;
    }
  }

  async function copyRedirectUri(uri: string) {
    try {
      await navigator.clipboard.writeText(uri);
      copiedUri = uri;
      if (copiedUriTimer) clearTimeout(copiedUriTimer);
      copiedUriTimer = setTimeout(() => {
        if (copiedUri === uri) copiedUri = null;
        copiedUriTimer = null;
      }, 1800);
    } catch {
      copiedUri = null;
    }
  }

  async function startLocalhostOAuth(provider: 'youtube' | 'meta') {
    if (!isTauriRuntime()) {
      onToast({ kind: 'err', text: i18n.t.studio.errPreviewNoTauri });
      return;
    }
    oauthLocalBusy = provider;
    onToast(null);
    try {
      await onFlushAccountSecrets(
        provider === 'youtube'
          ? ['YOUTUBE_CLIENT_ID', 'YOUTUBE_CLIENT_SECRET']
          : ['META_APP_ID', 'META_APP_SECRET'],
      );
      const res = await api.oauthLoginLocalhost(provider);
      await onRefresh();
      onToast({ kind: 'ok', text: res.message });
    } catch (e) {
      const raw = String(e);
      if (raw.toLowerCase().includes('cancelled')) {
        onToast({ kind: 'err', text: i18n.t.settings.oauthCancelledMsg });
      } else {
        onToast({ kind: 'err', text: `${i18n.t.settings.oauthFailPrefix} ${raw}` });
      }
    } finally {
      oauthLocalBusy = null;
    }
  }

  async function cancelLocalhostOAuth() {
    if (!isTauriRuntime()) return;
    try {
      await api.oauthCancelLocalhost();
    } catch {
      // ignore cancel errors
    }
  }

  async function startManualOAuth(provider: 'meta' | 'threads' | 'tiktok') {
    if (!isTauriRuntime()) {
      onToast({ kind: 'err', text: i18n.t.studio.errPreviewNoTauri });
      return;
    }
    const redir = httpsRedirectUri.trim();
    if (!redir.startsWith('https://')) {
      onToast({ kind: 'err', text: i18n.t.settings.oauthNeedHttpsErr });
      return;
    }
    manualBusy = true;
    onToast(null);
    try {
      const credKeys =
        provider === 'meta'
          ? ['META_APP_ID', 'META_APP_SECRET']
          : provider === 'threads'
            ? ['THREADS_APP_ID', 'THREADS_APP_SECRET']
            : ['TIKTOK_CLIENT_KEY', 'TIKTOK_CLIENT_SECRET'];
      await onFlushAccountSecrets(credKeys);
      manualSession = await api.oauthStartManual(provider, redir);
      onSyncRedirectUri(redir);
      await onRefresh();
      manualCodeInput = '';
    } catch (e) {
      onToast({ kind: 'err', text: `${i18n.t.settings.oauthFailPrefix} ${String(e)}` });
    } finally {
      manualBusy = false;
    }
  }

  async function completeManualOAuth() {
    if (!manualSession) return;
    if (!isTauriRuntime()) {
      onToast({ kind: 'err', text: i18n.t.studio.errPreviewNoTauri });
      return;
    }
    const code = manualCodeInput.trim();
    if (!code) {
      onToast({ kind: 'err', text: i18n.t.settings.oauthNeedCodeErr });
      return;
    }
    manualBusy = true;
    onToast(null);
    try {
      const prov: 'meta' | 'threads' | 'tiktok' =
        manualSession.provider === 'tiktok'
          ? 'tiktok'
          : manualSession.provider === 'meta'
            ? 'meta'
            : 'threads';
      const res = await api.oauthCompleteManual(
        prov,
        httpsRedirectUri.trim(),
        code,
        manualSession.verifier,
      );
      manualSession = null;
      manualCodeInput = '';
      await onRefresh();
      onToast({ kind: 'ok', text: res.message });
    } catch (e) {
      const errText = String(e);
      const isLocalInputMismatch =
        errText.includes('CSRF state mismatch') ||
        errText.includes('missing OAuth state') ||
        errText.includes('missing OAuth code');
      if (!isLocalInputMismatch) {
        // Backend already consumed the one-time Step 1 session before token exchange failed.
        manualSession = null;
        manualCodeInput = '';
      }
      onToast({ kind: 'err', text: `${i18n.t.settings.oauthFailPrefix} ${errText}` });
    } finally {
      manualBusy = false;
    }
  }

  function cancelManualOAuth() {
    manualSession = null;
    manualCodeInput = '';
    if (isTauriRuntime()) void api.oauthCancelManual();
  }

  async function handleRefreshThreads() {
    if (!isTauriRuntime()) {
      onToast({ kind: 'err', text: i18n.t.studio.errPreviewNoTauri });
      return;
    }
    refreshingThreads = true;
    onToast(null);
    try {
      const res = await api.oauthRefreshThreads();
      await onRefresh();
      onToast({ kind: 'ok', text: res.message });
    } catch (e) {
      onToast({ kind: 'err', text: `${i18n.t.settings.oauthFailPrefix} ${String(e)}` });
    } finally {
      refreshingThreads = false;
    }
  }

  let socialCredentials = $derived(
    (status?.credentials ?? []).filter((c) =>
      ['youtube', 'instagram', 'facebook', 'threads', 'tiktok'].includes(c.platform),
    ),
  );

  let readySocialCount = $derived(
    socialCredentials.filter((c) => c.configured && c.has_token).length,
  );

  function isSecretSaved(key: string): boolean {
    return savedSecretSet.has(key);
  }

  function hasPlatformToken(platform: string): boolean {
    return Boolean(status?.credentials.find((c) => c.platform === platform)?.has_token);
  }

  function countSavedSecrets(keys: string[]): number {
    return keys.filter((k) => savedSecretSet.has(k)).length;
  }

  function hasPlatformClientCreds(platform: string): boolean {
    if (platform === 'youtube') {
      return isSecretSaved('YOUTUBE_CLIENT_ID') && isSecretSaved('YOUTUBE_CLIENT_SECRET');
    }
    if (platform === 'instagram' || platform === 'facebook') {
      return isSecretSaved('META_APP_ID') && isSecretSaved('META_APP_SECRET');
    }
    if (platform === 'threads') {
      return isSecretSaved('THREADS_APP_ID') && isSecretSaved('THREADS_APP_SECRET');
    }
    if (platform === 'tiktok') {
      return isSecretSaved('TIKTOK_CLIENT_KEY') && isSecretSaved('TIKTOK_CLIENT_SECRET');
    }
    return false;
  }

  function platformStatusBadge(c: {
    platform: string;
    configured: boolean;
    has_token: boolean;
  }): { text: string; cls: string } {
    if (c.configured && c.has_token) {
      return { text: i18n.t.settings.statusReady, cls: 'tag-emerald' };
    }
    const hasClient = hasPlatformClientCreds(c.platform);
    if (c.has_token && !c.configured) {
      return {
        text: hasClient ? i18n.t.settings.statusNeedsId : i18n.t.settings.statusNeedsAppCreds,
        cls: 'tag-amber',
      };
    }
    if (c.configured || hasClient) {
      return { text: i18n.t.settings.statusNeedsAuth, cls: 'tag-amber' };
    }
    return { text: i18n.t.settings.statusUnconfigured, cls: 'tag-neutral' };
  }

  function tokenLifecycleBadge(
    c: { has_token: boolean; expires_at?: string | null; token_lifecycle?: string | null },
  ): { text: string; cls: string } | null {
    if (!c.has_token) return null;
    if (c.token_lifecycle === 'production') {
      return { text: i18n.t.settings.tokenProduction, cls: 'tag-accent' };
    }
    if (c.token_lifecycle === 'testing_7d') {
      if (c.expires_at) {
        const ms = Date.parse(c.expires_at) - Date.now();
        if (!Number.isNaN(ms)) {
          const days = Math.ceil(ms / 86_400_000);
          if (days <= 0) {
            return { text: i18n.t.settings.tokenExpired, cls: 'tag-danger' };
          }
          return {
            text: `${i18n.t.settings.tokenTesting7d} · ~${days} ${i18n.t.settings.tokenDaysLeftUnit}`,
            cls: 'tag-amber',
          };
        }
      }
      return { text: i18n.t.settings.tokenTesting7d, cls: 'tag-amber' };
    }
    if (c.expires_at) {
      const ms = Date.parse(c.expires_at) - Date.now();
      if (!Number.isNaN(ms)) {
        const days = Math.ceil(ms / 86_400_000);
        if (days <= 0) {
          return { text: i18n.t.settings.tokenExpired, cls: 'tag-danger' };
        }
        return {
          text: `~${days} ${i18n.t.settings.tokenDaysLeftUnit}`,
          cls: days <= 5 ? 'tag-amber' : 'tag-neutral',
        };
      }
    }
    return null;
  }
</script>

{#if status}
  <section class="panel">
    <div class="panel-head-row">
      <h2 class="section-title">{i18n.t.settings.connectionsHeading}</h2>
      <span class="tag {readySocialCount > 0 ? 'tag-emerald' : 'tag-neutral'} mono">
        {readySocialCount}/{socialCredentials.length} {i18n.t.settings.readySummary}
      </span>
    </div>

    <div class="status-grid">
      {#each socialCredentials as c}
        {@const meta = i18n.localizeServiceMeta(c)}
        {@const lifecycle = tokenLifecycleBadge(c)}
        {@const statusBadge = platformStatusBadge(c)}
        <article class="cred-box">
          <div class="cred-top">
            <strong class="cred-name">{i18n.platformName(c.platform)}</strong>
            <span class="tag {statusBadge.cls}">{statusBadge.text}</span>
          </div>
          <div class="cred-mode">{meta.mode}</div>
          <div class="cred-det mono">{meta.details}</div>
          {#if lifecycle || (c.platform === 'threads' && c.has_token)}
            <div class="cred-foot">
              {#if lifecycle}
                <span class="tag {lifecycle.cls} mono">{lifecycle.text}</span>
              {/if}
              {#if c.platform === 'threads' && c.has_token && !draft?.threads_user_id?.trim()}
                <button
                  type="button"
                  class="btn btn-sm"
                  onclick={() => void onDiscoverThreadsId()}
                  disabled={discoveringThreadsId}
                >
                  <Icon name="refresh" size={12} />
                  <span>
                    {discoveringThreadsId
                      ? i18n.t.settings.metaDetectingIdsBtn
                      : i18n.t.settings.threadsDetectIdBtn}
                  </span>
                </button>
              {/if}
              {#if c.platform === 'threads' && c.has_token}
                <button
                  type="button"
                  class="btn btn-sm"
                  onclick={() => void handleRefreshThreads()}
                  disabled={refreshingThreads}
                >
                  <Icon name="refresh" size={12} />
                  <span>
                    {refreshingThreads
                      ? i18n.t.settings.refreshingThreadsBtn
                      : i18n.t.settings.refreshThreadsBtn}
                  </span>
                </button>
              {/if}
            </div>
          {/if}
        </article>
      {/each}
    </div>
  </section>
{/if}

<section class="panel">
  <div class="panel-head-row">
    <div>
      <h2 class="section-title">{i18n.t.settings.oauthHeading}</h2>
      <p class="sub-note">{i18n.t.settings.oauthDesc}</p>
    </div>
  </div>

  <div class="oauth-grid">
    <div class="oauth-card">
      <h3 class="oauth-card-title">{i18n.t.settings.oauthLocalTitle}</h3>
      <p class="sub-note">{i18n.t.settings.oauthLocalDesc}</p>

      <details class="inline-creds">
        <summary class="inline-creds-summary">
          {i18n.t.settings.inlineCredsToggle}
          <span class="mono summary-count">
            ({countSavedSecrets(['YOUTUBE_CLIENT_ID', 'YOUTUBE_CLIENT_SECRET'])}/2 {i18n.t.settings.credsSavedCountUnit})
          </span>
        </summary>
        <div class="inline-creds-body">
          {#each ['YOUTUBE_CLIENT_ID', 'YOUTUBE_CLIENT_SECRET'] as sk}
            <CredentialInputRow
              id={`sec-${sk}`}
              secretKeyId={sk}
              label={sk}
              labelMono={true}
              value={inlineSecrets[sk] ?? ''}
              placeholder={i18n.t.settings.secretPlaceholder}
              saved={isSecretSaved(sk)}
              savedHint={savedSecretHints[sk] ?? null}
              saving={savingSecretKey === sk}
              onInput={(v) => onInlineSecretChange(sk, v)}
              onSave={() => void onSaveSecret(sk, inlineSecrets[sk] ?? '')}
            />
          {/each}
        </div>
      </details>

      <div class="oauth-btn-row">
        <button
          type="button"
          class="btn {hasPlatformToken('youtube') ? '' : 'btn-primary'}"
          onclick={() => void startLocalhostOAuth('youtube')}
          disabled={oauthLocalBusy !== null}
        >
          <Icon name={hasPlatformToken('youtube') ? 'check' : 'external'} size={14} />
          <span>
            {oauthLocalBusy === 'youtube'
              ? i18n.t.settings.oauthWaitingBrowser
              : hasPlatformToken('youtube')
                ? i18n.t.settings.oauthYoutubeReconnectBtn
                : i18n.t.settings.oauthYoutubeBtn}
          </span>
        </button>
      </div>

      {#if oauthLocalBusy}
        <div class="oauth-wait-row">
          <span class="tag tag-amber">{i18n.t.settings.oauthWaitingBrowser}</span>
          <button type="button" class="btn btn-sm btn-danger" onclick={() => void cancelLocalhostOAuth()}>
            <Icon name="close" size={13} />
            <span>{i18n.t.settings.oauthCancelBtn}</span>
          </button>
        </div>
      {/if}

      <div class="uri-hints">
        <span class="field-label">{i18n.t.settings.oauthRedirectHintsLabel}</span>
        <div class="uri-chip-row">
          <code class="mono uri-code">{YT_REDIRECT_URI}</code>
          <button
            type="button"
            class="btn btn-sm"
            aria-label={`${i18n.t.studio.copyActiveBtn} ${YT_REDIRECT_URI}`}
            title={YT_REDIRECT_URI}
            onclick={() => void copyRedirectUri(YT_REDIRECT_URI)}
          >
            <Icon name={copiedUri === YT_REDIRECT_URI ? 'check' : 'copy'} size={12} />
          </button>
        </div>
      </div>
    </div>

    <div class="oauth-card">
      <h3 class="oauth-card-title">{i18n.t.settings.oauthManualTitle}</h3>
      <p class="sub-note">{i18n.t.settings.oauthManualDesc}</p>

      <details class="inline-creds">
        <summary class="inline-creds-summary">
          {i18n.t.settings.inlineCredsToggle}
          <span class="mono summary-count">
            ({countSavedSecrets(['META_APP_ID', 'META_APP_SECRET', 'THREADS_APP_ID', 'THREADS_APP_SECRET', 'TIKTOK_CLIENT_KEY', 'TIKTOK_CLIENT_SECRET'])}/6 {i18n.t.settings.credsSavedCountUnit})
          </span>
        </summary>
        <div class="inline-creds-body">
          {#each ['META_APP_ID', 'META_APP_SECRET', 'THREADS_APP_ID', 'THREADS_APP_SECRET', 'TIKTOK_CLIENT_KEY', 'TIKTOK_CLIENT_SECRET'] as sk}
            <CredentialInputRow
              id={`sec-${sk}`}
              secretKeyId={sk}
              label={sk}
              labelMono={true}
              value={inlineSecrets[sk] ?? ''}
              placeholder={i18n.t.settings.secretPlaceholder}
              saved={isSecretSaved(sk)}
              savedHint={savedSecretHints[sk] ?? null}
              saving={savingSecretKey === sk}
              onInput={(v) => onInlineSecretChange(sk, v)}
              onSave={() => void onSaveSecret(sk, inlineSecrets[sk] ?? '')}
            />
          {/each}
        </div>
      </details>

      <div>
        <label class="field-label" for="oauth-https-uri">
          {i18n.t.settings.oauthHttpsUriLabel}
        </label>
        <input
          id="oauth-https-uri"
          class="input mono"
          value={httpsRedirectUri}
          oninput={(e) => setHttpsRedirectUri(e.currentTarget.value)}
          placeholder={i18n.t.settings.oauthHttpsUriPlaceholder}
        />
      </div>

      <div class="oauth-btn-row">
        <button
          type="button"
          class="btn {hasPlatformToken('instagram') || hasPlatformToken('facebook') ? '' : 'btn-primary'}"
          onclick={() => void startManualOAuth('meta')}
          disabled={manualBusy}
        >
          <Icon
            name={hasPlatformToken('instagram') || hasPlatformToken('facebook') ? 'check' : 'external'}
            size={14}
          />
          <span>
            {hasPlatformToken('instagram') || hasPlatformToken('facebook')
              ? i18n.t.settings.oauthMetaReconnectBtn
              : i18n.t.settings.oauthMetaBtn}
          </span>
        </button>
        <button
          type="button"
          class="btn"
          onclick={() => void startManualOAuth('threads')}
          disabled={manualBusy}
        >
          <Icon name={hasPlatformToken('threads') ? 'check' : 'external'} size={14} />
          <span>
            {hasPlatformToken('threads')
              ? i18n.t.settings.oauthStartThreadsReconnectBtn
              : i18n.t.settings.oauthStartThreadsBtn}
          </span>
        </button>
        <button
          type="button"
          class="btn"
          onclick={() => void startManualOAuth('tiktok')}
          disabled={manualBusy}
        >
          <Icon name={hasPlatformToken('tiktok') ? 'check' : 'external'} size={14} />
          <span>
            {hasPlatformToken('tiktok')
              ? i18n.t.settings.oauthStartTiktokReconnectBtn
              : i18n.t.settings.oauthStartTiktokBtn}
          </span>
        </button>
      </div>

      {#if (hasPlatformToken('instagram') || hasPlatformToken('facebook')) && (!draft?.meta_page_id?.trim() || !draft?.meta_ig_user_id?.trim())}
        <div class="meta-missing-id-box" role="status">
          <div class="meta-missing-id-text">
            <strong>{i18n.t.settings.metaMissingIdsTitle}</strong>
            <span>{i18n.t.settings.metaMissingIdsDesc}</span>
          </div>
          <button
            type="button"
            class="btn btn-sm"
            disabled={discoveringMetaIds}
            onclick={() => void onDiscoverMetaIds()}
          >
            <Icon name="refresh" size={13} />
            <span>
              {discoveringMetaIds
                ? i18n.t.settings.metaDetectingIdsBtn
                : i18n.t.settings.metaDetectIdsBtn}
            </span>
          </button>
        </div>
      {/if}

      {#if hasPlatformToken('threads') && !draft?.threads_user_id?.trim()}
        <div class="meta-missing-id-box" role="status">
          <div class="meta-missing-id-text">
            <strong>{i18n.t.settings.threadsMissingIdTitle}</strong>
            <span>{i18n.t.settings.threadsMissingIdDesc}</span>
          </div>
          <button
            type="button"
            class="btn btn-sm"
            disabled={discoveringThreadsId}
            onclick={() => void onDiscoverThreadsId()}
          >
            <Icon name="refresh" size={13} />
            <span>
              {discoveringThreadsId
                ? i18n.t.settings.metaDetectingIdsBtn
                : i18n.t.settings.threadsDetectIdBtn}
            </span>
          </button>
        </div>
      {/if}

      {#if manualSession}
        <div class="manual-step2">
          <div class="manual-step2-head">
            <span class="tag tag-amber">
              {manualSession.provider === 'meta'
                ? 'Meta (IG & FB)'
                : manualSession.provider === 'tiktok'
                  ? 'TikTok'
                  : 'Threads'}
            </span>
            <button
              type="button"
              class="btn btn-sm btn-ghost"
              onclick={() => {
                if (!manualSession) return;
                void openExternalUrl(manualSession.auth_url).catch((e) =>
                  onToast({
                    kind: 'err',
                    text: `${i18n.t.settings.openUrlFailPrefix} ${String(e)}`,
                  }),
                );
              }}
            >
              <Icon name="external" size={12} />
              <span>{i18n.t.settings.oauthReopenBrowser}</span>
            </button>
          </div>
          <label class="field-label" for="oauth-manual-code">
            {i18n.t.settings.oauthStep2Label}
          </label>
          <input
            id="oauth-manual-code"
            class="input mono"
            autocomplete="off"
            autocapitalize="off"
            autocorrect="off"
            spellcheck={false}
            bind:value={manualCodeInput}
            placeholder={i18n.t.settings.oauthStep2Placeholder}
          />
          <div class="oauth-btn-row">
            <button
              type="button"
              class="btn btn-amber"
              onclick={() => void completeManualOAuth()}
              disabled={manualBusy || !manualCodeInput.trim()}
            >
              <Icon name="check" size={14} />
              <span>{i18n.t.settings.oauthCompleteBtn}</span>
            </button>
            <button
              type="button"
              class="btn btn-ghost"
              onclick={cancelManualOAuth}
              disabled={manualBusy}
            >
              {i18n.t.settings.oauthCancelBtn}
            </button>
          </div>
        </div>
      {/if}
    </div>
  </div>
</section>

{#if draft}
  <section class="panel">
    <div class="panel-head-row">
      <h2 class="section-title">{i18n.t.settings.publishDefaultsHeading}</h2>
    </div>
    <div class="form">
      <div class="grid-2">
        <div>
          <label class="field-label" for="cfg-cat">{i18n.t.settings.ytCatLabel}</label>
          <select
            id="cfg-cat"
            class="select"
            value={ytCatCustomMode ? '__custom__' : draft.youtube_default_category_id}
            onchange={(e) => {
              if (!draft) return;
              const val = e.currentTarget.value;
              if (val === '__custom__') {
                ytCatCustomMode = true;
              } else {
                ytCatCustomMode = false;
                draft.youtube_default_category_id = val;
              }
            }}
          >
            {#each YT_CATEGORIES as cat}
              <option value={cat.id}>
                {i18n.locale === 'id' ? cat.idLabel : cat.enLabel}
              </option>
            {/each}
            <option value="__custom__">{i18n.t.settings.ytCatCustomOpt}</option>
          </select>
          {#if ytCatCustomMode}
            <div class="custom-cat-wrap">
              <label class="field-label" for="cfg-cat-custom">
                {i18n.t.settings.ytCatCustomLabel}
              </label>
              <input
                id="cfg-cat-custom"
                class="input mono"
                inputmode="numeric"
                bind:value={draft.youtube_default_category_id}
                placeholder={i18n.t.settings.ytCatCustomPlaceholder}
              />
            </div>
          {/if}
        </div>
        <div>
          <label class="field-label" for="cfg-ttm">{i18n.t.settings.tiktokModeLabel}</label>
          <select id="cfg-ttm" class="select" bind:value={draft.tiktok_post_mode}>
            <option value="UPLOAD">{i18n.t.settings.tiktokModeUpload}</option>
            <option value="DIRECT_POST">{i18n.t.settings.tiktokModeDirect}</option>
          </select>
        </div>
      </div>
      <label class="studio-check">
        <input type="checkbox" bind:checked={draft.youtube_audit_locked_private} />
        <span>{i18n.t.settings.ytPreAuditLabel}</span>
      </label>
      <label class="studio-check">
        <input type="checkbox" bind:checked={draft.youtube_advanced_features_enabled} />
        <span>{i18n.t.settings.ytAdvancedFeaturesLabel}</span>
      </label>
      <div class="grid-2">
        <div>
          <label class="field-label" for="cfg-trend-region">
            {i18n.t.settings.trendRegionLabel}
          </label>
          <select
            id="cfg-trend-region"
            class="select"
            bind:value={draft.trend_default_region}
          >
            {#each TREND_REGIONS as reg}
              <option value={reg.code}>{reg.label}</option>
            {/each}
          </select>
        </div>
      </div>
    </div>
  </section>
{/if}

<style>
  .panel-head-row {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    flex-wrap: wrap;
    gap: 10px 14px;
    margin-bottom: 14px;
  }

  .panel-head-row > div {
    flex: 1 1 200px;
    min-width: 0;
  }

  .sub-note {
    margin: 4px 0 0 0;
    color: var(--text-muted);
    font-size: 12.5px;
    line-height: 1.45;
  }

  .status-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(215px, 1fr));
    gap: 10px;
  }

  .cred-box {
    padding: 12px 13px;
    background: var(--bg-inset);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .cred-top {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .cred-name {
    font-size: 13px;
    font-weight: 700;
  }

  .cred-mode {
    font-size: 12px;
    color: var(--text-secondary);
  }

  .cred-det {
    font-size: 11px;
    color: var(--text-muted);
    word-break: break-word;
  }

  .cred-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 4px;
    padding-top: 6px;
    border-top: 1px solid var(--border);
  }

  .oauth-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 14px;
  }

  .oauth-card {
    padding: 15px 16px;
    background: var(--bg-inset);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    display: flex;
    flex-direction: column;
    gap: 11px;
  }

  .oauth-card-title {
    margin: 0;
    font-size: 14px;
    font-weight: 700;
  }

  .inline-creds {
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--bg-surface);
    padding: 8px 11px;
  }

  .inline-creds-summary {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--accent);
    user-select: none;
  }

  .summary-count {
    margin-left: 6px;
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-muted);
  }

  .inline-creds-body {
    margin-top: 10px;
    display: flex;
    flex-direction: column;
    gap: 9px;
  }

  .custom-cat-wrap {
    margin-top: 8px;
  }

  .oauth-btn-row {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .oauth-wait-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
    padding-top: 4px;
  }

  .uri-hints {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding-top: 8px;
    border-top: 1px solid var(--border);
  }

  .uri-chip-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 5px 8px;
    background: var(--bg-surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
  }

  .uri-code {
    font-size: 11.5px;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .manual-step2 {
    padding-top: 10px;
    border-top: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    gap: 9px;
  }

  .manual-step2-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .form {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .meta-missing-id-box {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 10px;
    padding: 10px 12px;
    border-radius: var(--radius-md);
    background: var(--amber-soft);
    border: 1px solid var(--amber-border);
    font-size: 12px;
    line-height: 1.45;
  }

  .meta-missing-id-text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    flex: 1 1 220px;
    color: var(--text);
  }

  .meta-missing-id-text span {
    color: var(--text-secondary);
  }

  @media (max-width: 1120px) {
    .status-grid {
      grid-template-columns: repeat(auto-fit, minmax(175px, 1fr));
    }
    .oauth-grid {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
