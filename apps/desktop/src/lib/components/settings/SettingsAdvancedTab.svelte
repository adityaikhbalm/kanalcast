<script lang="ts">
  import { onDestroy } from 'svelte';
  import {
    api,
    isTauriRuntime,
    pickBackupFile,
    pickExecutable,
    saveBackupFileDialog,
  } from '../../api';
  import CredentialInputRow from '../CredentialInputRow.svelte';
  import DownloadProgressBox from '../DownloadProgressBox.svelte';
  import Icon from '../Icon.svelte';
  import { i18n, type Locale } from '../../i18n/index.svelte';
  import { isApiKeySecretName } from '../../security';
  import { formatBytes, GH_SECRET_COMMANDS, SECRET_OPTIONS } from '../../settingsConfig';
  import { theme, type ThemeMode } from '../../theme.svelte';
  import type {
    AppConfig,
    FfmpegDownloadProgress,
    StorageBreakdown,
    SystemStatus,
    VisionStatus,
  } from '../../types';

  interface Props {
    status: SystemStatus | null;
    draft: AppConfig;
    inlineSecrets: Record<string, string>;
    savedSecretSet: Set<string>;
    savedSecretHints: Record<string, string>;
    savingSecretKey: string | null;
    discoveringMetaIds: boolean;
    discoveringThreadsId: boolean;
    storageBreakdown: StorageBreakdown | null;
    visionStatus: VisionStatus | null;
    onChangeLanguage: (next: Locale) => Promise<void>;
    onDiscoverMetaIds: () => Promise<void> | void;
    onDiscoverThreadsId: () => Promise<void> | void;
    onInlineSecretChange: (key: string, value: string) => void;
    onSaveSecret: (key: string, value: string) => Promise<boolean> | void;
    onDeleteSecret: (key: string) => Promise<boolean> | void;
    onRevealSavedSecret: (key: string) => Promise<string | null>;
    onResetAfterRestore: () => void;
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
    storageBreakdown = $bindable(),
    visionStatus = $bindable(),
    onChangeLanguage,
    onDiscoverMetaIds,
    onDiscoverThreadsId,
    onInlineSecretChange,
    onSaveSecret,
    onDeleteSecret,
    onRevealSavedSecret,
    onResetAfterRestore,
    onRefresh,
    onToast,
  }: Props = $props();

  let mounted = true;
  let secretKey = $state('YOUTUBE_CLIENT_ID');
  let secretValue = $state('');
  let confirmDeleteSecret = $state(false);
  let queueKeyRevealSeq = $state(0);
  let copiedGh = $state(false);
  let copiedGhTimer: ReturnType<typeof setTimeout> | null = null;
  let installingFfmpeg = $state(false);
  let ffmpegProgress = $state.raw<FfmpegDownloadProgress | null>(null);
  let clearingStorageId = $state<string | null>(null);
  let confirmClearStorageId = $state<string | null>(null);
  let backupPassphrase = $state('');
  let backingUp = $state(false);
  let restoringBackup = $state(false);

  $effect(() => {
    void secretKey;
    secretValue = '';
    confirmDeleteSecret = false;
  });

  onDestroy(() => {
    mounted = false;
    secretValue = '';
    backupPassphrase = '';
    if (copiedGhTimer) clearTimeout(copiedGhTimer);
  });

  function isSecretSaved(key: string): boolean {
    return savedSecretSet.has(key);
  }

  function hasPlatformToken(platform: string): boolean {
    return Boolean(status?.credentials.find((c) => c.platform === platform)?.has_token);
  }

  function countSavedSecrets(keys: string[]): number {
    return keys.filter((k) => savedSecretSet.has(k)).length;
  }

  function generateRandomQueueKey() {
    const bytes = new Uint8Array(32);
    crypto.getRandomValues(bytes);
    const hex = Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
    onInlineSecretChange('KANALCAST_QUEUE_KEY', hex);
    queueKeyRevealSeq += 1;
    onToast({ kind: 'ok', text: i18n.t.settings.queueKeyGeneratedMsg });
  }

  async function browseBinary(field: 'ffmpeg_bin' | 'ffprobe_bin') {
    if (!isTauriRuntime()) {
      onToast({ kind: 'err', text: i18n.t.studio.errPreviewNoTauri });
      return;
    }
    const chosen = await pickExecutable();
    if (chosen) {
      draft[field] = chosen;
    }
  }

  async function handleInstallFfmpeg() {
    if (!isTauriRuntime()) {
      onToast({ kind: 'err', text: i18n.t.studio.errPreviewNoTauri });
      return;
    }
    installingFfmpeg = true;
    ffmpegProgress = {
      stage: i18n.t.settings.ffmpegInstallingBtn,
      percent: 1,
      downloaded_mb: 0,
      total_mb: 114,
    };
    onToast(null);
    try {
      await api.downloadFfmpeg((p) => {
        if (mounted) ffmpegProgress = p;
      });
      await onRefresh();
      const sb = await api.getStorageBreakdown();
      if (mounted) storageBreakdown = sb;
      onToast({ kind: 'ok', text: i18n.t.settings.ffmpegInstallDoneMsg });
    } catch (e) {
      onToast({ kind: 'err', text: String(e) });
    } finally {
      if (mounted) {
        installingFfmpeg = false;
        ffmpegProgress = null;
      }
    }
  }

  async function handleClearStorageCategory(categoryId: string) {
    if (confirmClearStorageId !== categoryId) {
      confirmClearStorageId = categoryId;
      return;
    }
    confirmClearStorageId = null;
    if (!isTauriRuntime()) {
      onToast({ kind: 'err', text: i18n.t.studio.errPreviewNoTauri });
      return;
    }
    clearingStorageId = categoryId;
    onToast(null);
    try {
      const sb = await api.clearStorageCategory(categoryId);
      if (mounted) storageBreakdown = sb;
      if (categoryId === 'vision') {
        const vs = await api.getVisionStatus();
        if (mounted) visionStatus = vs;
      }
      await onRefresh();
      onToast({ kind: 'ok', text: i18n.t.settings.storageClearedMsg });
    } catch (e) {
      onToast({ kind: 'err', text: String(e) });
    } finally {
      if (mounted) clearingStorageId = null;
    }
  }

  async function handleExportBackup() {
    if (!isTauriRuntime()) {
      onToast({ kind: 'err', text: i18n.t.studio.errPreviewNoTauri });
      return;
    }
    const dest = await saveBackupFileDialog();
    if (!dest) return;
    backingUp = true;
    onToast(null);
    try {
      await api.exportWorkspaceBackup(dest, backupPassphrase.trim() || null);
      onToast({ kind: 'ok', text: `${i18n.t.settings.backupExportOk} ${dest}` });
    } catch (e) {
      onToast({ kind: 'err', text: String(e) });
    } finally {
      if (mounted) {
        backingUp = false;
        backupPassphrase = '';
      }
    }
  }

  async function handleImportBackup() {
    if (!isTauriRuntime()) {
      onToast({ kind: 'err', text: i18n.t.studio.errPreviewNoTauri });
      return;
    }
    const src = await pickBackupFile();
    if (!src) return;
    restoringBackup = true;
    onToast(null);
    try {
      await api.importWorkspaceBackup(src, backupPassphrase.trim() || null);
      onResetAfterRestore();
      await onRefresh();
      onToast({ kind: 'ok', text: i18n.t.settings.backupImportOk });
    } catch (e) {
      onToast({ kind: 'err', text: String(e) });
    } finally {
      if (mounted) {
        restoringBackup = false;
        backupPassphrase = '';
      }
    }
  }

  async function copyGhCommands() {
    try {
      await navigator.clipboard.writeText(GH_SECRET_COMMANDS);
      copiedGh = true;
      if (copiedGhTimer) clearTimeout(copiedGhTimer);
      copiedGhTimer = setTimeout(() => {
        copiedGh = false;
        copiedGhTimer = null;
      }, 2200);
    } catch {
      copiedGh = false;
    }
  }

  async function handleSaveVaultSecret() {
    const ok = await onSaveSecret(secretKey, secretValue);
    if (ok) {
      secretValue = '';
      confirmDeleteSecret = false;
    }
  }

  async function handleDeleteVaultSecret() {
    if (!confirmDeleteSecret) {
      confirmDeleteSecret = true;
      return;
    }
    confirmDeleteSecret = false;
    const ok = await onDeleteSecret(secretKey);
    if (ok) {
      secretValue = '';
    }
  }
