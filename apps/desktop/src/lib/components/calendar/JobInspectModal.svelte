<script lang="ts">
  import { api, isTauriRuntime } from '../../api';
  import { jobDisplayTitle } from '../../calendarModel';
  import { i18n } from '../../i18n/index.svelte';
  import type { JobAttemptRecord, PublishErrorCategory, ScheduledJob } from '../../types';
  import Icon from '../Icon.svelte';
  import ModalDialog from '../ModalDialog.svelte';

  interface Props {
    job: ScheduledJob | null;
    onClose: () => void;
    onUpdated: (updated: ScheduledJob) => void;
    onRefresh: () => Promise<void>;
    onToast: (toast: { kind: 'ok' | 'err'; text: string }) => void;
    onOpenSettings?: (subTab: 'accounts' | 'advanced') => void;
  }

  let { job, onClose, onUpdated, onRefresh, onToast, onOpenSettings }: Props = $props();

  let attempts = $state.raw<JobAttemptRecord[]>([]);
  let loadingAttempts = $state(false);
  let resolveUrlInput = $state('');
  let resolving = $state(false);
  let loadSeq = 0;
  let resolveSeq = 0;

  $effect(() => {
    const current = job;
    resolving = false;
    if (!current) {
      attempts = [];
      loadingAttempts = false;
      resolveUrlInput = '';
      return;
    }
    const seq = ++loadSeq;
    const jobId = current.id;
    resolveUrlInput = current.release_url ?? '';
    attempts = [];
    if (!isTauriRuntime()) return;
    loadingAttempts = true;
    void api
      .listJobAttempts(jobId)
      .then((list) => {
        if (seq === loadSeq && job?.id === jobId) {
          attempts = list;
        }
      })
      .catch((err) => {
        if (seq === loadSeq) {
          onToast({ kind: 'err', text: String(err) });
        }
      })
      .finally(() => {
        if (seq === loadSeq) {
          loadingAttempts = false;
        }
      });
  });

  function platformLabel(target: ScheduledJob): string {
    if (target.payload.kind === 'youtube' && target.payload.is_short) {
      return i18n.t.platforms.youtube_shorts;
    }
    return i18n.platformName(target.platform);
  }

  function remediationHint(cat: PublishErrorCategory | null | undefined): string {
    const hints = i18n.t.calendar.remediationHints;
    if (cat && cat in hints) {
      return hints[cat as keyof typeof hints];
    }
    return hints.fallback;
  }

  async function handleResolveNeedsReview(markPublished: boolean) {
    const target = job;
    if (!target) return;
    if (!isTauriRuntime()) {
      onToast({ kind: 'err', text: i18n.t.studio.errPreviewNoTauri });
      return;
    }
    const targetId = target.id;
    const seq = ++resolveSeq;
    resolving = true;
    try {
      const updated = await api.resolveNeedsReviewJob(
        targetId,
        markPublished,
        markPublished ? resolveUrlInput.trim() || null : null,
      );
      if (seq === resolveSeq && job?.id === targetId) {
        onUpdated(updated);
      }
      await onRefresh();
      onToast({
        kind: 'ok',
        text: markPublished
          ? i18n.t.calendar.resolvedPublishedMsg
          : i18n.t.calendar.resolvedUnlockedMsg,
      });
    } catch (err) {
      onToast({ kind: 'err', text: String(err) });
    } finally {
      if (seq === resolveSeq) {
        resolving = false;
      }
    }
  }

  async function handleDismissNeedsReview() {
    const target = job;
    if (!target || target.status !== 'needs_review') return;
    if (!isTauriRuntime()) {
      onToast({ kind: 'err', text: i18n.t.studio.errPreviewNoTauri });
      return;
    }
    const targetId = target.id;
    const seq = ++resolveSeq;
    resolving = true;
    try {
      const cancelled = await api.cancelJob(targetId);
      if (seq === resolveSeq && job?.id === targetId) {
        onUpdated(cancelled);
      }
      await onRefresh();
      onToast({ kind: 'ok', text: i18n.t.calendar.cancelSuccess });
    } catch (err) {
      onToast({ kind: 'err', text: String(err) });
    } finally {
      if (seq === resolveSeq) {
        resolving = false;
      }
    }
  }
</script>

<ModalDialog
  open={job !== null}
  ariaLabel={i18n.t.calendar.inspectModalTitle}
  maxWidth="640px"
  {onClose}
