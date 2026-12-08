<script lang="ts">
  import { APP_VERSION, openExternalUrl } from '../api';
  import BrandMark from '../components/BrandMark.svelte';
  import FloatingToast from '../components/FloatingToast.svelte';
  import Icon from '../components/Icon.svelte';
  import { i18n } from '../i18n/index.svelte';
  import type { SystemStatus } from '../types';
  import type { AppUpdateState } from '../updater';

  interface Props {
    status: SystemStatus | null;
    updateState: AppUpdateState;
    connectedPlatformsCount: number;
    onCheckUpdate: () => void;
    onInstallUpdate: () => void;
    onToggleAutoUpdate: (enabled: boolean) => Promise<void>;
    onOpenSettings: () => void;
  }

  let {
    status,
    updateState,
    connectedPlatformsCount,
    onCheckUpdate,
    onInstallUpdate,
    onToggleAutoUpdate,
    onOpenSettings,
  }: Props = $props();

  let savingToggle = $state(false);
  let toast = $state<{ kind: 'ok' | 'err'; text: string } | null>(null);

  let autoUpdateEnabled = $derived(status?.config.auto_update_enabled !== false);
  let installedVersion = $derived(status?.version ?? APP_VERSION);

  let ffmpegSummary = $derived.by(() => {
    const raw = status?.ffmpeg_version;
    if (!raw) return i18n.t.about.envFfmpegMissing;
    const firstLine = raw.split(/\r?\n/)[0]?.trim() ?? raw;
    return firstLine.length > 52 ? `${firstLine.slice(0, 52)}...` : firstLine;
  });

  let whisperSummary = $derived.by(() => {
    const ws = status?.whisper_status;
    if (!ws) return i18n.t.about.envWhisperNotReady;
    if (ws.mode === 'offline' && ws.ready) {
      return `${i18n.t.about.envWhisperReadyOffline} (${ws.active_model_id})`;
    }
    if (ws.mode === 'online' && ws.online_configured) {
      return i18n.t.about.envWhisperReadyOnline;
    }
    return i18n.t.about.envWhisperNotReady;
  });

  let aiSummary = $derived.by(() => {
    const prov = status?.config.llm_provider?.trim().toLowerCase() ?? '';
    const model = status?.config.llm_model?.trim() ?? '';
    if (!prov || prov === 'none') return i18n.t.about.envAiUnconfigured;
    return model ? `${prov} (${model})` : prov;
  });

  let lastCheckedFormatted = $derived.by(() => {
    if (!updateState.lastCheckedAt) return null;
    const dt = new Date(updateState.lastCheckedAt);
    if (Number.isNaN(dt.getTime())) return null;
    return dt.toLocaleTimeString(i18n.locale === 'id' ? 'id-ID' : 'en-US', {
      hour: '2-digit',
      minute: '2-digit',
      second: '2-digit',
    });
  });

  async function handleToggleChange(enabled: boolean) {
    if (savingToggle) return;
    savingToggle = true;
    try {
      await onToggleAutoUpdate(enabled);
      toast = {
        kind: 'ok',
        text: enabled
          ? i18n.t.about.updatesToggledOnMsg
          : i18n.t.about.updatesToggledOffMsg,
      };
    } catch (err) {
      toast = { kind: 'err', text: String(err) };
    } finally {
      savingToggle = false;
    }
  }
</script>

