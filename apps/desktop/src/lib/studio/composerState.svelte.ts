import { mediaUrlFromPath } from '../api';
import {
  computeQuickScheduleLocal,
  splitThreadsChain,
  type StudioComposerFields,
} from '../studioPayloads';
import {
  DEFAULT_COMPOSER_PERSISTED_STATE,
  type StudioComposerPersistedFields,
  type YoutubePrivacy,
} from '../studioSnapshot';
import type {
  AutoQcReport,
  ContentTemplate,
  PreflightReport,
  SeoPackage,
  StudioTarget,
  TitleScore,
} from '../types';

export const STUDIO_TARGETS: readonly StudioTarget[] = [
  'youtube',
  'youtube_shorts',
  'instagram',
  'tiktok',
  'facebook',
  'threads',
] as const;

export function defaultBatchTargets(): Record<StudioTarget, boolean> {
  return {
    youtube: true,
    youtube_shorts: true,
    instagram: true,
    tiktok: false,
    facebook: false,
    threads: true,
  };
}

/**
 * Component-scoped Svelte 5 runes slice owning all 25 composer fields, publishing targets,
 * schedule presets, compliance/preflight/auto-QC state, and derived copy metrics.
 */
export class StudioComposerState {
  activeTarget = $state<StudioTarget>(DEFAULT_COMPOSER_PERSISTED_STATE.activeTarget);
  scheduleLocal = $state<string>(DEFAULT_COMPOSER_PERSISTED_STATE.scheduleLocal);
  appliedSlotNotice = $state<string | null>(null);
  pendingSlotForHydration = $state<boolean>(false);
  pendingTrendIdeaForHydration = $state<boolean>(false);
  activeSchedPreset = $state<'plus2h' | 'tomorrow19' | 'weekend19' | null>(null);
  publishMediaOverrides = $state<Partial<Record<StudioTarget, string>>>({});
  batchTargets = $state<Record<StudioTarget, boolean>>(defaultBatchTargets());
  batchStaggerSeconds = $state<number>(7200);
  lastPublishedShortId = $state<string | null>(null);

  ytTitle = $state<string>('');
  ytDescription = $state<string>('');
  ytTagsText = $state<string>('');
  ytPrivacy = $state<YoutubePrivacy>('public');
  ytThumbPath = $state<string>('');
  ytSrtPath = $state<string>('');
  ytPlaylistId = $state<string>('');
  ytFirstComment = $state<string>('');
  ytMadeForKids = $state<boolean>(false);
  ytContainsSyntheticMedia = $state<boolean>(false);

  shortsTitle = $state<string>('');
  shortsDescription = $state<string>('');
  shortsTagsText = $state<string>('');
  shortsRelatedVideoId = $state<string>('');
  shortsFirstComment = $state<string>('');

  igCaption = $state<string>('');
  igFirstComment = $state<string>('');
  igIsAiGenerated = $state<boolean>(false);
  igIsTrialReel = $state<boolean>(false);
  ttCaption = $state<string>('');
  ttIsAigc = $state<boolean>(false);
  fbTitle = $state<string>('');
  fbCaption = $state<string>('');
  fbAsReel = $state<boolean>(true);
  fbFirstComment = $state<string>('');

  thText = $state<string>('');
  thAttachVideo = $state<boolean>(false);
  thTopicTag = $state<string>('');
  thReplyControl = $state<string>('everyone');
  thIsMadeWithAi = $state<boolean>(false);

  unlockingPreAudit = $state<boolean>(false);
  copiedActive = $state<boolean>(false);
  specsCheckedClean = $state<boolean>(false);
  runningPreflight = $state<boolean>(false);
  runningAutoQc = $state<boolean>(false);

  videoWarnings = $state.raw<string[]>([]);
  titleAudit = $state.raw<TitleScore | null>(null);
  preflightReport = $state.raw<PreflightReport | null>(null);
  autoQcReport = $state.raw<AutoQcReport | null>(null);

