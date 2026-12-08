export type ThemeMode = 'dark' | 'light';

const STORAGE_KEY = 'kanalcast.theme';

function readInitialTheme(): ThemeMode {
  if (typeof window === 'undefined') return 'light';
  const saved = window.localStorage.getItem(STORAGE_KEY);
  if (saved === 'light' || saved === 'dark') return saved;
  return 'light';
}

function applyThemeToDom(mode: ThemeMode) {
  if (typeof document === 'undefined') return;
  document.documentElement.dataset.theme = mode;
  document.documentElement.style.colorScheme = mode;
}

class ThemeStore {
  mode = $state<ThemeMode>(readInitialTheme());

  constructor() {
    applyThemeToDom(this.mode);
  }

  set(next: ThemeMode) {
    this.mode = next;
    if (typeof window !== 'undefined') {
      window.localStorage.setItem(STORAGE_KEY, next);
    }
    applyThemeToDom(next);
  }

  toggle() {
    this.set(this.mode === 'dark' ? 'light' : 'dark');
  }
}

export const theme = new ThemeStore();
