import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { open as openDialog, save as saveDialog } from '@tauri-apps/plugin-dialog';
import { openUrl } from '@tauri-apps/plugin-opener';
import { sanitizeProjectFileBaseName } from './studioWorkspace';
import { validateExternalHttpsUrl } from './security';
import type {
  AlgorithmReport,
  AnalyticsSyncSummary,
  AppConfig,
  AudioPeak,
  AutoQcReport,
  ChapterMarker,
  ClipPreset,
  ClipResult,
  ContentTemplate,
  EncoderCapabilities,
  ExcludedMontageHint,
  ExcludedRange,
  FaceTrackResult,
  FfmpegDownloadProgress,
  JobAttemptRecord,
  MetaDiscoveryResponse,
  OAuthCompleteResult,
  OAuthManualStart,
  Platform,
  PlatformCredentialStatus,
  PreflightReport,
  ProjectImport,
  QueueRunSummary,
  RenderProgressEvent,
  ScheduledJob,
  ScheduleRequest,
  SeoPackage,
  StorageBreakdown,
  SystemStatus,
  LocalSrtLookup,
  MontagePlan,
  TitleScore,
  TranscriptResult,
  TrendRadarReport,
  VisionDownloadProgress,
  VisionStatus,
  WhisperDownloadProgress,
  WhisperStatus,
} from './types';

export const APP_VERSION = '0.4.0';

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

export function mediaUrlFromPath(localPath: string | null): string | null {
  if (!localPath) return null;
  if (isTauriRuntime()) {
    return convertFileSrc(localPath);
  }
  return null;
}

export async function pickPath(directory: boolean): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const selected = await openDialog({
    directory,
    multiple: false,
    filters: directory
      ? undefined
      : [{ name: 'Video / Subtitle', extensions: ['mp4', 'mov', 'mkv', 'srt', 'jpg', 'png'] }],
  });
  return typeof selected === 'string' ? selected : null;
}

export async function pickImage(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const selected = await openDialog({
    directory: false,
    multiple: false,
    filters: [{ name: 'Image Thumbnail', extensions: ['jpg', 'jpeg', 'png', 'webp'] }],
  });
  return typeof selected === 'string' ? selected : null;
}

export async function pickTextFile(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const selected = await openDialog({
    directory: false,
    multiple: false,
    filters: [{ name: 'Script / Subtitle', extensions: ['txt', 'srt', 'md'] }],
  });
  return typeof selected === 'string' ? selected : null;
}

export async function pickSrtFile(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const selected = await openDialog({
    directory: false,
    multiple: false,
    filters: [{ name: 'Subtitle (.srt / .vtt)', extensions: ['srt', 'vtt'] }],
  });
  return typeof selected === 'string' ? selected : null;
}

export async function pickAudioFile(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const selected = await openDialog({
    directory: false,
    multiple: false,
    filters: [{ name: 'Background Music', extensions: ['mp3', 'wav', 'm4a', 'aac', 'ogg', 'flac'] }],
  });
  return typeof selected === 'string' ? selected : null;
}

export async function pickExecutable(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const selected = await openDialog({
    directory: false,
    multiple: false,
    filters: [{ name: 'Executable Binary', extensions: ['exe', 'bin', ''] }],
  });
  return typeof selected === 'string' ? selected : null;
}

export async function pickProjectFile(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const selected = await openDialog({
    directory: false,
    multiple: false,
    filters: [{ name: 'KanalCast Project', extensions: ['kanalcast'] }],
  });
  return typeof selected === 'string' ? selected : null;
}

export async function saveProjectFileDialog(defaultName: string): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const base = sanitizeProjectFileBaseName(defaultName);
  const selected = await saveDialog({
    defaultPath: `${base}.kanalcast`,
    filters: [{ name: 'KanalCast Project', extensions: ['kanalcast'] }],
  });
  return typeof selected === 'string' ? selected : null;
}

export async function saveLogExportDialog(format: 'json' | 'csv'): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const stamp = new Date().toISOString().slice(0, 10);
  const selected = await saveDialog({
    defaultPath: `kanalcast-publishing-logs-${stamp}.${format}`,
    filters: [{ name: format.toUpperCase(), extensions: [format] }],
  });
  return typeof selected === 'string' ? selected : null;
}

export async function saveBackupFileDialog(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const stamp = new Date().toISOString().slice(0, 10);
  const selected = await saveDialog({
    defaultPath: `kanalcast-workspace-backup-${stamp}.zip`,
    filters: [{ name: 'KanalCast Backup', extensions: ['zip', 'kcbkp'] }],
  });
  return typeof selected === 'string' ? selected : null;
}

export async function pickBackupFile(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const selected = await openDialog({
    directory: false,
    multiple: false,
    filters: [{ name: 'KanalCast Backup', extensions: ['zip', 'kcbkp'] }],
  });
  return typeof selected === 'string' ? selected : null;
}