  readonly thParts = $derived(splitThreadsChain(this.thText));
  readonly thMaxPartLen = $derived(
    this.thParts.reduce((max, part) => Math.max(max, part.length), 0),
  );
  readonly thAnyOver500 = $derived(this.thMaxPartLen > 500);
  readonly ytTagsUsagePct = $derived(Math.min(100, (this.ytTagsText.length / 500) * 100));
  readonly shortsTagsUsagePct = $derived(Math.min(100, (this.shortsTagsText.length / 500) * 100));
  readonly ytThumbPreviewUrl = $derived(
    this.ytThumbPath.trim() ? mediaUrlFromPath(this.ytThumbPath.trim()) : null,
  );
  readonly activeVerticalCaption = $derived(
    this.activeTarget === 'youtube_shorts'
      ? this.shortsTitle.trim() || this.shortsDescription.trim()
      : this.activeTarget === 'instagram'
        ? this.igCaption.trim()
        : this.activeTarget === 'tiktok'
          ? this.ttCaption.trim()
          : this.activeTarget === 'facebook'
            ? this.fbTitle.trim() || this.fbCaption.trim()
            : this.ytTitle.trim(),
  );
  readonly hasActiveCopy = $derived.by(() => {
    switch (this.activeTarget) {
      case 'youtube':
        return Boolean(this.ytTitle.trim() || this.ytDescription.trim());
      case 'youtube_shorts':
        return Boolean(this.shortsTitle.trim() || this.shortsDescription.trim());
      case 'instagram':
        return Boolean(this.igCaption.trim());
      case 'tiktok':
        return Boolean(this.ttCaption.trim());
      case 'facebook':
        return Boolean(this.fbTitle.trim() || this.fbCaption.trim());
      case 'threads':
        return Boolean(this.thText.trim());
    }
  });

  setTarget(target: StudioTarget) {
    this.activeTarget = target;
    this.videoWarnings = [];
    this.specsCheckedClean = false;
  }

  setMediaOverride(target: StudioTarget, path: string | null) {
    if (!path) {
      const next = { ...this.publishMediaOverrides };
      delete next[target];
      this.publishMediaOverrides = next;
    } else {
      this.publishMediaOverrides = {
        ...this.publishMediaOverrides,
        [target]: path,
      };
    }
    this.videoWarnings = [];
    this.specsCheckedClean = false;
  }

  assignShortClipOverrides(clipPath: string) {
    this.publishMediaOverrides = {
      ...this.publishMediaOverrides,
      youtube_shorts: clipPath,
      instagram: clipPath,
      tiktok: clipPath,
      facebook: clipPath,
    };
    if (this.activeTarget === 'youtube' || this.activeTarget === 'threads') {
      this.activeTarget = 'youtube_shorts';
    }
    this.videoWarnings = [];
    this.specsCheckedClean = false;
  }

  toggleBatchTarget(target: StudioTarget, checked: boolean) {
    this.batchTargets = {
      ...this.batchTargets,
      [target]: checked,
    };
  }

  applyQuickSchedule(kind: 'plus2h' | 'tomorrow19' | 'weekend19') {
    this.scheduleLocal = computeQuickScheduleLocal(kind);
    this.activeSchedPreset = kind;
    this.appliedSlotNotice = null;
    this.pendingSlotForHydration = false;
  }

  applyCampaignPreset() {
    this.batchTargets = {
      youtube: true,
      youtube_shorts: true,
      instagram: true,
      tiktok: true,
      facebook: false,
      threads: true,
    };
    this.batchStaggerSeconds = 7200;
    if (!this.scheduleLocal.trim()) {
      this.applyQuickSchedule('tomorrow19');
    }
  }

  appendThreadReply() {
    const trimmed = this.thText.trimEnd();
    this.thText = trimmed ? `${trimmed}\n---\n` : '\n---\n';
  }

