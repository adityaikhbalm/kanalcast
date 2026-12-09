import { relaunch } from '@tauri-apps/plugin-process';
import { check, type DownloadEvent, type Update } from '@tauri-apps/plugin-updater';
import { isTauriRuntime } from './api';

export interface AppUpdateState {
  checking: boolean;
  downloading: boolean;
  downloadPercent: number;
  availableVersion: string | null;
  releaseNotes: string | null;
  upToDate: boolean;
  lastCheckedAt: string | null;
  previewNotice: boolean;
  error: string | null;
  dismissed: boolean;
}

export function createInitialUpdateState(): AppUpdateState {
  return {
    checking: false,
    downloading: false,
    downloadPercent: 0,
    availableVersion: null,
    releaseNotes: null,
    upToDate: false,
    lastCheckedAt: null,
    previewNotice: false,
    error: null,
    dismissed: false,
  };
}

let cachedUpdate: Update | null = null;

async function replaceCachedUpdate(next: Update | null): Promise<void> {
  const prev = cachedUpdate;
  cachedUpdate = next;
  if (prev && prev !== next) {
    try {
      await prev.close();
    } catch {
      // Ignore already-closed Tauri ResourceTable entries.
    }
  }
}

/**
 * Checks GitHub Releases (`latest.json`) for a cryptographically signed Ed25519 update.
 * Safe no-op in browser preview mode.
 */
export async function checkSignedAppUpdate(): Promise<{
  available: boolean;
  version: string | null;
  notes: string | null;
}> {
  if (!isTauriRuntime()) {
    return { available: false, version: null, notes: null };
  }
  const update = await check();
  if (update) {
    await replaceCachedUpdate(update);
    return {
      available: true,
      version: update.version,
      notes: update.body ?? null,
    };
  }
  await replaceCachedUpdate(null);
  return { available: false, version: null, notes: null };
}

/**
 * Downloads, cryptographically verifies (Ed25519), installs, and relaunches the app.
 */
export async function downloadAndInstallSignedUpdate(
  onProgress: (percent: number) => void,
): Promise<void> {
  if (!isTauriRuntime()) {
    throw new Error('Auto-update is only available inside the KanalCast desktop app.');
  }
  let target = cachedUpdate;
  if (!target) {
    target = await check();
    await replaceCachedUpdate(target);
  }
  if (!target) {
    throw new Error('No pending update available to install.');
  }

  let downloaded = 0;
  let contentLength = 0;

  await target.downloadAndInstall((event: DownloadEvent) => {
    if (event.event === 'Started') {
      contentLength = event.data.contentLength ?? 0;
      downloaded = 0;
      onProgress(0);
    } else if (event.event === 'Progress') {
      downloaded += event.data.chunkLength;
      if (contentLength > 0) {
        onProgress(Math.min(100, Math.round((downloaded / contentLength) * 100)));
      }
    } else if (event.event === 'Finished') {
      onProgress(100);
    }
  });

  cachedUpdate = null;
  await relaunch();
}
