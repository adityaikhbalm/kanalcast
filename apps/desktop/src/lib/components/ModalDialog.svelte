<script lang="ts">
  import type { Snippet } from 'svelte';
  import { focusTrap } from '../focusTrap';

  interface Props {
    open: boolean;
    ariaLabel: string;
    maxWidth?: string;
    onClose: () => void;
    children: Snippet;
  }

  let { open, ariaLabel, maxWidth = '640px', onClose, children }: Props = $props();
</script>

<svelte:window
  onkeydown={(e) => {
    if (open && e.key === 'Escape') {
      e.preventDefault();
      onClose();
    }
  }}
/>

{#if open}
  <!-- svelte-ignore a11y_click_events_have_key_events a11y_no_noninteractive_element_interactions -->
  <div
    class="kc-modal-backdrop"
    role="dialog"
    aria-modal="true"
    aria-label={ariaLabel}
    tabindex="-1"
    use:focusTrap={{ active: open, onEscape: onClose, restoreFocus: true }}
    onclick={(e) => {
      if (e.target === e.currentTarget) onClose();
    }}
  >
    <div class="kc-modal-card panel" style:--kc-modal-max-width={maxWidth}>
      {@render children()}
    </div>
  </div>
{/if}

<style>
  .kc-modal-backdrop {
    position: fixed;
    inset: 0;
    z-index: 80;
    background: rgba(12, 16, 26, 0.62);
    backdrop-filter: blur(4px);
    display: grid;
    place-items: center;
    padding: 18px;
    overflow-y: auto;
  }

  .kc-modal-card {
    width: min(var(--kc-modal-max-width, 640px), calc(100vw - 24px));
    max-height: calc(100vh - 36px);
    overflow-y: auto;
    padding: 18px 20px;
    display: flex;
    flex-direction: column;
    gap: 14px;
    box-shadow: var(--shadow-popover);
  }
</style>
