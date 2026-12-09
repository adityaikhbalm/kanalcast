export type Platform = 'youtube' | 'instagram' | 'tiktok' | 'facebook' | 'threads';

export type VerticalCropMode =
  | 'crop'
  | 'pad_blur'
  | 'pad_solid'
  | 'split_top_face'
  | 'split_top_screen';

export type JobStatus =
  | 'draft'
  | 'scheduled_native'
  | 'scheduled_queue'
  | 'publishing'
  | 'published'
  | 'needs_review'
  | 'failed'
  | 'cancelled';

export type PublishErrorCategory =
  | 'auth_expired'
  | 'rate_limited'
  | 'media_invalid'
  | 'network_ambiguous'
  | 'quota_exceeded'
  | 'permission_denied'
  | 'unknown';

export type PreflightStatus = 'ready' | 'needs_attention' | 'blocked';

export interface JobAttemptRecord {
  id: string;
  job_id: string;
  profile_id?: string;
  attempt_no: number;
  attempted_at: string;
  http_status: number | null;
  error_category: PublishErrorCategory | null;
  message: string;
  outcome: 'ok' | 'needs_review' | 'failed' | string;
}

export type PreflightAction = 'open_settings_accounts' | 'open_settings_storage';

export interface PreflightCheckItem {
  id: string;
  status: PreflightStatus;
  title: string;
  detail: string;
  action?: PreflightAction | null;
}

export interface PreflightReport {
  platform: Platform;
  overall_status: PreflightStatus;
  checks: PreflightCheckItem[];
}

export interface AutoQcSpan {
  start_sec: number;
  end_sec: number;
  duration_sec: number;
}

export interface AutoQcReport {
  video_path: string;
  status: PreflightStatus;
  mean_volume_db: number | null;
  max_volume_db: number | null;
  clipping_risk: boolean;
  too_quiet: boolean;
  black_segments: AutoQcSpan[];
  freeze_segments: AutoQcSpan[];
  issues: string[];
}

export interface FfmpegDownloadProgress {
  stage: string;
  percent: number;
  downloaded_mb: number;
  total_mb: number;
}

export interface StorageCategoryStat {
  id: string;
  label: string;
  path: string;
  bytes: number;
  file_count: number;
  clearable: boolean;
}

export interface StorageBreakdown {
  total_bytes: number;
  categories: StorageCategoryStat[];
}

export interface AppConfig {
  ffmpeg_bin: string;
  ffprobe_bin: string;
  timezone: string;
  default_language: string;
  ui_language?: string;
  youtube_default_category_id: string;
  youtube_audit_locked_private: boolean;
  youtube_advanced_features_enabled?: boolean;
  trend_default_region?: string;
  tiktok_post_mode: string;
  r2_account_id: string;
  r2_bucket: string;
  meta_page_id: string;
  meta_ig_user_id: string;
  threads_user_id: string;
  tiktok_open_id: string;
  oauth_https_redirect_uri?: string;
  llm_provider: string;
  llm_model: string;
  llm_base_url?: string;
  whisper_mode?: string;
  whisper_base_url?: string;
  whisper_model?: string;
  whisper_offline_model?: string;
  brand_youtube_footer?: string;
  brand_default_tags?: string;
  brand_short_cta?: string;
  brand_ai_instructions?: string;
  youtube_token_mode?: string;
  youtube_token_expires_at?: string | null;
  meta_token_expires_at?: string | null;
  threads_token_expires_at?: string | null;
  tiktok_token_expires_at?: string | null;
  auto_update_enabled?: boolean;
  vision_subject_mode?: 'auto' | 'human_animal' | 'anime_character' | string;
  vision_model_tier?: 'light' | 'medium' | 'heavy' | string;
  auto_whisper_on_import?: boolean;
  alert_webhook_url?: string;
}

export interface PlatformCredentialStatus {
  platform: string;
  configured: boolean;
  has_token: boolean;
  mode: string;
  details: string;
  expires_at?: string | null;
  token_lifecycle?: string | null;
}