export function srtToPlainText(raw: string): string {
  const lines: string[] = [];
  for (const line of raw.split(/\r?\n/)) {
    const t = line.trim();
    if (!t) continue;
    if (/^\d+$/.test(t)) continue;
    if (t.includes('-->')) continue;
    lines.push(t);
  }
  return lines.join(' ');
}

export async function onWhisperDownloadProgress(
  handler: (progress: WhisperDownloadProgress) => void,
): Promise<() => void> {
  if (!isTauriRuntime()) return () => {};
  return listen<WhisperDownloadProgress>('whisper-download-progress', (ev) => {
    handler(ev.payload);
  });
}

export async function onVisionDownloadProgress(
  handler: (progress: VisionDownloadProgress) => void,
): Promise<() => void> {
  if (!isTauriRuntime()) return () => {};
  return listen<VisionDownloadProgress>('vision-download-progress', (ev) => {
    handler(ev.payload);
  });
}

export async function onClipRenderProgress(
  handler: (progress: RenderProgressEvent) => void,
): Promise<() => void> {
  if (!isTauriRuntime()) return () => {};
  return listen<RenderProgressEvent>('clip-render-progress', (ev) => {
    handler(ev.payload);
  });
}

export async function onFfmpegDownloadProgress(
  handler: (progress: FfmpegDownloadProgress) => void,
): Promise<() => void> {
  if (!isTauriRuntime()) return () => {};
  return listen<FfmpegDownloadProgress>('ffmpeg-download-progress', (ev) => {
    handler(ev.payload);
  });
}

export async function openExternalUrl(url: string): Promise<void> {
  if (!url) return;
  const safeHref = validateExternalHttpsUrl(url);
  if (isTauriRuntime()) {
    await openUrl(safeHref);
    return;
  }
  window.open(safeHref, '_blank', 'noopener,noreferrer');
}