</script>

<div class="two-col">
  <div class="adv-col">
    <section class="panel">
      <div class="panel-head-row">
        <div>
          <h2 class="section-title">{i18n.t.settings.appearanceHeading}</h2>
          <p class="sub-note">{i18n.t.settings.appearanceDesc}</p>
        </div>
      </div>
      <div class="grid-2">
        <div>
          <label class="field-label" for="ui-lang-select">{i18n.t.settings.uiLangLabel}</label>
          <select
            id="ui-lang-select"
            class="select"
            value={i18n.locale}
            onchange={(e) => void onChangeLanguage(e.currentTarget.value as Locale)}
          >
            <option value="id">Bahasa Indonesia (ID)</option>
            <option value="en">English (EN)</option>
          </select>
        </div>
        <div>
          <label class="field-label" for="ui-theme-select">{i18n.t.settings.uiThemeLabel}</label>
          <select
            id="ui-theme-select"
            class="select"
            value={theme.mode}
            onchange={(e) => theme.set(e.currentTarget.value as ThemeMode)}
          >
            <option value="dark">{i18n.t.settings.themeDarkOpt}</option>
            <option value="light">{i18n.t.settings.themeLightOpt}</option>
          </select>
        </div>
      </div>
    </section>

    <section class="panel">
      <div class="panel-head-row">
        <div>
          <h2 class="section-title">{i18n.t.settings.ffmpegHeading}</h2>
          <p class="sub-note">
            {status?.ffmpeg_version
              ? i18n.t.settings.ffmpegAutoDetectedDesc
              : i18n.t.settings.ffmpegMissingDesc}
          </p>
        </div>
        <span class="tag {status?.ffmpeg_version ? 'tag-accent' : 'tag-amber'}">
          {status?.ffmpeg_version
            ? i18n.t.settings.ffmpegAutoBadge
            : i18n.t.settings.ffmpegMissingBadge}
        </span>
      </div>
      {#if status?.ffmpeg_version}
        <p class="ffmpeg-ver-line mono">{status.ffmpeg_version}</p>
      {/if}
      <div class="ffmpeg-install-bar mt-12">
        <button
          type="button"
          class="btn btn-sm btn-primary"
          disabled={installingFfmpeg}
          onclick={() => void handleInstallFfmpeg()}
        >
          <Icon name="save" size={14} />
          <span>
            {installingFfmpeg
              ? i18n.t.settings.ffmpegInstallingBtn
              : i18n.t.settings.ffmpegInstallBtn}
          </span>
        </button>
        {#if installingFfmpeg && ffmpegProgress}
          <div class="ff-prog-wrap">
            <DownloadProgressBox
              label={ffmpegProgress.stage}
              percent={ffmpegProgress.percent}
              compact={true}
            />
          </div>
        {/if}
      </div>
      <div class="form mt-12">
        <div>
          <label class="field-label" for="cfg-ff">{i18n.t.settings.ffmpegPathLabel}</label>
          <div class="input-with-btn">
            <input id="cfg-ff" class="input mono" bind:value={draft.ffmpeg_bin} />
            <button type="button" class="btn btn-sm" onclick={() => void browseBinary('ffmpeg_bin')}>
              {i18n.t.settings.pickExeBtn}
            </button>
          </div>
        </div>
        <div>
          <label class="field-label" for="cfg-fp">{i18n.t.settings.ffprobePathLabel}</label>
          <div class="input-with-btn">
            <input id="cfg-fp" class="input mono" bind:value={draft.ffprobe_bin} />
            <button type="button" class="btn btn-sm" onclick={() => void browseBinary('ffprobe_bin')}>
              {i18n.t.settings.pickExeBtn}
            </button>
          </div>
        </div>
      </div>
    </section>

    <section class="panel">
      <div class="panel-head-row">
        <div>
          <h2 class="section-title">{i18n.t.settings.platformIdsHeading}</h2>
          <p class="sub-note">{i18n.t.settings.platformIdsDesc}</p>
        </div>
        <div class="inline-row">
          {#if hasPlatformToken('instagram') || hasPlatformToken('facebook')}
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
          {/if}
          {#if hasPlatformToken('threads')}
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
          {/if}
        </div>
      </div>
      <div class="form mt-12">
        <div class="grid-2">
          <div>
            <label class="field-label" for="cfg-ig">{i18n.t.settings.igUserIdLabel}</label>
            <input id="cfg-ig" class="input mono" bind:value={draft.meta_ig_user_id} />
          </div>
          <div>
            <label class="field-label" for="cfg-fb">{i18n.t.settings.fbPageIdLabel}</label>
            <input id="cfg-fb" class="input mono" bind:value={draft.meta_page_id} />
          </div>
        </div>
        <div class="grid-2">
          <div>
            <label class="field-label" for="cfg-th">{i18n.t.settings.threadsUserIdLabel}</label>
            <input id="cfg-th" class="input mono" bind:value={draft.threads_user_id} />
          </div>
          <div>
            <label class="field-label" for="cfg-tt-open">{i18n.t.settings.tiktokOpenIdLabel}</label>
            <input id="cfg-tt-open" class="input mono" bind:value={draft.tiktok_open_id} />
          </div>
        </div>
      </div>
    </section>

    <section class="panel">
      <div class="panel-head-row">
        <div>
          <h2 class="section-title">{i18n.t.settings.storageHeading}</h2>
          <p class="sub-note">{i18n.t.settings.storageDesc}</p>
        </div>
        {#if storageBreakdown}
          <span class="tag tag-neutral mono">
            {i18n.t.settings.storageTotalLabel}: {formatBytes(storageBreakdown.total_bytes)}
          </span>
        {/if}
      </div>

      {#if storageBreakdown}
        <div class="storage-list">
          {#each storageBreakdown.categories as cat (cat.id)}
            <div class="storage-row">
              <div class="storage-meta">
                <strong>{cat.label}</strong>
                <span class="mono storage-size">
                  {formatBytes(cat.bytes)} · {cat.file_count} {i18n.t.settings.storageFilesUnit}
                </span>
              </div>
              {#if cat.clearable}
                <button
                  type="button"
                  class="btn btn-sm {confirmClearStorageId === cat.id ? 'btn-danger' : ''}"
                  disabled={clearingStorageId === cat.id || cat.bytes === 0}
                  onclick={() => void handleClearStorageCategory(cat.id)}
                >
                  {confirmClearStorageId === cat.id
                    ? i18n.t.settings.storageConfirmClearBtn
                    : i18n.t.settings.storageClearBtn}
                </button>
              {:else}
                <span class="tag tag-neutral">{i18n.t.settings.storageProtectedBadge}</span>
              {/if}
            </div>
          {/each}
        </div>
      {/if}
    </section>
  </div>

  <div class="adv-col">
    <section class="panel">
      <h2 class="section-title">{i18n.t.settings.r2Heading}</h2>
      <p class="sub-note">{i18n.t.settings.r2Desc}</p>
      <div class="form mt-12">
        <div class="grid-2 r2-meta-grid">
          <div>
            <label class="field-label" for="cfg-r2acc">{i18n.t.settings.r2AccountLabel}</label>
            <input id="cfg-r2acc" class="input mono" bind:value={draft.r2_account_id} />
          </div>
          <div>
            <label class="field-label" for="cfg-r2b">{i18n.t.settings.r2BucketLabel}</label>
            <input id="cfg-r2b" class="input mono" bind:value={draft.r2_bucket} />
          </div>
        </div>
        <div class="r2-security-note">
          <Icon name="shield" size={14} />
          <span>{i18n.t.settings.r2PrivateModeNote}</span>
        </div>

        <details class="inline-creds">
          <summary class="inline-creds-summary">
            {i18n.t.settings.r2CredsToggle}
            <span class="mono summary-count">
              ({countSavedSecrets(['R2_ACCESS_KEY_ID', 'R2_SECRET_ACCESS_KEY', 'KANALCAST_QUEUE_KEY'])}/3 {i18n.t.settings.credsSavedCountUnit})
            </span>
          </summary>
          <div class="inline-creds-body">
            {#each ['R2_ACCESS_KEY_ID', 'R2_SECRET_ACCESS_KEY', 'KANALCAST_QUEUE_KEY'] as sk}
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
                extraActionLabel={sk === 'KANALCAST_QUEUE_KEY'
                  ? i18n.t.settings.generateQueueKeyBtn
                  : undefined}
                onExtraAction={sk === 'KANALCAST_QUEUE_KEY' ? generateRandomQueueKey : undefined}
                revealSeq={sk === 'KANALCAST_QUEUE_KEY' ? queueKeyRevealSeq : 0}
                onInput={(v) => onInlineSecretChange(sk, v)}
                onSave={() => void onSaveSecret(sk, inlineSecrets[sk] ?? '')}
              />
            {/each}
          </div>
        </details>
      </div>
    </section>

    <section class="panel">
      <h2 class="section-title">{i18n.t.settings.vaultHeading}</h2>
      <p class="sub-note vault-sub">{i18n.t.settings.vaultDesc}</p>

      <div class="form">
        <div>
          <label class="field-label" for="sec-key">{i18n.t.settings.secretNameLabel}</label>
          <select id="sec-key" class="select mono" bind:value={secretKey}>
            {#each SECRET_OPTIONS as k}
              <option value={k}>
                {k}{isSecretSaved(k) ? ` (${i18n.t.settings.keySavedBadge})` : ''}
              </option>
            {/each}
          </select>
        </div>
        <CredentialInputRow
          id="sec-val"
          secretKeyId={secretKey}
          label={i18n.t.settings.secretValueLabel}
          value={secretValue}
          placeholder={i18n.t.settings.secretPlaceholder}
          saved={isSecretSaved(secretKey)}
          savedHint={savedSecretHints[secretKey] ?? null}
          rejectUrl={isApiKeySecretName(secretKey)}
          saving={savingSecretKey === secretKey}
          showInlineSave={true}
          saveVariant="amber"
          onRevealSaved={isApiKeySecretName(secretKey)
            ? () => onRevealSavedSecret(secretKey)
            : undefined}
          onInput={(v) => (secretValue = v)}
          onSave={() => void handleSaveVaultSecret()}
        />
        {#if isSecretSaved(secretKey)}
          <div class="inline-row">
            <button
              type="button"
              class="btn btn-sm {confirmDeleteSecret ? 'btn-danger' : 'btn-ghost'}"
              disabled={savingSecretKey === secretKey}
              onclick={() => void handleDeleteVaultSecret()}
            >
              <Icon name="close" size={13} />
              <span>
                {confirmDeleteSecret
                  ? i18n.t.settings.deleteSecretConfirmBtn
                  : i18n.t.settings.deleteSecretBtn}
              </span>
            </button>
          </div>
        {/if}
      </div>

      <details class="gh-box">
        <summary class="gh-summary">{i18n.t.settings.ghCollapseLabel}</summary>
        <div class="gh-inner">
          <div class="gh-head">
            <h3 class="gh-title">{i18n.t.settings.ghHeading}</h3>
            <button type="button" class="btn btn-sm" onclick={() => void copyGhCommands()}>
              <Icon name={copiedGh ? 'check' : 'copy'} size={13} />
              <span>{copiedGh ? i18n.t.settings.copiedBtn : i18n.t.settings.copyCommandsBtn}</span>
            </button>
          </div>
          <p class="sub-note">{i18n.t.settings.ghDesc}</p>
          <pre class="code mono">{GH_SECRET_COMMANDS}</pre>
        </div>
      </details>
    </section>

    <section class="panel">
      <h2 class="section-title">{i18n.t.settings.alertWebhookHeading}</h2>
      <p class="sub-note">{i18n.t.settings.alertWebhookDesc}</p>
      <div class="form mt-12">
        <div>
          <label class="field-label" for="cfg-webhook">{i18n.t.settings.alertWebhookLabel}</label>
          <input
            id="cfg-webhook"
            class="input mono"
            type="url"
            placeholder={i18n.t.settings.alertWebhookPlaceholder}
            bind:value={draft.alert_webhook_url}
          />
        </div>
      </div>
    </section>

    <section class="panel">
      <h2 class="section-title">{i18n.t.settings.backupHeading}</h2>
      <p class="sub-note">{i18n.t.settings.backupDesc}</p>
      <div class="form mt-12">
        <div>
          <label class="field-label" for="bkp-pass">{i18n.t.settings.backupPassphraseLabel}</label>
          <input
            id="bkp-pass"
            class="input"
            type="password"
            autocomplete="new-password"
            placeholder={i18n.t.settings.backupPassphrasePlaceholder}
            bind:value={backupPassphrase}
          />
        </div>
        <div class="backup-actions">
          <button
            type="button"
            class="btn btn-sm btn-primary"
            disabled={backingUp || restoringBackup}
            onclick={() => void handleExportBackup()}
          >
            <Icon name="save" size={14} />
            <span>{i18n.t.settings.backupExportBtn}</span>
          </button>
          <button
            type="button"
            class="btn btn-sm"
            disabled={backingUp || restoringBackup}
            onclick={() => void handleImportBackup()}
          >
            <Icon name="folder" size={14} />
            <span>{i18n.t.settings.backupImportBtn}</span>
          </button>
        </div>
      </div>
    </section>
  </div>
</div>

<style>
  .two-col {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 16px;
    align-items: start;
  }

  .adv-col {
    display: flex;
    flex-direction: column;
    gap: 14px;
    min-width: 0;
  }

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

  .mt-12 {
    margin-top: 12px;
  }

  .vault-sub {
    margin-bottom: 14px;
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

  .form {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .gh-box {
    margin-top: 18px;
    padding-top: 14px;
    border-top: 1px solid var(--border);
  }

  .gh-summary {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .gh-inner {
    margin-top: 12px;
  }

  .gh-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }

  .gh-title {
    margin: 0;
    font-size: 14px;
    font-weight: 700;
  }

  .code {
    margin: 10px 0 0 0;
    padding: 12px 14px;
    background: var(--bg-inset);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    font-size: 11.5px;
    line-height: 1.65;
    color: var(--accent);
    overflow-x: auto;
  }

  .r2-meta-grid {
    align-items: end;
  }

  .r2-security-note {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 10px 12px;
    border-radius: var(--radius-md);
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--text);
    font-size: 12px;
    line-height: 1.5;
  }

  .r2-security-note :global(svg) {
    color: var(--accent);
    flex-shrink: 0;
    margin-top: 2px;
  }

  .ffmpeg-ver-line {
    margin: 6px 0 0 0;
    font-size: 11.5px;
    color: var(--text-muted);
    word-break: break-word;
  }

  .ffmpeg-install-bar {
    display: flex;
    flex-direction: column;
    gap: 8px;
    align-items: flex-start;
  }

  .ff-prog-wrap {
    width: 100%;
  }

  .storage-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .storage-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 9px 11px;
    border-radius: var(--radius-sm);
    background: var(--bg-surface);
    border: 1px solid var(--border);
  }

  .storage-meta {
    display: flex;
    flex-direction: column;
    gap: 2px;
    font-size: 12.5px;
  }

  .storage-size {
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .backup-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  @media (max-width: 1120px) {
    .two-col {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
