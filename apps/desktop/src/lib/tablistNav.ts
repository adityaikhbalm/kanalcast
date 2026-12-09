/**
 * Pure WAI-ARIA roving-tabindex keyboard handler for horizontal `role="tablist"` widgets.
 * Supports ArrowRight, ArrowLeft, Home, and End with wrap-around navigation.
 */
export function computeNextTabIndex(
  key: string,
  currentIndex: number,
  count: number,
): number | null {
  if (count <= 0) return null;
  if (key === 'ArrowRight') {
    return (currentIndex + 1) % count;
  }
  if (key === 'ArrowLeft') {
    return (currentIndex - 1 + count) % count;
  }
  if (key === 'Home') {
    return 0;
  }
  if (key === 'End') {
    return count - 1;
  }
  return null;
}

export function handleTablistKeydown<T extends string>(
  event: KeyboardEvent,
  items: readonly T[],
  current: T,
  onSelect: (next: T) => void,
): void {
  const idx = items.indexOf(current);
  if (idx < 0) return;
  const nextIdx = computeNextTabIndex(event.key, idx, items.length);
  if (nextIdx === null || nextIdx === idx) return;
  event.preventDefault();
  event.stopPropagation();
  const next = items[nextIdx];
  onSelect(next);
  const currentTarget = event.currentTarget as HTMLElement | null;
  const tablist = currentTarget?.closest('[role="tablist"]') ?? currentTarget;
  if (tablist) {
    const tabs = tablist.querySelectorAll<HTMLElement>('[role="tab"]');
    tabs[nextIdx]?.focus();
  }
}