export const api = {
  allowMediaPreview: (path: string) => invoke<void>('allow_media_preview_cmd', { path }),
  getSystemStatus: () => invoke<SystemStatus>('get_system_status'),
  saveConfig: (config: AppConfig) => invoke<AppConfig>('save_app_config', { config }),
  saveSecret: (key: string, value: string) =>
    invoke<PlatformCredentialStatus[]>('save_secret_cmd', { key, value }),
  revealSecret: (key: string) => invoke<string | null>('reveal_secret_cmd', { key }),
  oauthLoginLocalhost: (provider: 'youtube' | 'meta') =>
    invoke<OAuthCompleteResult>('oauth_login_localhost_cmd', { provider }),
  oauthCancelLocalhost: () => invoke<void>('oauth_cancel_localhost_cmd'),
  oauthStartManual: (provider: 'meta' | 'threads' | 'tiktok', redirectUri: string) =>
    invoke<OAuthManualStart>('oauth_start_manual_cmd', { provider, redirectUri }),
  oauthCancelManual: () => invoke<void>('oauth_cancel_manual_cmd'),
  oauthCompleteManual: (
    provider: 'meta' | 'threads' | 'tiktok',
    redirectUri: string,
    codeOrUrl: string,
    verifier: string | null,
  ) =>
    invoke<OAuthCompleteResult>('oauth_complete_manual_cmd', {
      provider,
      redirectUri,
      codeOrUrl,
      verifier,
    }),
  discoverMetaIds: () => invoke<MetaDiscoveryResponse>('discover_meta_ids_cmd'),
  oauthRefreshThreads: () => invoke<OAuthCompleteResult>('oauth_refresh_threads_cmd'),
  testLlm: () => invoke<string>('test_llm_cmd'),
  fetchLlmModels: (provider: string, baseUrl: string | null, useWhisperKey = false) =>
    invoke<string[]>('fetch_llm_models_cmd', {
      provider,
      baseUrl,
      useWhisperKey,
    }),
  getWhisperStatus: () => invoke<WhisperStatus>('get_whisper_status_cmd'),
  downloadWhisperOffline: (modelId: string) =>
    invoke<WhisperStatus>('download_whisper_offline_cmd', { modelId }),
  deleteWhisperModel: (modelId: string) =>
    invoke<WhisperStatus>('delete_whisper_model_cmd', { modelId }),
  readTextFile: (path: string) => invoke<string>('read_text_file_cmd', { path }),
  transcribeVideoSrt: (videoPath: string) =>
    invoke<string>('transcribe_video_srt_cmd', { videoPath }),
  transcribeVideoDetailed: (videoPath: string, saveSrtPath?: string | null) =>
    invoke<TranscriptResult>('transcribe_video_detailed_cmd', {
      videoPath,
      saveSrtPath: saveSrtPath ?? null,
    }),
  detectEncoders: () => invoke<EncoderCapabilities>('detect_encoders_cmd'),
  detectAudioPeaks: (videoPath: string) =>
    invoke<AudioPeak[]>('detect_audio_peaks_cmd', { videoPath }),
  revealInFolder: (path: string) => invoke<void>('reveal_in_folder_cmd', { path }),
  captureThumbnail: (videoPath: string, outputPath: string, timestampSec: number) =>
    invoke<string>('capture_thumbnail_cmd', { videoPath, outputPath, timestampSec }),
  importProject: (path: string) => invoke<ProjectImport>('import_project_cmd', { path }),
  listProjects: () => invoke<ProjectImport[]>('list_projects_cmd'),
  deleteProject: (projectId: string) => invoke<void>('delete_project_cmd', { projectId }),
  saveStudioWorkspace: (projectId: string, stateJson: string) =>
    invoke<void>('save_studio_workspace_cmd', { projectId, stateJson }),
  loadStudioWorkspace: (projectId?: string | null) =>
    invoke<string | null>('load_studio_workspace_cmd', { projectId: projectId ?? null }),
  saveProjectFile: (outputPath: string, stateJson: string) =>
    invoke<string>('save_project_file_cmd', { outputPath, stateJson }),
  loadProjectFile: (inputPath: string) =>
    invoke<string>('load_project_file_cmd', { inputPath }),
  detectChapters: (project: ProjectImport, srtContent: string) =>
    invoke<ChapterMarker[]>('detect_chapters_cmd', { project, srtContent }),
  generateSeo: (project: ProjectImport) => invoke<SeoPackage>('generate_seo_cmd', { project }),
  enhanceSeoAi: (project: ProjectImport, base: SeoPackage) =>
    invoke<SeoPackage>('enhance_seo_ai_cmd', { project, base }),
  detectAiViralClips: (
    project: ProjectImport,
    srtContent: string,
    srtPath?: string | null,
    excludedRanges?: ExcludedRange[],
  ) =>
    invoke<ClipPreset[]>('detect_ai_viral_clips_cmd', {
      project,
      srtContent,
      srtPath: srtPath ?? null,
      excludedRanges: excludedRanges?.length ? excludedRanges : null,
    }),
  detectAiMontages: (
    project: ProjectImport,
    srtContent: string,
    srtPath?: string | null,
    excludedMontages?: ExcludedMontageHint[],
  ) =>
    invoke<MontagePlan[]>('detect_ai_montages_cmd', {
      project,
      srtContent,
      srtPath: srtPath ?? null,
      excludedMontages: excludedMontages?.length ? excludedMontages : null,
    }),
  analyzeFaceTrack: (
    videoPath: string,
    startSec: number,
    endSec: number,
    subjectMode?: string | null,
    modelTier?: string | null,
  ) =>
    invoke<FaceTrackResult>('analyze_face_track_cmd', {
      videoPath,
      startSec,
      endSec,
      subjectMode,
      modelTier,
    }),
  getVisionStatus: () => invoke<VisionStatus>('get_vision_status_cmd'),
  downloadVisionPack: (subjectMode?: string | null, modelTier?: string | null) =>
    invoke<VisionStatus>('download_vision_pack_cmd', { subjectMode, modelTier }),
  deleteVisionModel: (modelId: string) =>
    invoke<VisionStatus>('delete_vision_model_cmd', { modelId }),
  readLocalSrtIfExists: (rootDir: string, videoPath?: string | null) =>
    invoke<LocalSrtLookup | null>('read_local_srt_if_exists_cmd', { rootDir, videoPath }),
  lintTitle: (title: string) => invoke<TitleScore>('lint_title_cmd', { title }),
  writeSrt: (outputPath: string, srtContent: string) =>
    invoke<string>('write_srt_file_cmd', { outputPath, srtContent }),
  renderClip: (
    inputPath: string,
    outputPath: string,
    preset: ClipPreset,
    srtPath: string | null,
  ) =>
    invoke<ClipResult>('render_vertical_clip_cmd', {
      inputPath,
      outputPath,
      preset,
      srtPath,
    }),
  cancelRender: () => invoke<void>('cancel_render_cmd'),
  validateVideo: (videoPath: string, platform: Platform, isShort = false) =>
    invoke<string[]>('validate_video_cmd', { videoPath, platform, isShort }),
  scheduleJob: (request: ScheduleRequest) => invoke<ScheduledJob>('schedule_job_cmd', { request }),
  listJobs: () => invoke<ScheduledJob[]>('list_jobs_cmd'),
  cancelJob: (jobId: string) => invoke<ScheduledJob>('cancel_job_cmd', { jobId }),
  retryJob: (jobId: string) => invoke<ScheduledJob>('retry_job_cmd', { jobId }),
  rescheduleJob: (jobId: string, scheduledFor: string) =>
    invoke<ScheduledJob>('reschedule_job_cmd', { jobId, scheduledFor }),
  deleteJob: (jobId: string) => invoke<void>('delete_job_cmd', { jobId }),
  runQueueNow: () => invoke<QueueRunSummary>('run_queue_now_cmd'),
  syncAnalytics: () => invoke<AnalyticsSyncSummary>('sync_analytics_cmd'),
  getAlgorithmReport: () => invoke<AlgorithmReport>('get_algorithm_report_cmd'),
  fetchTrendRadar: (regionCode?: string, categoryId?: string, maxResults = 30) =>
    invoke<TrendRadarReport>('fetch_trend_radar_cmd', {
      regionCode: regionCode ?? null,
      categoryId: categoryId ?? null,
      maxResults,
    }),
  analyzeTrendsAi: (report: TrendRadarReport) =>
    invoke<string>('analyze_trends_ai_cmd', { report }),
  listTemplates: () => invoke<ContentTemplate[]>('list_templates_cmd'),
  saveTemplate: (template: ContentTemplate) =>
    invoke<ContentTemplate>('save_template_cmd', { template }),
  deleteTemplate: (templateId: string) => invoke<void>('delete_template_cmd', { templateId }),
  listJobAttempts: (jobId: string) =>
    invoke<JobAttemptRecord[]>('list_job_attempts_cmd', { jobId }),
  resolveNeedsReviewJob: (
    jobId: string,
    markPublished: boolean,
    releaseUrl?: string | null,
  ) =>
    invoke<ScheduledJob>('resolve_needs_review_job_cmd', {
      jobId,
      markPublished,
      releaseUrl: releaseUrl ?? null,
    }),
  exportPublishingLogs: (outputPath: string, format: 'json' | 'csv') =>
    invoke<string>('export_publishing_logs_cmd', { outputPath, format }),
  runPreflight: (request: ScheduleRequest, srtContent?: string | null) =>
    invoke<PreflightReport>('run_preflight_cmd', {
      request,
      srtContent: srtContent ?? null,
    }),
  runVideoAutoQc: (videoPath: string) =>
    invoke<AutoQcReport>('run_video_auto_qc_cmd', { videoPath }),
  downloadFfmpeg: () => invoke<SystemStatus>('download_ffmpeg_cmd'),
  getStorageBreakdown: () => invoke<StorageBreakdown>('get_storage_breakdown_cmd'),
  clearStorageCategory: (categoryId: string) =>
    invoke<StorageBreakdown>('clear_storage_category_cmd', { categoryId }),
  exportWorkspaceBackup: (outputPath: string, passphrase?: string | null) =>
    invoke<string[]>('export_workspace_backup_cmd', {
      outputPath,
      passphrase: passphrase ?? null,
    }),
  importWorkspaceBackup: (inputPath: string, passphrase?: string | null) =>
    invoke<string[]>('import_workspace_backup_cmd', {
      inputPath,
      passphrase: passphrase ?? null,
    }),
};