<div class="about-page">
  <header class="page-head">
    <div>
      <h1 class="page-title">{i18n.t.about.pageTitle}</h1>
      <p class="page-desc">{i18n.t.about.pageDesc}</p>
    </div>
  </header>

  <div class="about-grid">
    <!-- Left Column: Identity + Signed Auto-Update -->
    <div class="about-col">
      <!-- App Updates (Ed25519 Signed Auto-Update) -->
      <section class="panel update-panel">
        <div class="panel-head-row">
          <div>
            <h2 class="section-title">{i18n.t.about.updatesHeading}</h2>
            <p class="sub-note">{i18n.t.about.updatesDesc}</p>
          </div>
          <span class="tag tag-accent">
            <Icon name="shield" size={12} />
            <span>{i18n.t.about.updatesSignedBadge}</span>
          </span>
        </div>

        <div class="version-bar">
          <div class="version-meta">
            <span class="meta-label">{i18n.t.about.updatesCurrentVersionLabel}</span>
            <strong class="mono version-val">v{installedVersion}</strong>
          </div>

          <div class="status-pills">
            {#if updateState.availableVersion}
              <span class="tag tag-accent mono">
                {i18n.t.about.updatesAvailablePrefix} v{updateState.availableVersion}
              </span>
            {:else if updateState.upToDate}
              <span class="tag tag-ok">
                <Icon name="check" size={12} />
                <span>{i18n.t.about.updatesUpToDateMsg}</span>
              </span>
            {/if}
            {#if lastCheckedFormatted}
              <span class="checked-time mono">
                {i18n.t.about.updatesLastCheckedLabel}: {lastCheckedFormatted}
              </span>
            {/if}
          </div>
        </div>

        <label class="toggle-card">
          <input
            type="checkbox"
            checked={autoUpdateEnabled}
            disabled={savingToggle}
            onchange={(e) => void handleToggleChange(e.currentTarget.checked)}
          />
          <span class="toggle-label">{i18n.t.about.updatesAutoToggleLabel}</span>
        </label>

        {#if updateState.downloading}
          <div class="progress-wrap" role="status" aria-live="polite">
            <div class="progress-head">
              <span>{i18n.t.about.updatesInstallingBtn}</span>
              <span class="mono">{updateState.downloadPercent}%</span>
            </div>
            <div class="progress-track">
              <div class="progress-fill" style="width: {updateState.downloadPercent}%"></div>
            </div>
          </div>
        {/if}

        {#if updateState.availableVersion && updateState.releaseNotes}
          <div class="notes-box">
            <div class="notes-head">{i18n.t.about.updatesNotesHeading}</div>
            <p class="notes-body">{updateState.releaseNotes}</p>
          </div>
        {/if}

        {#if updateState.previewNotice}
          <div class="inline-notice" role="status">
            <Icon name="info" size={14} />
            <span>{i18n.t.about.updatesPreviewNote}</span>
          </div>
        {:else if updateState.error}
          <div class="inline-notice inline-error" role="alert">
            <Icon name="alert" size={14} />
            <span>{updateState.error}</span>
          </div>
        {/if}

        <div class="action-row">
          <button
            type="button"
            class="btn btn-primary btn-sm"
            disabled={updateState.checking || updateState.downloading}
            onclick={onCheckUpdate}
          >
            <Icon name="refresh" size={14} />
            <span>
              {updateState.checking
                ? i18n.t.about.updatesCheckingBtn
                : i18n.t.about.updatesCheckBtn}
            </span>
          </button>

          {#if updateState.availableVersion}
            <button
              type="button"
              class="btn btn-sm"
              disabled={updateState.downloading}
              onclick={onInstallUpdate}
            >
              {updateState.downloading
                ? `${i18n.t.about.updatesInstallingBtn} (${updateState.downloadPercent}%)`
                : `${i18n.t.about.updatesInstallBtn} v${updateState.availableVersion}`}
            </button>
          {/if}

          <button
            type="button"
            class="btn btn-sm btn-ghost"
            onclick={() =>
              void openExternalUrl('https://github.com/adityaikhbalm/kanalcast/releases')}
          >
            <Icon name="external" size={13} />
            <span>{i18n.t.about.releasesBtn}</span>
          </button>
        </div>
      </section>

      <!-- Brand & Application Identity -->
      <section class="panel identity-panel">
        <div class="identity-head">
          <div class="identity-brand">
            <BrandMark size={42} />
            <div>
              <div class="identity-title-row">
                <h2 class="identity-name">KanalCast</h2>
                <span class="tag tag-neutral mono">v{installedVersion}</span>
                <span class="tag tag-neutral">{i18n.t.about.licenseBadge}</span>
              </div>
              <p class="identity-tagline">{i18n.t.about.identityTagline}</p>
            </div>
          </div>
        </div>

        <p class="identity-summary">{i18n.t.about.identitySummary}</p>

        <div class="spec-grid">
          <div class="spec-item">
            <span class="spec-label">{i18n.t.about.stackLabel}</span>
            <strong class="spec-val mono">{i18n.t.about.stackValue}</strong>
          </div>
          <div class="spec-item">
            <span class="spec-label">{i18n.t.about.privacyModelLabel}</span>
            <strong class="spec-val">{i18n.t.about.privacyModelValue}</strong>
          </div>
          <div class="spec-item">
            <span class="spec-label">{i18n.t.about.licenseLabel}</span>
            <strong class="spec-val">{i18n.t.about.licenseValue}</strong>
          </div>
        </div>

        <div class="action-row">
          <button
            type="button"
            class="btn btn-sm"
            onclick={() => void openExternalUrl('https://github.com/adityaikhbalm/kanalcast')}
          >
            <Icon name="external" size={13} />
            <span>{i18n.t.about.repoBtn}</span>
          </button>
          <button
            type="button"
            class="btn btn-sm btn-ghost"
            onclick={() =>
              void openExternalUrl('https://github.com/adityaikhbalm/kanalcast/issues')}
          >
            <Icon name="external" size={13} />
            <span>{i18n.t.about.issuesBtn}</span>
          </button>
        </div>
      </section>
    </div>

    <!-- Right Column: Security Posture + Local Runtime Diagnostics -->
    <div class="about-col">
      <section class="panel">
        <div class="panel-head-row">
          <div>
            <h2 class="section-title">{i18n.t.about.securityHeading}</h2>
            <p class="sub-note">{i18n.t.about.securityDesc}</p>
          </div>
        </div>

        <ul class="security-list">
          <li class="security-item">
            <span class="sec-icon" aria-hidden="true">
              <Icon name="key" size={15} />
            </span>
            <div>
              <div class="sec-title">{i18n.t.about.secVaultTitle}</div>
              <p class="sec-desc">{i18n.t.about.secVaultDesc}</p>
            </div>
          </li>
          <li class="security-item">
            <span class="sec-icon" aria-hidden="true">
              <Icon name="shield" size={15} />
            </span>
            <div>
              <div class="sec-title">{i18n.t.about.secR2Title}</div>
              <p class="sec-desc">{i18n.t.about.secR2Desc}</p>
            </div>
          </li>
          <li class="security-item">
            <span class="sec-icon" aria-hidden="true">
              <Icon name="check" size={15} />
            </span>
            <div>
              <div class="sec-title">{i18n.t.about.secIntegrityTitle}</div>
              <p class="sec-desc">{i18n.t.about.secIntegrityDesc}</p>
            </div>
          </li>
          <li class="security-item">
            <span class="sec-icon" aria-hidden="true">
              <Icon name="globe" size={15} />
            </span>
            <div>
              <div class="sec-title">{i18n.t.about.secTelemetryTitle}</div>
              <p class="sec-desc">{i18n.t.about.secTelemetryDesc}</p>
            </div>
          </li>
        </ul>
      </section>

      <section class="panel">
        <div class="panel-head-row">
          <div>
            <h2 class="section-title">{i18n.t.about.envHeading}</h2>
            <p class="sub-note">{i18n.t.about.envDesc}</p>
          </div>
          <button type="button" class="btn btn-sm btn-ghost" onclick={onOpenSettings}>
            <Icon name="sliders" size={13} />
            <span>{i18n.t.about.openSettingsBtn}</span>
          </button>
        </div>

        <dl class="env-list">
          <div class="env-row">
            <dt>{i18n.t.about.envVersionLabel}</dt>
            <dd class="mono">v{installedVersion}</dd>
          </div>
          <div class="env-row">
            <dt>{i18n.t.about.envAutoUpdateLabel}</dt>
            <dd>
              <span class="status-badge {autoUpdateEnabled ? 'ok' : 'muted'}">
                {autoUpdateEnabled
                  ? i18n.t.about.envAutoUpdateOn
                  : i18n.t.about.envAutoUpdateOff}
              </span>
            </dd>
          </div>
          <div class="env-row">
            <dt>{i18n.t.about.envFfmpegLabel}</dt>
            <dd class="mono env-wrap">{ffmpegSummary}</dd>
          </div>
          <div class="env-row">
            <dt>{i18n.t.about.envWhisperLabel}</dt>
            <dd class="mono env-wrap">{whisperSummary}</dd>
          </div>
          <div class="env-row">
            <dt>{i18n.t.about.envAiLabel}</dt>
            <dd class="mono env-wrap">{aiSummary}</dd>
          </div>
          <div class="env-row">
            <dt>{i18n.t.about.envTimezoneLabel}</dt>
            <dd class="mono">{status?.config.timezone ?? 'Asia/Jakarta'}</dd>
          </div>
          <div class="env-row">
            <dt>{i18n.t.about.envPlatformsLabel}</dt>
            <dd class="mono">
              {connectedPlatformsCount} {i18n.t.about.envPlatformsUnit}
            </dd>
          </div>
        </dl>
      </section>
    </div>
  </div>

  {#if toast}
    <FloatingToast
      kind={toast.kind}
      text={toast.text}
      onDismiss={() => (toast = null)}
    />
  {/if}
</div>

<style>
  .about-page {
    display: flex;
    flex-direction: column;
    gap: 18px;
  }

  .page-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 16px;
  }

  .page-title {
    margin: 0;
    font-size: 22px;
    font-weight: 700;
    letter-spacing: -0.02em;
    color: var(--text);
  }

  .page-desc {
    margin: 5px 0 0;
    font-size: 13.5px;
    color: var(--text-secondary);
    max-width: 72ch;
    line-height: 1.5;
  }

  .about-grid {
    display: grid;
    grid-template-columns: minmax(0, 1.08fr) minmax(0, 0.92fr);
    gap: 16px;
    align-items: start;
  }

  .about-col {
    display: flex;
    flex-direction: column;
    gap: 16px;
    min-width: 0;
  }

  .panel {
    background: var(--bg-surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    padding: 20px;
    box-shadow: var(--shadow-card);
    display: flex;
    flex-direction: column;
    gap: 14px;
    min-width: 0;
  }

  .panel-head-row {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
  }

  .section-title {
    margin: 0;
    font-size: 15.5px;
    font-weight: 700;
    color: var(--text);
  }

  .sub-note {
    margin: 4px 0 0;
    font-size: 12.5px;
    color: var(--text-secondary);
    line-height: 1.5;
  }

  .version-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 10px;
    padding: 12px 14px;
    background: var(--bg-inset);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
  }

  .version-meta {
    display: flex;
    align-items: baseline;
    gap: 8px;
  }

  .meta-label {
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  .version-val {
    font-size: 15px;
    font-weight: 700;
    color: var(--text);
  }

  .status-pills {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .checked-time {
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .tag-ok {
    background: var(--emerald-soft);
    color: var(--emerald-text);
    border: 1px solid var(--emerald-border);
  }

  .toggle-card {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 11px 13px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border);
    background: var(--bg-inset);
    cursor: pointer;
    user-select: none;
    transition: border-color 150ms ease;
  }

  .toggle-card:hover {
    border-color: var(--border-strong);
  }

  .toggle-card input[type='checkbox'] {
    width: 16px;
    height: 16px;
    accent-color: var(--accent);
    cursor: pointer;
    flex-shrink: 0;
  }

  .toggle-label {
    font-size: 13px;
    font-weight: 500;
    color: var(--text);
  }

  .progress-wrap {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .progress-head {
    display: flex;
    justify-content: space-between;
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  .progress-track {
    height: 7px;
    border-radius: 999px;
    background: var(--bg-inset);
    border: 1px solid var(--border);
    overflow: hidden;
  }

  .progress-fill {
    height: 100%;
    background: var(--accent);
    transition: width 160ms ease;
  }

  .notes-box {
    padding: 11px 13px;
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    border: 1px solid var(--border);
  }

  .notes-head {
    font-size: 12px;
    font-weight: 600;
    color: var(--text);
    margin-bottom: 4px;
  }

  .notes-body {
    margin: 0;
    font-size: 12.5px;
    color: var(--text-secondary);
    white-space: pre-wrap;
    line-height: 1.5;
  }

  .inline-notice {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 10px 12px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border);
    background: var(--bg-inset);
    color: var(--text-secondary);
    font-size: 12.5px;
    line-height: 1.45;
  }

  .inline-notice :global(svg) {
    flex-shrink: 0;
    margin-top: 2px;
    color: var(--accent);
  }

  .inline-error {
    border-color: var(--danger-border);
    background: var(--danger-soft);
    color: var(--danger);
  }

  .inline-error :global(svg) {
    color: var(--danger);
  }

  .action-row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }

  .identity-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }

  .identity-brand {
    display: flex;
    align-items: center;
    gap: 13px;
    min-width: 0;
  }

  .identity-title-row {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .identity-name {
    margin: 0;
    font-size: 18px;
    font-weight: 700;
    letter-spacing: -0.02em;
    color: var(--text);
  }

  .identity-tagline {
    margin: 3px 0 0;
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  .identity-summary {
    margin: 0;
    font-size: 13px;
    color: var(--text-secondary);
    line-height: 1.6;
  }

  .spec-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
    gap: 10px;
  }

  .spec-item {
    padding: 10px 12px;
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    border: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .spec-label {
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .spec-val {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text);
  }

  .security-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .security-item {
    display: flex;
    align-items: flex-start;
    gap: 11px;
    padding: 11px 13px;
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    border: 1px solid var(--border);
  }

  .sec-icon {
    width: 30px;
    height: 30px;
    border-radius: var(--radius-sm);
    background: var(--emerald-soft);
    color: var(--emerald-text);
    border: 1px solid var(--emerald-border);
    display: grid;
    place-items: center;
    flex-shrink: 0;
    margin-top: 1px;
  }

  .sec-title {
    font-size: 13px;
    font-weight: 600;
    color: var(--text);
  }

  .sec-desc {
    margin: 3px 0 0;
    font-size: 12.2px;
    color: var(--text-secondary);
    line-height: 1.5;
  }

  .env-list {
    margin: 0;
    display: flex;
    flex-direction: column;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    overflow: hidden;
  }

  .env-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 10px 13px;
    background: var(--bg-inset);
    border-bottom: 1px solid var(--border);
  }

  .env-row:last-child {
    border-bottom: none;
  }

  .env-row dt {
    font-size: 12.5px;
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .env-row dd {
    margin: 0;
    font-size: 12.5px;
    color: var(--text);
    text-align: right;
    min-width: 0;
  }

  .env-wrap {
    overflow-wrap: anywhere;
  }

  .status-badge {
    display: inline-flex;
    align-items: center;
    padding: 2px 8px;
    border-radius: 999px;
    font-size: 11.5px;
    font-weight: 600;
  }

  .status-badge.ok {
    background: var(--emerald-soft);
    color: var(--emerald-text);
    border: 1px solid var(--emerald-border);
  }

  .status-badge.muted {
    background: var(--bg-surface);
    border: 1px solid var(--border);
    color: var(--text-secondary);
  }

  @media (max-width: 980px) {
    .about-grid {
      grid-template-columns: minmax(0, 1fr);
    }
  }

  @media (max-width: 640px) {
    .env-row {
      flex-direction: column;
      align-items: flex-start;
      gap: 4px;
    }

    .env-row dd {
      text-align: left;
    }
  }
</style>