export interface WhisperOfflineModelInfo {
  id: string;
  label: string;
  filename: string;
  size_mb: number;
  installed: boolean;
}

export interface WhisperStatus {
  mode: 'offline' | 'online' | string;
  ready: boolean;
  engine_installed: boolean;
  engine_path: string;
  active_model_id: string;
  active_model_installed: boolean;
  online_configured: boolean;
  models: WhisperOfflineModelInfo[];
}

export interface WhisperDownloadProgress {
  stage: string;
  percent: number;
  downloaded_mb: number;
  total_mb: number;
}

export interface SystemStatus {
  version: string;
  ffmpeg_version: string | null;
  ffmpeg_error: string | null;
  config: AppConfig;
  credentials: PlatformCredentialStatus[];
  whisper_status?: WhisperStatus;
  saved_secret_keys?: string[];
  saved_secret_hints?: Record<string, string>;
}

export interface ChapterMarker {
  index: number;
  start_sec: number;
  end_sec: number;
  title: string;
  narration_excerpt: string | null;
}

export interface VideoProbe {
  path: string;
  width: number;
  height: number;
  duration_sec: number;
  fps: number;
  video_codec: string;
  audio_codec: string | null;
  size_bytes: number;
  bitrate_kbps: number;
}

export interface WordTimestamp {
  word: string;
  start_sec: number;
  end_sec: number;
}

export interface TranscriptResult {
  srt: string;
  word_count: number;
  engine: string;
}

export interface AudioPeak {
  time_sec: number;
  rms_db: number;
}

export interface RenderProgressEvent {
  clip_label: string;
  percent: number;
  out_time_sec: number;
  total_sec: number;
  speed: string;
  stage: string;
}

export interface EncoderCapabilities {
  available: string[];
  recommended: string;
}

export interface ClipPreset {
  id: string;
  label: string;
  start_sec: number;
  end_sec: number;
  crop_mode: VerticalCropMode;
  crop_x_offset: number;
  burn_subtitles: boolean;
  target_lufs: number;
  reason: string;
  auto_track_face?: boolean;
  karaoke_subtitles?: boolean;
  subtitle_style?: 'cobalt' | 'karaoke' | 'amber' | 'box' | 'classic' | string;
  score?: number | null;
  subtitle_font?: string;
  subtitle_position?: 'bottom_safe' | 'middle' | 'upper_mid' | string;
  subtitle_font_size?: number;
  subtitle_max_words?: number;
  hook_banner_text?: string | null;
  hook_banner_sec?: number;
  show_progress_bar?: boolean;
  watermark_path?: string | null;
  watermark_opacity?: number;
  watermark_position?: 'top_right' | 'top_left' | 'bottom_left' | string;
  outro_cta_text?: string | null;
  remove_silence?: boolean;
  silence_threshold_db?: number;
  silence_min_sec?: number;
  voice_enhance?: boolean;
  bgm_path?: string | null;
  bgm_volume?: number;
  split_face_x_offset?: number;
  split_face_y_offset?: number;
  split_face_zoom?: number;
  output_fps?: number;
  hw_encoder?: 'auto' | 'cpu' | 'nvenc' | 'qsv' | 'amf' | string;
  custom_track_keyframes?: FaceTrackKeyframe[] | null;
  montage_segments?: MontageSegment[] | null;
  montage_transition?: 'cut' | 'crossfade' | string | null;
  vision_subject_mode?: string | null;
  vision_model_tier?: string | null;
}

export interface FaceTrackKeyframe {
  time_sec: number;
  center_x_norm: number;
  confidence: number;
  scene_cut: boolean;
}

export interface FaceTrackResult {
  keyframes: FaceTrackKeyframe[];
  frames_analyzed: number;
  face_frames: number;
  scene_cuts: number;
  engine_used?: string;
}

export type ClipBuilderMode = 'standalone' | 'montage';

export interface MontageSegment {
  start_sec: number;
  end_sec: number;
  role: string;
  note: string;
}