export function formatDuration(sec: number): string {
  const s = Math.max(0, Math.floor(sec));
  const m = Math.floor(s / 60);
  const rem = s % 60;
  return `${String(m).padStart(2, '0')}:${String(rem).padStart(2, '0')}`;
}

/**
 * Browser-only fallback state so developers and reviewers can inspect the full layout
 * without the Tauri backend. Clearly labeled as preview mode in the UI.
 */
export function buildBrowserPreviewState(): {
  status: SystemStatus;
  report: AlgorithmReport;
  jobs: ScheduledJob[];
} {
  const emptyHeatmap: number[][] = Array.from({ length: 7 }, () =>
    Array.from({ length: 24 }, () => 0),
  );

  const status: SystemStatus = {
    version: APP_VERSION,
    ffmpeg_version: null,
    ffmpeg_error: 'Browser preview mode (Tauri backend unavailable)',
    config: {
      ffmpeg_bin: 'ffmpeg',
      ffprobe_bin: 'ffprobe',
      timezone: 'Asia/Jakarta',
      default_language: 'id',
      ui_language: 'id',
      youtube_default_category_id: '27',
      youtube_audit_locked_private: false,
      youtube_advanced_features_enabled: false,
      trend_default_region: 'ID',
      tiktok_post_mode: 'UPLOAD',
      r2_account_id: '',
      r2_bucket: 'kanalcast-staging',
      meta_page_id: '',
      meta_ig_user_id: '',
      threads_user_id: '',
      tiktok_open_id: '',
      oauth_https_redirect_uri: '',
      llm_provider: 'gemini',
      llm_model: 'gemini-2.5-flash',
      llm_base_url: '',
      whisper_mode: 'offline',
      whisper_base_url: '',
      whisper_model: '',
      whisper_offline_model: 'large-v3-turbo-q5_0',
      brand_youtube_footer: '',
      brand_default_tags: '',
      brand_short_cta: '',
      brand_ai_instructions: '',
      youtube_token_mode: '',
      youtube_token_expires_at: null,
      meta_token_expires_at: null,
      threads_token_expires_at: null,
      tiktok_token_expires_at: null,
      auto_update_enabled: true,
      vision_subject_mode: 'auto',
      vision_model_tier: 'light',
      auto_whisper_on_import: true,
      alert_webhook_url: '',
    },
    whisper_status: {
      mode: 'offline',
      ready: false,
      engine_installed: false,
      engine_path: '',
      active_model_id: 'large-v3-turbo-q5_0',
      active_model_installed: false,
      online_configured: false,
      models: [
        {
          id: 'large-v3-turbo-q5_0',
          label: 'Large v3 Turbo Q5 (~547 MB) - Best Multilingual & Indonesian',
          filename: 'ggml-large-v3-turbo-q5_0.bin',
          size_mb: 547,
          installed: false,
        },
        {
          id: 'small-q5_1',
          label: 'Small Q5 (~190 MB) - Lightweight & Fast',
          filename: 'ggml-small-q5_1.bin',
          size_mb: 190,
          installed: false,
        },
        {
          id: 'base',
          label: 'Base (~142 MB) - Ultra-Light Draft',
          filename: 'ggml-base.bin',
          size_mb: 142,
          installed: false,
        },
      ],
    },
    saved_secret_keys: [],
    saved_secret_hints: {},
    credentials: [
      {
        platform: 'youtube',
        configured: false,
        has_token: false,
        mode: 'Pre-Audit (Private Lock)',
        details: "Category 27, Lang 'id'",
      },
      {
        platform: 'instagram',
        configured: false,
        has_token: false,
        mode: 'Graph v25.0 Reels (Direct Binary + R2 Cron)',
        details: 'Set META_IG_USER_ID (R2 optional, cron only)',
      },
      {
        platform: 'facebook',
        configured: false,
        has_token: false,
        mode: 'Graph v25.0 Direct Upload + Native Schedule',
        details: 'Set META_PAGE_ID (no R2 needed)',
      },
      {
        platform: 'threads',
        configured: false,
        has_token: false,
        mode: 'Threads API v1.0 (Text Direct / Video via R2)',
        details: 'Set THREADS_USER_ID (separate Meta Threads App)',
      },
      {
        platform: 'tiktok',
        configured: false,
        has_token: false,
        mode: 'Content Posting v2 (UPLOAD)',
        details: 'Chunked FILE_UPLOAD (10 MB chunks)',
      },
      {
        platform: 'cloudflare_r2',
        configured: false,
        has_token: false,
        mode: 'Private Bucket Queue + Temp Media',
        details: 'Bucket: kanalcast-staging',
      },
      {
        platform: 'llm_assistant',
        configured: false,
        has_token: false,
        mode: 'gemini (gemini-2.5-flash)',
        details: 'Optional AI title/hook/tag enhancer',
      },
    ],
  };

  const buildMatrix = (dayW: number[], hrW: number[]): number[][] => {
    let maxV = 0;
    const raw = dayW.map((dw) =>
      hrW.map((hw) => {
        const v = dw * hw;
        if (v > maxV) maxV = v;
        return v;
      }),
    );
    return raw.map((row) => row.map((v) => (maxV > 0 ? Math.round((v / maxV) * 1000) / 1000 : 0)));
  };

  const ytInd = buildMatrix(
    [0.78, 0.85, 0.96, 1.0, 0.95, 0.88, 0.82],
    [0.1, 0.08, 0.08, 0.08, 0.1, 0.14, 0.22, 0.3, 0.38, 0.46, 0.52, 0.56, 0.62, 0.68, 0.86, 0.96, 1.0, 0.92, 0.88, 0.96, 0.92, 0.8, 0.5, 0.28],
  );
  const igInd = buildMatrix(
    [0.84, 0.96, 1.0, 0.95, 0.86, 0.78, 0.68],
    [0.1, 0.08, 0.08, 0.08, 0.1, 0.14, 0.24, 0.36, 0.52, 0.66, 0.78, 0.88, 0.96, 0.94, 0.84, 0.74, 0.76, 0.8, 0.92, 1.0, 0.94, 0.78, 0.48, 0.26],
  );
  const ttInd = buildMatrix(
    [0.8, 0.94, 1.0, 0.97, 0.88, 0.82, 0.84],
    [0.14, 0.1, 0.08, 0.08, 0.1, 0.14, 0.22, 0.32, 0.44, 0.56, 0.64, 0.72, 0.76, 0.78, 0.86, 0.94, 0.96, 0.9, 0.88, 0.96, 1.0, 0.94, 0.74, 0.42],
  );
  const fbInd = buildMatrix(
    [0.9, 0.98, 1.0, 0.96, 0.88, 0.68, 0.64],
    [0.08, 0.06, 0.06, 0.06, 0.08, 0.12, 0.24, 0.48, 0.72, 0.9, 1.0, 0.96, 0.9, 0.86, 0.84, 0.8, 0.74, 0.68, 0.74, 0.76, 0.68, 0.46, 0.28, 0.16],
  );
  const thInd = buildMatrix(
    [0.86, 0.94, 1.0, 0.97, 0.86, 0.72, 0.7],
    [0.08, 0.06, 0.06, 0.06, 0.08, 0.14, 0.38, 0.78, 0.96, 1.0, 0.9, 0.78, 0.84, 0.8, 0.64, 0.6, 0.62, 0.68, 0.78, 0.82, 0.74, 0.48, 0.28, 0.16],
  );
  const allIndRaw = Array.from({ length: 7 }, (_, d) =>
    Array.from({ length: 24 }, (_, h) => (ytInd[d][h] + igInd[d][h] + ttInd[d][h] + fbInd[d][h] + thInd[d][h]) / 5),
  );
  const maxAllInd = Math.max(...allIndRaw.flat(), 0.001);
  const allInd = allIndRaw.map((row) => row.map((v) => Math.round((v / maxAllInd) * 1000) / 1000));
  const SRC_ALL = 'industry_research:buffer_sprout_hootsuite_2025_2026';
  const SRC_TH = 'industry_research:buffer_sprout_2025_2026';

  const report: AlgorithmReport = {
    generated_at: new Date().toISOString(),
    timezone: 'Asia/Jakarta',
    overall_health_score: 0,
    platform_summaries: [
      { platform: 'youtube', tracked_posts: 0, total_views: 0, avg_engagement_rate: 0, avg_view_percentage: 0, total_watch_hours: 0 },
      { platform: 'instagram', tracked_posts: 0, total_views: 0, avg_engagement_rate: 0, avg_view_percentage: 0, total_watch_hours: 0 },
      { platform: 'tiktok', tracked_posts: 0, total_views: 0, avg_engagement_rate: 0, avg_view_percentage: 0, total_watch_hours: 0 },
      { platform: 'facebook', tracked_posts: 0, total_views: 0, avg_engagement_rate: 0, avg_view_percentage: 0, total_watch_hours: 0 },
      { platform: 'threads', tracked_posts: 0, total_views: 0, avg_engagement_rate: 0, avg_view_percentage: 0, total_watch_hours: 0 },
    ],
    best_slots: [],
    heatmap_wib: emptyHeatmap,
    platform_heatmaps: {},
    platform_heatmap_sources: {},
    industry_heatmaps: {
      all: allInd,
      youtube: ytInd,
      instagram: igInd,
      tiktok: ttInd,
      facebook: fbInd,
      threads: thInd,
    },
    industry_heatmap_sources: {
      all: SRC_ALL,
      youtube: SRC_ALL,
      instagram: SRC_ALL,
      tiktok: SRC_ALL,
      facebook: SRC_ALL,
      threads: SRC_TH,
    },
    industry_best_slots: [
      { platform: 'youtube', weekday: 3, weekday_label: 'Kamis', hour_local: 16, score: 100, source: SRC_ALL },
      { platform: 'youtube', weekday: 2, weekday_label: 'Rabu', hour_local: 15, score: 92, source: SRC_ALL },
      { platform: 'instagram', weekday: 2, weekday_label: 'Rabu', hour_local: 19, score: 100, source: SRC_ALL },
      { platform: 'instagram', weekday: 1, weekday_label: 'Selasa', hour_local: 12, score: 92, source: SRC_ALL },
      { platform: 'tiktok', weekday: 2, weekday_label: 'Rabu', hour_local: 20, score: 100, source: SRC_ALL },
      { platform: 'tiktok', weekday: 3, weekday_label: 'Kamis', hour_local: 16, score: 93, source: SRC_ALL },
      { platform: 'facebook', weekday: 2, weekday_label: 'Rabu', hour_local: 10, score: 100, source: SRC_ALL },
      { platform: 'facebook', weekday: 1, weekday_label: 'Selasa', hour_local: 11, score: 94, source: SRC_ALL },
      { platform: 'threads', weekday: 2, weekday_label: 'Rabu', hour_local: 9, score: 100, source: SRC_TH },
      { platform: 'threads', weekday: 3, weekday_label: 'Kamis', hour_local: 8, score: 93, source: SRC_TH },
    ],
    instagram_online_followers: null,
    instagram_online_updated_at: null,
    youtube_trending_updated_at: null,
    diagnostics: [
      {
        severity: 'info',
        platform: null,
        metric: 'Cold Start Mode',
        summary: 'Belum ada data analitik tersinkronisasi dari 5 platform.',
        action:
          "Hubungkan API YouTube/Meta/Threads/TikTok di menu Pengaturan lalu klik 'Sync Analytics' untuk menarik metrik asli akunmu.",
      },
    ],
    top_performing: [],
    data_mode: 'no_data',
  };

  return { status, report, jobs: [] };
}