>
  {#if job}
    <div class="inspect-head">
      <div>
        <h3 class="section-title">{i18n.t.calendar.inspectModalTitle}</h3>
        <p class="inspect-sub">
          {platformLabel(job)} · {jobDisplayTitle(job)}
        </p>
      </div>
      <button
        type="button"
        class="btn btn-sm btn-ghost"
        onclick={onClose}
        aria-label={i18n.t.chrome.closeBtn}
      >
        <Icon name="close" size={15} />
      </button>
    </div>

    {#if job.status === 'needs_review'}
      <div class="banner banner-amber">
        <div>
          <strong>{i18n.t.calendar.statusLabels.needs_review}</strong>
          <p class="inspect-note">{i18n.t.calendar.needsReviewBanner}</p>
          <div class="resolve-form">
            <input
              class="input mono"
              bind:value={resolveUrlInput}
              placeholder={i18n.t.calendar.releaseUrlOptionalPlaceholder}
            />
            <div class="resolve-btns">
              <button
                type="button"
                class="btn btn-sm btn-primary"
                disabled={resolving}
                onclick={() => void handleResolveNeedsReview(true)}
              >
                {i18n.t.calendar.markPublishedBtn}
              </button>
              <button
                type="button"
                class="btn btn-sm btn-amber"
                disabled={resolving}
                onclick={() => void handleResolveNeedsReview(false)}
              >
                {i18n.t.calendar.unlockRetryBtn}
              </button>
              <button
                type="button"
                class="btn btn-sm btn-ghost"
                disabled={resolving}
                onclick={() => void handleDismissNeedsReview()}
              >
                {i18n.t.calendar.cancelBtn}
              </button>
            </div>
          </div>
        </div>
      </div>
    {/if}

    {#if job.error_category || job.error_message}
      <div class="remediation-box">
        <div class="remediation-head">
          <strong>{i18n.t.calendar.remediationLabel}</strong>
          {#if job.error_category}
            <span class="tag tag-danger mono">{job.error_category}</span>
          {/if}
        </div>
        <p class="inspect-note">{remediationHint(job.error_category)}</p>
        {#if job.error_category === 'auth_expired' && onOpenSettings}
          <button
            type="button"
            class="btn btn-sm btn-primary"
            onclick={() => {
              onClose();
              onOpenSettings?.('accounts');
            }}
          >
            {i18n.t.calendar.openAccountsSettingsBtn}
          </button>
        {/if}
      </div>
    {/if}

    <div class="attempts-section">
      <h4 class="attempts-title">{i18n.t.calendar.attemptsHeading}</h4>
      {#if loadingAttempts}
        <p class="inspect-note">...</p>
      {:else if attempts.length === 0}
        <p class="inspect-note">{i18n.t.calendar.attemptsEmpty}</p>
      {:else}
        <div class="attempts-list">
          {#each attempts as att (att.id)}
            <div class="attempt-row">
              <div class="attempt-top mono">
                <span>#{att.attempt_no} · {i18n.formatDateTime(att.attempted_at)}</span>
                <span
                  class="tag {att.outcome === 'ok'
                    ? 'tag-emerald'
                    : att.outcome === 'needs_review'
                      ? 'tag-amber'
                      : 'tag-danger'}"
                >
                  {att.outcome}{att.http_status ? ` (${att.http_status})` : ''}
                </span>
              </div>
              <p class="attempt-msg">{att.message}</p>
            </div>
          {/each}
        </div>
      {/if}
    </div>
  {/if}
</ModalDialog>

<style>
  .inspect-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
  }

  .inspect-sub {
    margin: 4px 0 0 0;
    font-size: 12.5px;
    color: var(--text-muted);
  }

  .inspect-note {
    margin: 5px 0 0 0;
    font-size: 12.5px;
    color: var(--text-secondary);
    line-height: 1.45;
  }

  .resolve-form {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin-top: 10px;
  }

  .resolve-btns {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .remediation-box {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 8px;
    padding: 11px 12px;
    border-radius: var(--radius-md);
    background: var(--bg-surface);
    border: 1px solid var(--border);
  }

  .remediation-head {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 13px;
  }

  .attempts-section {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .attempts-title {
    margin: 0;
    font-size: 13px;
    font-weight: 700;
  }

  .attempts-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .attempt-row {
    padding: 9px 11px;
    border-radius: var(--radius-sm);
    background: var(--bg-inset);
    border: 1px solid var(--border);
  }

  .attempt-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .attempt-msg {
    margin: 5px 0 0 0;
    font-size: 12px;
    color: var(--text-secondary);
    word-break: break-word;
  }
</style>
