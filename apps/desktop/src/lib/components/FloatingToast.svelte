<script lang="ts">
  import { i18n } from '../i18n/index.svelte';
  import Icon, { type IconName } from './Icon.svelte';

  interface Props {
    kind: 'ok' | 'err';
    text: string;
    aboveStickyBar?: boolean;
    actionLabel?: string;
    actionIcon?: IconName;
    onAction?: () => void;
    onDismiss: () => void;
  }

  let {
    kind,
    text,
    aboveStickyBar = false,
    actionLabel,
    actionIcon,
    onAction,
    onDismiss,
  }: Props = $props();

  $effect(() => {
    void text;
    if (kind !== 'ok') return;
    const timer = setTimeout(() => {
      onDismiss();
    }, 5200);
    return () => clearTimeout(timer);
  });
</script>

<div
  class="floating-toast banner {kind === 'ok' ? 'banner-accent' : 'banner-danger'} {aboveStickyBar
    ? 'lifted'
    : ''}"
  role={kind === 'err' ? 'alert' : 'status'}
  aria-live="polite"
>
  <div class="toast-body">
    <span>{text}</span>
    {#if actionLabel && onAction}
      <button type="button" class="btn btn-sm" onclick={onAction}>
        {#if actionIcon}
          <Icon name={actionIcon} size={13} />
        {/if}
        <span>{actionLabel}</span>
      </button>
    {/if}
  </div>
  <button type="button" class="btn btn-sm btn-ghost" onclick={onDismiss}>
    <Icon name="close" size={14} />
    <span class="sr-only">{i18n.t.chrome.dismissNotice}</span>
  </button>
</div>

<style>
  .floating-toast {
    position: fixed;
    right: 24px;
    bottom: 24px;
    z-index: 65;
    max-width: min(480px, calc(100vw - 32px));
    background: var(--bg-surface);
    box-shadow: var(--shadow-popover);
    transition: transform 160ms ease;
    will-change: transform;
  }

  .floating-toast.lifted {
    transform: translateY(-94px);
  }

  .toast-body {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }

  @media (max-width: 720px) {
    .floating-toast {
      right: 12px;
      left: 12px;
      bottom: 12px;
      max-width: none;
    }

    .floating-toast.lifted {
      transform: translateY(-124px);
    }
  }
</style>