export function buildBrowserPreviewVisionStatus(
  subjectMode = 'auto',
  modelTier = 'light',
): VisionStatus {
  return {
    subject_mode: subjectMode,
    model_tier: modelTier,
    ready_for_active: false,
    models_dir: 'preview://AppData/Roaming/KanalCast/models/vision',
    models: [
      {
        id: 'yunet_face',
        label: 'YuNet Face & Speaker ROI (2023)',
        category: 'human_animal',
        tier: 'light',
        size_mb: 0.2,
        license: 'MIT',
        installed: false,
        path: '',
      },
      {
        id: 'yolox_nano',
        label: 'YOLOX Nano (Universal Human/Animal/Obj)',
        category: 'human_animal',
        tier: 'light',
        size_mb: 3.5,
        license: 'Apache-2.0',
        installed: false,
        path: '',
      },
      {
        id: 'yolox_s',
        label: 'YOLOX S (Balanced Human/Animal/Obj)',
        category: 'human_animal',
        tier: 'medium',
        size_mb: 35,
        license: 'Apache-2.0',
        installed: false,
        path: '',
      },
      {
        id: 'yolox_m',
        label: 'YOLOX M (High-Accuracy Human/Animal/Obj)',
        category: 'human_animal',
        tier: 'heavy',
        size_mb: 99,
        license: 'Apache-2.0',
        installed: false,
        path: '',
      },
      {
        id: 'anime_head_n',
        label: 'DeepGHS AnimeHead v2.0 Nano (2D/3D)',
        category: 'anime_character',
        tier: 'light',
        size_mb: 12,
        license: 'MIT',
        installed: false,
        path: '',
      },
      {
        id: 'anime_head_s',
        label: 'DeepGHS AnimeHead v2.0 Small (2D/3D)',
        category: 'anime_character',
        tier: 'medium',
        size_mb: 43,
        license: 'MIT',
        installed: false,
        path: '',
      },
      {
        id: 'anime_head_m',
        label: 'DeepGHS AnimeHead v2.0 Medium (2D/3D)',
        category: 'anime_character',
        tier: 'heavy',
        size_mb: 99,
        license: 'MIT',
        installed: false,
        path: '',
      },
    ],
  };
}

