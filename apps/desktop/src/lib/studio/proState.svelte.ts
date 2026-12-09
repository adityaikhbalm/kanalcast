import {
  DEFAULT_PRO_STATE,
  sanitizeHookBannerSec,
  type StudioProSnapshotFields,
} from '../studioSnapshot';
import type { ContentTemplate } from '../types';

/**
 * Component-scoped Svelte 5 runes slice owning all 26 Studio Pro subtitle, audio,
 * brand, split-screen, and export settings. Instantiated inside StudioView (never a singleton).
 */
export class StudioProState {
  burnSubtitles = $state<boolean>(DEFAULT_PRO_STATE.burnSubtitles);
  karaokeSubtitles = $state<boolean>(DEFAULT_PRO_STATE.karaokeSubtitles);
  subtitleStyle = $state<string>(DEFAULT_PRO_STATE.subtitleStyle);
  subtitleFont = $state<string>(DEFAULT_PRO_STATE.subtitleFont);
  subtitlePosition = $state<string>(DEFAULT_PRO_STATE.subtitlePosition);
  subtitleFontSize = $state<number>(DEFAULT_PRO_STATE.subtitleFontSize);
  subtitleMaxWords = $state<number>(DEFAULT_PRO_STATE.subtitleMaxWords);
  hookBannerText = $state<string>(DEFAULT_PRO_STATE.hookBannerText);
  hookBannerSec = $state<number>(DEFAULT_PRO_STATE.hookBannerSec);
  outroCtaText = $state<string>(DEFAULT_PRO_STATE.outroCtaText);

  removeSilence = $state<boolean>(DEFAULT_PRO_STATE.removeSilence);
  silenceThresholdDb = $state<number>(DEFAULT_PRO_STATE.silenceThresholdDb);
  silenceMinSec = $state<number>(DEFAULT_PRO_STATE.silenceMinSec);
  voiceEnhance = $state<boolean>(DEFAULT_PRO_STATE.voiceEnhance);
  bgmPath = $state<string>(DEFAULT_PRO_STATE.bgmPath);
  bgmVolume = $state<number>(DEFAULT_PRO_STATE.bgmVolume);
  targetLufs = $state<number>(DEFAULT_PRO_STATE.targetLufs);

  showProgressBar = $state<boolean>(DEFAULT_PRO_STATE.showProgressBar);
  watermarkPath = $state<string>(DEFAULT_PRO_STATE.watermarkPath);
  watermarkOpacity = $state<number>(DEFAULT_PRO_STATE.watermarkOpacity);
  watermarkPosition = $state<string>(DEFAULT_PRO_STATE.watermarkPosition);

  splitFaceZoom = $state<number>(DEFAULT_PRO_STATE.splitFaceZoom);
  splitFaceX = $state<number>(DEFAULT_PRO_STATE.splitFaceX);
  splitFaceY = $state<number>(DEFAULT_PRO_STATE.splitFaceY);

  outputFps = $state<number>(DEFAULT_PRO_STATE.outputFps);
  hwEncoder = $state<string>(DEFAULT_PRO_STATE.hwEncoder);

  sanitizeHookSec() {
    this.hookBannerSec = sanitizeHookBannerSec(this.hookBannerSec);
  }

  applySplitPreset(x: number, y: number, zoom: number) {
    this.splitFaceX = x;
    this.splitFaceY = y;
    this.splitFaceZoom = zoom;
  }

  applyTemplate(tpl: ContentTemplate) {
    this.karaokeSubtitles = tpl.karaoke_subtitles;
    if (tpl.subtitle_style) this.subtitleStyle = tpl.subtitle_style;
    if (tpl.subtitle_font) this.subtitleFont = tpl.subtitle_font;
    if (tpl.subtitle_position) this.subtitlePosition = tpl.subtitle_position;
    if (tpl.remove_silence !== undefined) this.removeSilence = tpl.remove_silence;
    if (tpl.voice_enhance !== undefined) this.voiceEnhance = tpl.voice_enhance;
    if (tpl.show_progress_bar !== undefined) this.showProgressBar = tpl.show_progress_bar;
    if (tpl.hook_banner_text !== undefined) this.hookBannerText = tpl.hook_banner_text ?? '';
    if (tpl.outro_cta_text !== undefined) this.outroCtaText = tpl.outro_cta_text ?? '';
  }

  hydrate(fields: StudioProSnapshotFields) {
    this.burnSubtitles = fields.burnSubtitles;
    this.karaokeSubtitles = fields.karaokeSubtitles;
    this.subtitleStyle = fields.subtitleStyle;
    this.subtitleFont = fields.subtitleFont;
    this.subtitlePosition = fields.subtitlePosition;
    this.subtitleFontSize = fields.subtitleFontSize;
    this.subtitleMaxWords = fields.subtitleMaxWords;
    this.hookBannerText = fields.hookBannerText;
    this.hookBannerSec = sanitizeHookBannerSec(fields.hookBannerSec);
    this.outroCtaText = fields.outroCtaText;
    this.removeSilence = fields.removeSilence;
    this.silenceThresholdDb = fields.silenceThresholdDb;
    this.silenceMinSec = fields.silenceMinSec;
    this.voiceEnhance = fields.voiceEnhance;
    this.bgmPath = fields.bgmPath;
    this.bgmVolume = fields.bgmVolume;
    this.targetLufs = fields.targetLufs;
    this.showProgressBar = fields.showProgressBar;
    this.watermarkPath = fields.watermarkPath;
    this.watermarkOpacity = fields.watermarkOpacity;
    this.watermarkPosition = fields.watermarkPosition;
    this.splitFaceZoom = fields.splitFaceZoom;
    this.splitFaceX = fields.splitFaceX;
    this.splitFaceY = fields.splitFaceY;
    this.outputFps = fields.outputFps;
    this.hwEncoder = fields.hwEncoder;
  }

  reset() {
    this.hydrate(DEFAULT_PRO_STATE);
  }

  toSnapshotFields(): StudioProSnapshotFields {
    return {
      burnSubtitles: this.burnSubtitles,
      karaokeSubtitles: this.karaokeSubtitles,
      subtitleStyle: this.subtitleStyle,
      subtitleFont: this.subtitleFont,
      subtitlePosition: this.subtitlePosition,
      subtitleFontSize: this.subtitleFontSize,
      subtitleMaxWords: this.subtitleMaxWords,
      hookBannerText: this.hookBannerText,
      hookBannerSec: sanitizeHookBannerSec(this.hookBannerSec),
      outroCtaText: this.outroCtaText,
      removeSilence: this.removeSilence,
      silenceThresholdDb: this.silenceThresholdDb,
      silenceMinSec: this.silenceMinSec,
      voiceEnhance: this.voiceEnhance,
      bgmPath: this.bgmPath,
      bgmVolume: this.bgmVolume,
      targetLufs: this.targetLufs,
      showProgressBar: this.showProgressBar,
      watermarkPath: this.watermarkPath,
      watermarkOpacity: this.watermarkOpacity,
      watermarkPosition: this.watermarkPosition,
      splitFaceZoom: this.splitFaceZoom,
      splitFaceX: this.splitFaceX,
      splitFaceY: this.splitFaceY,
      outputFps: this.outputFps,
      hwEncoder: this.hwEncoder,
    };
  }
}