  applySeo(pkg: SeoPackage) {
    this.ytTitle = pkg.primary_title;
    this.ytDescription = pkg.youtube_description;
    this.ytTagsText = pkg.youtube_tags.join(', ');
    this.shortsTitle = pkg.shorts_title?.trim()
      ? pkg.shorts_title.trim().slice(0, 100)
      : pkg.primary_title.includes('#Shorts')
        ? pkg.primary_title.slice(0, 100)
        : `${pkg.primary_title.slice(0, 91)} #Shorts`;
    this.shortsDescription = pkg.shorts_description?.trim()
      ? pkg.shorts_description.trim()
      : pkg.instagram_caption.includes('#Shorts')
        ? pkg.instagram_caption
        : `${pkg.instagram_caption}\n\n#Shorts`;
    this.shortsTagsText = pkg.youtube_tags.join(', ');
    this.igCaption = pkg.instagram_caption;
    this.ttCaption = pkg.tiktok_caption;
    this.fbTitle = pkg.primary_title;
    this.fbCaption = pkg.facebook_caption;
    this.thText = pkg.threads_post ?? '';
    if (pkg.title_variants.length > 0) {
      this.titleAudit = pkg.title_variants[0];
    }
  }

  applyTemplate(tpl: ContentTemplate) {
    const hasHook = tpl.hook_template.trim().length > 0;
    const hasCap = tpl.caption_template.trim().length > 0;
    const hasTags = tpl.hashtags.trim().length > 0;
    const hasComment = tpl.first_comment_template.trim().length > 0;

    if (this.activeTarget === 'youtube') {
      if (hasHook) this.ytTitle = tpl.hook_template;
      if (hasCap) this.ytDescription = tpl.caption_template;
      if (hasTags) this.ytTagsText = tpl.hashtags;
      if (hasComment) this.ytFirstComment = tpl.first_comment_template;
    } else if (this.activeTarget === 'youtube_shorts') {
      if (hasHook) this.shortsTitle = tpl.hook_template;
      if (hasCap) this.shortsDescription = tpl.caption_template;
      if (hasTags) this.shortsTagsText = tpl.hashtags;
      if (hasComment) this.shortsFirstComment = tpl.first_comment_template;
    } else if (this.activeTarget === 'instagram') {
      if (hasCap) this.igCaption = tpl.caption_template;
      if (hasComment) this.igFirstComment = tpl.first_comment_template;
    } else if (this.activeTarget === 'tiktok') {
      if (hasCap) this.ttCaption = tpl.caption_template;
    } else if (this.activeTarget === 'facebook') {
      if (hasHook) this.fbTitle = tpl.hook_template;
      if (hasCap) this.fbCaption = tpl.caption_template;
      if (hasComment) this.fbFirstComment = tpl.first_comment_template;
    } else if (this.activeTarget === 'threads') {
      if (hasCap) this.thText = tpl.caption_template;
    }
  }

  toComposerFields(): StudioComposerFields {
    return {
      ytTitle: this.ytTitle,
      ytDescription: this.ytDescription,
      ytTagsText: this.ytTagsText,
      ytPrivacy: this.ytPrivacy,
      ytThumbPath: this.ytThumbPath,
      ytSrtPath: this.ytSrtPath,
      ytPlaylistId: this.ytPlaylistId,
      ytFirstComment: this.ytFirstComment,
      shortsTitle: this.shortsTitle,
      shortsDescription: this.shortsDescription,
      shortsTagsText: this.shortsTagsText,
      shortsRelatedVideoId: this.shortsRelatedVideoId,
      shortsFirstComment: this.shortsFirstComment,
      igCaption: this.igCaption,
      igFirstComment: this.igFirstComment,
      ttCaption: this.ttCaption,
      fbTitle: this.fbTitle,
      fbCaption: this.fbCaption,
      fbAsReel: this.fbAsReel,
      fbFirstComment: this.fbFirstComment,
      thText: this.thText,
      thAttachVideo: this.thAttachVideo,
      thTopicTag: this.thTopicTag,
      thReplyControl: this.thReplyControl,
      thIsMadeWithAi: this.thIsMadeWithAi,
      ytMadeForKids: this.ytMadeForKids,
      ytContainsSyntheticMedia: this.ytContainsSyntheticMedia,
      igIsAiGenerated: this.igIsAiGenerated,
      igIsTrialReel: this.igIsTrialReel,
      ttIsAigc: this.ttIsAigc,
    };
  }