export function buildBrowserPreviewMontagePlans(durationSec = 300, variantIndex = 0): MontagePlan[] {
  const safeDur = Math.max(40, durationSec);
  if (variantIndex > 0) {
    const vShift = ((variantIndex - 1) % 3) * 12;
    const v1s1 = Math.min(safeDur - 10, safeDur * 0.16 + vShift);
    const v1s2 = Math.min(safeDur - 8, Math.max(v1s1 + 9, safeDur * 0.44 + vShift));
    const v1s3 = Math.min(safeDur - 4, Math.max(v1s2 + 8, safeDur * 0.74 + Math.min(vShift, 12)));
    return [
      {
        id: `montage-preview-var-${variantIndex}-arc`,
        label: `Variasi Preview #${variantIndex + 1}: Sudut Pandang Lain`,
        reason: 'Preview variasi Highlight Montage dari segmen berbeda.',
        score: 91,
        transition: 'cut',
        segments: [
          {
            start_sec: Number(v1s1.toFixed(1)),
            end_sec: Number(Math.min(safeDur, v1s1 + 8).toFixed(1)),
            role: 'Hook',
            note: 'Hook alternatif',
          },
          {
            start_sec: Number(v1s2.toFixed(1)),
            end_sec: Number(Math.min(safeDur, v1s2 + 11).toFixed(1)),
            role: 'Inti',
            note: 'Argumen kedua',
          },
          {
            start_sec: Number(v1s3.toFixed(1)),
            end_sec: Number(Math.min(safeDur, v1s3 + 9).toFixed(1)),
            role: 'Klimaks',
            note: 'Takeaway cepat',
          },
        ],
      },
    ];
  }
  const s1End = Math.min(safeDur * 0.14, 12);
  const s2Start = Math.max(s1End + 2, safeDur * 0.28);
  const s2End = Math.min(safeDur * 0.55, s2Start + 16);
  const s3Start = Math.max(s2End + 2, safeDur * 0.65);
  const s3End = Math.min(safeDur * 0.85, s3Start + 14);
  const s4Start = Math.max(s3End + 1, safeDur * 0.88);
  const s4End = Math.min(safeDur, s4Start + 9);
  return [
    {
      id: 'montage-preview-arc',
      label: 'Alur Naratif Viral (Hook -> Inti -> Klimaks -> Penutup)',
      reason: 'Preview Highlight Montage 4 babak otomatis.',
      score: 94,
      transition: 'cut',
      segments: [
        { start_sec: 0, end_sec: Number(s1End.toFixed(1)), role: 'Hook', note: 'Pembuka kontras' },
        {
          start_sec: Number(s2Start.toFixed(1)),
          end_sec: Number(s2End.toFixed(1)),
          role: 'Inti',
          note: 'Penjelasan utama',
        },
        {
          start_sec: Number(s3Start.toFixed(1)),
          end_sec: Number(s3End.toFixed(1)),
          role: 'Klimaks',
          note: 'Puncak dampak & fakta',
        },
        {
          start_sec: Number(s4Start.toFixed(1)),
          end_sec: Number(s4End.toFixed(1)),
          role: 'Penutup',
          note: 'Kesimpulan cepat',
        },
      ],
    },
    {
      id: 'montage-preview-peaks',
      label: 'Kompilasi Momen Paling Ramai (Crossfade)',
      reason: 'Gabungan 3 scene dengan transisi halus 0.2s.',
      score: 88,
      transition: 'crossfade',
      segments: [
        { start_sec: 2, end_sec: Number((s1End + 2).toFixed(1)), role: 'Hook', note: 'Intro cepat' },
        {
          start_sec: Number((s2Start + 3).toFixed(1)),
          end_sec: Number((s2End + 2).toFixed(1)),
          role: 'Highlight',
          note: 'Fakta paling menarik',
        },
        {
          start_sec: Number(s3Start.toFixed(1)),
          end_sec: Number(s3End.toFixed(1)),
          role: 'Penutup',
          note: 'Callout penutup',
        },
      ],
    },
  ];
}