export interface MontagePlan {
  id: string;
  label: string;
  reason: string;
  score?: number | null;
  transition: 'cut' | 'crossfade' | string;
  segments: MontageSegment[];
}

export interface ExcludedRange {
  start_sec: number;
  end_sec: number;
  label?: string;
}

export interface ExcludedMontageHint {
  label: string;
  segments: ExcludedRange[];
}

export interface VisionModelInfo {
  id: string;
  label: string;
  category: string;
  tier: string;
  size_mb: number;
  license: string;
  installed: boolean;
  path: string;
}

export interface VisionStatus {
  subject_mode: string;
  model_tier: string;
  ready_for_active: boolean;
  models_dir: string;
  models: VisionModelInfo[];
}

export interface VisionDownloadProgress {
  model_id: string;
  stage: string;
  percent: number;
  downloaded_mb: number;
  total_mb: number;
}

export interface LocalSrtLookup {
  path: string;
  srt: string;
  word_count: number;
}

export interface ClipResult {
  output_path: string;
  thumbnail_path: string | null;
  duration_sec: number;
  width: number;
  height: number;
  size_bytes: number;
  face_tracked?: boolean;
  karaoke_burned?: boolean;
  encoder_used?: string;
  silence_removed_sec?: number;
  voice_enhanced?: boolean;
  bgm_mixed?: boolean;
  word_level_synced?: boolean;
}

export interface ProjectImport {
  id: string;
  name: string;
  root_dir: string;
  master_video_path: string | null;
  share_video_path: string | null;
  narration_text: string;
  chapters: ChapterMarker[];
  recommended_clips: ClipPreset[];
  probe: VideoProbe | null;
  created_at: string;
}

export interface TitleScore {
  title: string;
  score: number;
  char_count: number;
  mobile_truncated: boolean;
  strengths: string[];
  warnings: string[];
}

export interface SeoPackage {
  primary_title: string;
  title_variants: TitleScore[];
  youtube_description: string;
  youtube_tags: string[];
  youtube_tags_char_count: number;
  youtube_category_id: string;
  default_language: string;
  instagram_caption: string;
  tiktok_caption: string;
  facebook_caption: string;
  threads_post?: string;
  hashtags: string[];
  srt_subtitles: string;
  chapters?: ChapterMarker[] | null;
  shorts_title?: string | null;
  shorts_description?: string | null;
}

export type StudioTarget =
  | 'youtube'
  | 'youtube_shorts'
  | 'instagram'
  | 'tiktok'
  | 'facebook'
  | 'threads';

export type StudioLeftToolTab = 'clips' | 'framing' | 'subtitles' | 'audio_brand' | 'chapters';

export interface StudioWorkspaceSnapshot {
  schema_version: 1;
  saved_at: string;
  project_path_input: string;
  project: ProjectImport;
  seo: SeoPackage | null;
  word_count?: number;
  word_timestamps?: WordTimestamp[];
  audio_peaks: AudioPeak[];
  narration_source: 'none' | 'script_file' | 'whisper_audio';
  script_file_name: string | null;
  ai_enhanced: boolean;
  rendered_clips: ClipResult[];
  active_clip_path: string | null;
  selected_preset_id: string | null;
  publish_media_overrides: Partial<Record<StudioTarget, string>>;
  active_target: StudioTarget;
  preview_stage_mode: 'split' | 'source' | 'clip';
  left_tool_tab: StudioLeftToolTab;
  schedule_local: string;
  clip_builder_mode?: ClipBuilderMode;
  montage_plans?: MontagePlan[];
  selected_montage_id?: string | null;
  montage_segments?: MontageSegment[];
  montage_transition?: 'cut' | 'crossfade';

