const FOCUSABLE_SELECTOR =
  'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

export function getFocusableElements(container: HTMLElement): HTMLElement[] {
  return Array.from(container.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR)).filter(
    (el) => el.offsetParent !== null || el === document.activeElement,
  );
}

export function handleFocusTrapKeydown(
  e: KeyboardEvent,
  container: HTMLElement | null,
  onEscape?: () => void,
): void {
  if (e.key === 'Escape') {
    if (onEscape) {
      e.preventDefault();
      e.stopPropagation();
      onEscape();
    }
    return;
  }
  if (e.key !== 'Tab' || !container) return;
  const focusables = getFocusableElements(container);
  if (focusables.length === 0) return;
  const first = focusables[0];
  const last = focusables[focusables.length - 1];
  const active = document.activeElement;
  if (e.shiftKey && (active === first || !container.contains(active))) {
    e.preventDefault();
    last.focus();
  } else if (!e.shiftKey && (active === last || !container.contains(active))) {
    e.preventDefault();
    first.focus();
  }
}

export interface FocusTrapOptions {
  active?: boolean;
  onEscape?: () => void;
  restoreFocus?: boolean;
  initialFocus?: HTMLElement | null;
}

/**
 * Svelte action for dialogs, modals, and popovers: traps Tab navigation inside `node`,
 * handles Escape, and restores focus to the triggering element when deactivated or destroyed.
 */
export function focusTrap(node: HTMLElement, opts: FocusTrapOptions = {}) {
  let current = { active: true, restoreFocus: true, ...opts };
  let previouslyFocused: HTMLElement | null = null;
  let listenerAttached = false;

  const onKeydown = (e: KeyboardEvent) => {
    if (!current.active) return;
    handleFocusTrapKeydown(e, node, current.onEscape);
  };

  function activate() {
    if (!listenerAttached) {
      previouslyFocused = document.activeElement as HTMLElement | null;
      node.addEventListener('keydown', onKeydown);
      listenerAttached = true;
      queueMicrotask(() => {
        if (!current.active) return;
        if (current.initialFocus && node.contains(current.initialFocus)) {
          current.initialFocus.focus();
          return;
        }
        const first = getFocusableElements(node)[0];
        if (first) {
          first.focus();
        } else {
          node.focus();
        }
      });
    }
  }

  function deactivate() {
    if (listenerAttached) {
      node.removeEventListener('keydown', onKeydown);
      listenerAttached = false;
      if (current.restoreFocus && previouslyFocused) {
        const target = previouslyFocused;
        previouslyFocused = null;
        if (target.isConnected) {
          target.focus();
        }
      } else {
        previouslyFocused = null;
      }
    }
  }

  if (current.active) {
    activate();
  }

  return {
    update(next: FocusTrapOptions = {}) {
      const wasActive = current.active;
      current = { active: true, restoreFocus: true, ...next };
      if (!wasActive && current.active) {
        activate();
      } else if (wasActive && !current.active) {
        deactivate();
      }
    },
    destroy() {
      deactivate();
    },
  };
}