  toPersistedFields(): StudioComposerPersistedFields {
    return {
      ...this.toComposerFields(),
      ytPrivacy: this.ytPrivacy,
      publishMediaOverrides: this.publishMediaOverrides,
      activeTarget: this.activeTarget,
      scheduleLocal: this.scheduleLocal,
      lastPublishedShortId: this.lastPublishedShortId,
    };
  }

  hydrate(fields: StudioComposerPersistedFields, preservePendingSlot = false) {
    this.publishMediaOverrides = { ...fields.publishMediaOverrides };
    const preserveTrend = preservePendingSlot && this.pendingTrendIdeaForHydration;
    if (preserveTrend) {
      this.pendingTrendIdeaForHydration = false;
    } else {
      this.activeTarget = fields.activeTarget;
      this.pendingTrendIdeaForHydration = false;
    }
    if (preservePendingSlot && this.pendingSlotForHydration) {
      this.pendingSlotForHydration = false;
    } else {
      this.scheduleLocal = fields.scheduleLocal;
      this.appliedSlotNotice = null;
      this.pendingSlotForHydration = false;
      this.activeSchedPreset = null;
    }
    if (!preserveTrend || !this.ytTitle.trim()) {
      this.ytTitle = fields.ytTitle;
    }
    this.ytDescription = fields.ytDescription;
    this.ytTagsText = fields.ytTagsText;
    this.ytPlaylistId = fields.ytPlaylistId;
    this.ytThumbPath = fields.ytThumbPath;
    this.ytSrtPath = fields.ytSrtPath;
    this.ytFirstComment = fields.ytFirstComment;
    this.ytPrivacy = fields.ytPrivacy;
    this.ytMadeForKids = Boolean(fields.ytMadeForKids);
    this.ytContainsSyntheticMedia = Boolean(fields.ytContainsSyntheticMedia);
    if (!preserveTrend || !this.shortsTitle.trim()) {
      this.shortsTitle = fields.shortsTitle;
    }
    this.shortsDescription = fields.shortsDescription;
    this.shortsTagsText = fields.shortsTagsText;
    this.shortsRelatedVideoId = fields.shortsRelatedVideoId;
    this.shortsFirstComment = fields.shortsFirstComment;
    this.lastPublishedShortId = fields.lastPublishedShortId;
    this.igCaption = fields.igCaption;
    this.igFirstComment = fields.igFirstComment;
    this.igIsAiGenerated = Boolean(fields.igIsAiGenerated);
    this.igIsTrialReel = Boolean(fields.igIsTrialReel);
    this.ttCaption = fields.ttCaption;
    this.ttIsAigc = Boolean(fields.ttIsAigc);
    this.fbTitle = fields.fbTitle;
    this.fbCaption = fields.fbCaption;
    this.fbAsReel = fields.fbAsReel;
    this.fbFirstComment = fields.fbFirstComment;
    this.thText = fields.thText;
    this.thAttachVideo = fields.thAttachVideo;
    this.thTopicTag = fields.thTopicTag;
    this.thReplyControl = fields.thReplyControl;
    this.thIsMadeWithAi = fields.thIsMadeWithAi;

    this.videoWarnings = [];
    this.specsCheckedClean = false;
    this.preflightReport = null;
    this.autoQcReport = null;
    this.titleAudit = null;
  }

  reset() {
    this.hydrate(DEFAULT_COMPOSER_PERSISTED_STATE, false);
    this.batchTargets = defaultBatchTargets();
    this.batchStaggerSeconds = 7200;
    this.copiedActive = false;
    this.runningPreflight = false;
    this.runningAutoQc = false;
  }

  clearHeavyRefs() {
    this.videoWarnings = [];
    this.titleAudit = null;
    this.preflightReport = null;
    this.autoQcReport = null;
  }
}