  clip_start: number;
  clip_end: number;
  clip_crop_mode: VerticalCropMode;
  clip_pan_x: number;
  auto_track_face: boolean;
  track_keyframes: FaceTrackKeyframe[];
  manual_focus_count: number;
  burn_subtitles: boolean;
  karaoke_subtitles: boolean;
  subtitle_style: string;
  subtitle_font: string;
  subtitle_position: string;
  subtitle_font_size: number;
  subtitle_max_words: number;
  hook_banner_text: string;
  hook_banner_sec: number;
  outro_cta_text: string;
  remove_silence: boolean;
  silence_threshold_db: number;
  silence_min_sec: number;
  voice_enhance: boolean;
  bgm_path: string;
  bgm_volume: number;
  target_lufs: number;
  show_progress_bar: boolean;
  watermark_path: string;
  watermark_opacity: number;
  watermark_position: string;
  split_face_zoom: number;
  split_face_x: number;
  split_face_y: number;
  output_fps: number;
  hw_encoder: string;

  yt_title: string;
  yt_description: string;
  yt_tags_text: string;
  yt_playlist_id: string;
  yt_thumb_path: string;
  yt_srt_path: string;
  yt_first_comment: string;
  yt_privacy: 'private' | 'unlisted' | 'public';

  shorts_title: string;
  shorts_description: string;
  shorts_tags_text: string;
  shorts_related_video_id: string;
  shorts_first_comment: string;
  last_published_short_id: string | null;

  ig_caption: string;
  ig_first_comment: string;
  tt_caption: string;
  fb_title: string;
  fb_caption: string;
  fb_as_reel: boolean;
  fb_first_comment: string;
  th_text: string;
  th_attach_video: boolean;
  th_topic_tag: string;
  th_reply_control: string;
  th_is_made_with_ai?: boolean;
  yt_made_for_kids?: boolean;
  yt_contains_synthetic_media?: boolean;
  ig_is_ai_generated?: boolean;
  ig_is_trial_reel?: boolean;
  tt_is_aigc?: boolean;
}

export interface YoutubePayload {
  kind: 'youtube';
  title: string;
  description: string;
  tags: string[];
  category_id: string;
  default_language: string;
  privacy_status: string;
  made_for_kids: boolean;
  contains_synthetic_media: boolean;
  thumbnail_path: string | null;
  caption_srt_path: string | null;
  playlist_id: string | null;
  publish_at: string | null;
  is_short?: boolean;
  related_video_id?: string | null;
  first_comment?: string | null;
}

export interface InstagramPayload {
  kind: 'instagram';
  caption: string;
  share_to_feed: boolean;
  cover_url: string | null;
  thumb_offset_ms: number | null;
  is_trial_reel: boolean;
  is_ai_generated: boolean;
  first_comment?: string | null;
}

export interface TiktokPayload {
  kind: 'tiktok';
  caption: string;
  post_mode: string;
  privacy_level: string;
  disable_duet: boolean;
  disable_comment: boolean;
  disable_stitch: boolean;
  is_aigc: boolean;
  cover_timestamp_ms: number | null;
}

export interface FacebookPayload {
  kind: 'facebook';
  title: string;
  description: string;
  as_reel: boolean;
  scheduled_publish_time: string | null;
  first_comment?: string | null;
}

export interface ThreadsPayload {
  kind: 'threads';
  text: string;
  attach_video: boolean;
  topic_tag: string | null;
  reply_control: string;
  extra_posts?: string[];
  is_made_with_ai?: boolean;
}

export type PlatformPayload =
  | YoutubePayload
  | InstagramPayload
  | TiktokPayload
  | FacebookPayload
  | ThreadsPayload;

export interface ScheduleRequest {
  project_id: string | null;
  local_video_path: string;
  scheduled_for: string;
  payload: PlatformPayload;
  force_queue: boolean;
}

export interface ScheduledJob {
  id: string;
  project_id: string | null;
  profile_id?: string;
  platform: Platform;
  status: JobStatus;
  scheduled_for: string;
  local_video_path: string | null;
  r2_object_key: string | null;
  remote_video_url: string | null;
  payload: PlatformPayload;
  remote_post_id: string | null;
  release_url: string | null;
  error_message: string | null;
  error_category?: PublishErrorCategory | null;
  idempotency_key?: string | null;
  attempts: number;
  created_at: string;
  updated_at: string;
}

export interface RetentionPoint {
  elapsed_pct: number;
  watch_pct: number;
}