/**
 * Browser-only sample structure for Trend Radar UI preview when Tauri backend is absent.
 */
export function buildBrowserPreviewTrendRadar(
  regionCode = 'ID',
  categoryId = '0',
): TrendRadarReport {
  const now = Date.now();
  const sampleVideos = [
    {
      video_id: 'preview-1',
      title: 'Mengapa Kapal Selam Tidak Hancur di Palung Mariana? #Shorts',
      channel_title: 'Preview Science Channel',
      published_at: new Date(now - 6 * 3600_000).toISOString(),
      duration_sec: 54,
      is_short: true,
      views: 184_200,
      likes: 12_900,
      comments: 420,
      views_per_hour: 30_700,
      engagement_rate: 7.2,
      category_id: '28',
      thumbnail_url: '',
      tags: ['sains', 'edukasi', 'shorts'],
    },
    {
      video_id: 'preview-2',
      title: 'Simulasi 3D: Apa yang Terjadi Jika Bumi Berhenti Berputar 5 Detik',
      channel_title: 'Preview Visual Explainer',
      published_at: new Date(now - 14 * 3600_000).toISOString(),
      duration_sec: 612,
      is_short: false,
      views: 312_500,
      likes: 19_400,
      comments: 1_120,
      views_per_hour: 22_321,
      engagement_rate: 6.6,
      category_id: '27',
      thumbnail_url: '',
      tags: ['simulasi', 'edukasi', 'sains'],
    },
    {
      video_id: 'preview-3',
      title: 'Cara Kerja Mesin Jet dalam 90 Detik #Shorts',
      channel_title: 'Preview Engineering Studio',
      published_at: new Date(now - 9 * 3600_000).toISOString(),
      duration_sec: 88,
      is_short: true,
      views: 141_000,
      likes: 9_800,
      comments: 310,
      views_per_hour: 15_667,
      engagement_rate: 7.2,
      category_id: '28',
      thumbnail_url: '',
      tags: ['teknologi', 'mesin', 'shorts'],
    },
  ];
  const filtered =
    categoryId && categoryId !== '0'
      ? sampleVideos.filter((v) => v.category_id === categoryId)
      : sampleVideos;
  const list = filtered.length > 0 ? filtered : sampleVideos;
  const shorts = list.filter((v) => v.is_short);
  const longs = list.filter((v) => !v.is_short);
  return {
    region_code: regionCode,
    category_id: categoryId,
    fetched_at: new Date().toISOString(),
    source: 'browser_preview_sample',
    breakdown: {
      total_videos: list.length,
      shorts_count: shorts.length,
      longform_count: longs.length,
      shorts_share_pct: Math.round((shorts.length / Math.max(1, list.length)) * 1000) / 10,
      avg_short_duration_sec: shorts.length
        ? Math.round(shorts.reduce((a, b) => a + b.duration_sec, 0) / shorts.length)
        : 0,
      avg_long_duration_sec: longs.length
        ? Math.round(longs.reduce((a, b) => a + b.duration_sec, 0) / longs.length)
        : 0,
      avg_views_per_hour: Math.round(
        list.reduce((a, b) => a + b.views_per_hour, 0) / Math.max(1, list.length),
      ),
      top_keywords: [
        ['simulasi', 2],
        ['sains', 2],
        ['mesin', 1],
        ['bumi', 1],
      ],
      peak_publish_hours: [
        [19, 2],
        [12, 1],
      ],
    },
    videos: list,
    ai_insight: null,
  };
}
