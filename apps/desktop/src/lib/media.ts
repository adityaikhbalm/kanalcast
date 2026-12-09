/**
 * Deterministically stops playback and detaches the media decoder source so
 * WebView2 / Chromium releases hardware video buffers immediately.
 */
export function releaseVideoEl(el: HTMLVideoElement | null): void {
  if (!el) return;
  if (!el.paused) {
    el.pause();
  }
  el.removeAttribute('src');
  el.load();
}

/** Svelte action that guarantees `<video>` decoder teardown on DOM unmount. */
export function releaseOnDestroy(node: HTMLVideoElement) {
  return {
    destroy() {
      releaseVideoEl(node);
    },
  };
}