export interface VideoMetricSnapshot {
  id: string;
  platform: Platform;
  remote_post_id: string;
  title: string;
  published_at: string;
  captured_at: string;
  views: number;
  likes: number;
  comments: number;
  shares: number;
  saves: number;
  reach: number;
  watch_time_minutes: number;
  avg_view_duration_sec: number;
  avg_view_percentage: number;
  duration_sec: number;
  subs_gained: number;
  traffic_sources: Record<string, number>;
  retention_curve: RetentionPoint[];
}

export interface BestTimeSlot {
  platform: Platform;
  weekday: number;
  weekday_label: string;
  hour_local: number;
  score: number;
  source: string;
}

export interface DiagnosticFinding {
  severity: string;
  platform: Platform | null;
  metric: string;
  summary: string;
  action: string;
}

export interface PlatformSummary {
  platform: Platform;
  tracked_posts: number;
  total_views: number;
  avg_engagement_rate: number;
  avg_view_percentage: number;
  total_watch_hours: number;
}

export interface AlgorithmReport {
  generated_at: string;
  timezone: string;
  overall_health_score: number;
  platform_summaries: PlatformSummary[];
  best_slots: BestTimeSlot[];
  heatmap_wib: number[][];
  platform_heatmaps?: Record<string, number[][]>;
  platform_heatmap_sources?: Record<string, string>;
  industry_heatmaps?: Record<string, number[][]>;
  industry_heatmap_sources?: Record<string, string>;
  industry_best_slots?: BestTimeSlot[];
  instagram_online_followers?: number[] | null;
  instagram_online_updated_at?: string | null;
  youtube_trending_updated_at?: string | null;
  diagnostics: DiagnosticFinding[];
  top_performing: VideoMetricSnapshot[];
  data_mode: string;
}

export interface TrendingVideo {
  video_id: string;
  title: string;
  channel_title: string;
  published_at: string;
  duration_sec: number;
  is_short: boolean;
  views: number;
  likes: number;
  comments: number;
  views_per_hour: number;
  engagement_rate: number;
  category_id: string;
  thumbnail_url: string;
  tags: string[];
}

export interface TrendFormatBreakdown {
  total_videos: number;
  shorts_count: number;
  longform_count: number;
  shorts_share_pct: number;
  avg_short_duration_sec: number;
  avg_long_duration_sec: number;
  avg_views_per_hour: number;
  top_keywords: [string, number][];
  peak_publish_hours: [number, number][];
}

export interface TrendRadarReport {
  region_code: string;
  category_id: string;
  fetched_at: string;
  source: string;
  breakdown: TrendFormatBreakdown;
  videos: TrendingVideo[];
  ai_insight?: string | null;
}

export interface ContentTemplate {
  id: string;
  name: string;
  category: string;
  hook_template: string;
  caption_template: string;
  hashtags: string;
  first_comment_template: string;
  crop_mode: VerticalCropMode;
  auto_track_face: boolean;
  karaoke_subtitles: boolean;
  subtitle_style: string;
  subtitle_font?: string;
  subtitle_position?: string;
  remove_silence?: boolean;
  voice_enhance?: boolean;
  show_progress_bar?: boolean;
  hook_banner_text?: string | null;
  outro_cta_text?: string | null;
  created_at: string;
}

export interface QueueRunSummary {
  checked: number;
  published: number;
  failed: number;
  notes: string[];
}

export interface AnalyticsSyncSummary {
  synced_count: number;
  per_platform: [string, number, string | null][];
}

export interface OAuthManualStart {
  provider: string;
  auth_url: string;
  state: string;
  verifier: string | null;
}

export interface OAuthCompleteResult {
  provider: string;
  message: string;
  config: AppConfig;
  credentials: PlatformCredentialStatus[];
}

export interface MetaDiscoveryResponse {
  page_id: string | null;
  page_name: string | null;
  ig_user_id: string | null;
  ig_username: string | null;
  pages_found: number;
  diagnostic: string | null;
  config: AppConfig;
  credentials: PlatformCredentialStatus[];
}
