<script lang="ts">
  import Icon from '../Icon.svelte';
  import StudioBatchDrawer from '../StudioBatchDrawer.svelte';
  import TemplateLibraryDrawer from '../TemplateLibraryDrawer.svelte';
  import StudioPreflightPanel from './StudioPreflightPanel.svelte';
  import YoutubeFeedPreviewModal from './YoutubeFeedPreviewModal.svelte';
  import { formatDuration } from '../../api';
  import { i18n } from '../../i18n/index.svelte';
  import type { ResolvedTargetMedia } from '../../studioWorkspace';
  import type {
    AppConfig,
    AutoQcReport,
    ClipResult,
    ContentTemplate,
    PreflightReport,
    ProjectImport,
    SeoPackage,
    StudioTarget,
    TitleScore,
  } from '../../types';

  interface Props {
    project: ProjectImport | null;
    config: AppConfig | null;
    seo: SeoPackage | null;
    studioTargets: readonly StudioTarget[];
    activeTarget: StudioTarget;
    templatesOpen: boolean;
    templates: ContentTemplate[];
    savingTemplate: boolean;
    copiedActive: boolean;
    hasActiveCopy: boolean;
    activeVideoPath: string | null;
    activeMediaInfo: ResolvedTargetMedia;
    specsCheckedClean: boolean;
    videoWarnings: string[];
    busyAction: string | null;
    busyMessage: string | null;
    aiEnhanced: boolean;
    ytTitle: string;
    ytDescription: string;
    ytTagsText: string;
    ytTagsUsagePct: number;
    ytPlaylistId: string;
    ytThumbPath: string;
    ytThumbPreviewUrl: string | null;
    ytSrtPath: string;
    ytFirstComment: string;
    ytPrivacy: 'private' | 'unlisted' | 'public';
    unlockingPreAudit: boolean;
    titleAudit: TitleScore | null;
    shortsTitle: string;
    shortsDescription: string;
    shortsTagsText: string;
    shortsTagsUsagePct: number;
    shortsRelatedVideoId: string;
    shortsFirstComment: string;
    lastPublishedShortId: string | null;
    igCaption: string;
    igFirstComment: string;
    ttCaption: string;
    fbTitle: string;
    fbCaption: string;
    fbAsReel: boolean;
    fbFirstComment: string;
    thText: string;
    thParts: string[];
    thMaxPartLen: number;
    thAnyOver500: boolean;
    thAttachVideo: boolean;
    thTopicTag: string;
    thReplyControl: string;
    thIsMadeWithAi: boolean;
    preflightReport: PreflightReport | null;
    runningPreflight: boolean;
    autoQcReport: AutoQcReport | null;
    runningAutoQc: boolean;
    renderedClips: ClipResult[];
    renderedClip: ClipResult | null;
    publishMediaOverrides: Partial<Record<StudioTarget, string>>;
    scheduleLocal: string;
    appliedSlotNotice?: string | null;
    activeSchedPreset: 'plus2h' | 'tomorrow19' | 'weekend19' | null;
    batchOpen: boolean;
    batchTargets: Record<StudioTarget, boolean>;
    batchStaggerSeconds: number;
    canPublish: boolean;
    onCopyActive: () => Promise<void> | void;
    onCheckCompliance: () => Promise<void> | void;
    onRunAiEnhance: () => Promise<void> | void;
    onSaveTemplate: (name: string) => Promise<void>;
    onApplyTemplate: (tpl: ContentTemplate) => void;
    onDeleteTemplate: (id: string) => Promise<void>;
    onRunTitleLint: () => Promise<void> | void;
    onDisablePreAuditLock: () => Promise<void> | void;
    onNormalizePlaylistId: (raw: string) => string;
    onAuthorizeMediaPreview: (path?: string | null) => Promise<void> | void;
    onBrowseThumb: () => Promise<void> | void;
    onBrowseSrt: () => Promise<void> | void;
    onOpenExternalUrl: (url: string) => Promise<void> | void;
    onAppendThreadReply: () => void;
    onGoToClipBuilder: () => void;
    onApplyQuickSchedule: (kind: 'plus2h' | 'tomorrow19' | 'weekend19') => void;
    onDispatchPublish: (immediate: boolean) => Promise<void> | void;
    onApplyCampaignPreset: () => void;
    onDispatchBatch: () => Promise<void>;
    onDispatchDripCampaign: (intervalDays: number, hourLocal: number) => Promise<void>;
    onRunPreflight: () => Promise<void> | void;
    onRunAutoQc: () => Promise<void> | void;
    onOpenSettings?: (subTab: 'accounts' | 'advanced') => void;
  }

  let {
    project,
    config,
    seo,
    studioTargets,
    activeTarget = $bindable(),
    templatesOpen = $bindable(),
    templates,
    savingTemplate,
    copiedActive,
    hasActiveCopy,
    activeVideoPath,
    activeMediaInfo,
    specsCheckedClean = $bindable(),
    videoWarnings = $bindable(),
    busyAction,
    busyMessage,
    aiEnhanced,
    ytTitle = $bindable(),
    ytDescription = $bindable(),
    ytTagsText = $bindable(),
    ytTagsUsagePct,
    ytPlaylistId = $bindable(),
    ytThumbPath = $bindable(),
    ytThumbPreviewUrl,
    ytSrtPath = $bindable(),
    ytFirstComment = $bindable(),
    ytPrivacy = $bindable(),
    unlockingPreAudit,
    titleAudit = $bindable(),
    shortsTitle = $bindable(),
    shortsDescription = $bindable(),
    shortsTagsText = $bindable(),
    shortsTagsUsagePct,
    shortsRelatedVideoId = $bindable(),
    shortsFirstComment = $bindable(),
    lastPublishedShortId,
    igCaption = $bindable(),
    igFirstComment = $bindable(),
    ttCaption = $bindable(),
    fbTitle = $bindable(),
    fbCaption = $bindable(),
    fbAsReel = $bindable(),
    fbFirstComment = $bindable(),
    thText = $bindable(),
    thParts,
    thMaxPartLen,
    thAnyOver500,
    thAttachVideo = $bindable(),
    thTopicTag = $bindable(),
    thReplyControl = $bindable(),
    thIsMadeWithAi = $bindable(),
    preflightReport,
    runningPreflight,
    autoQcReport,
    runningAutoQc,
    renderedClips,
    renderedClip = $bindable(),
    publishMediaOverrides = $bindable(),
    scheduleLocal = $bindable(),
    appliedSlotNotice = $bindable(null),
    activeSchedPreset = $bindable(),
    batchOpen = $bindable(),
    batchTargets = $bindable(),
    batchStaggerSeconds = $bindable(),
    canPublish,
    onCopyActive,
    onCheckCompliance,
    onRunAiEnhance,
    onSaveTemplate,
    onApplyTemplate,
    onDeleteTemplate,
    onRunTitleLint,
    onDisablePreAuditLock,
    onNormalizePlaylistId,
    onAuthorizeMediaPreview,
    onBrowseThumb,
    onBrowseSrt,
    onOpenExternalUrl,
    onAppendThreadReply,
    onGoToClipBuilder,
    onApplyQuickSchedule,
    onDispatchPublish,
    onApplyCampaignPreset,
    onDispatchBatch,
    onDispatchDripCampaign,
    onRunPreflight,
    onRunAutoQc,
    onOpenSettings,
  }: Props = $props();

  let ytFeedModalOpen = $state(false);
</script>

<!-- Right Column: Multi-Platform Composer (6 Targets) & SEO Optimizer -->
<div class="col">
  <section class="panel composer-panel">
    <div class="card-head">
      <h2 class="section-title">{i18n.t.studio.composerHeading}</h2>
      <div class="head-btn-row">
        <button
          type="button"
          class="btn btn-sm {templatesOpen ? 'btn-primary' : ''}"
          aria-expanded={templatesOpen}
          onclick={() => (templatesOpen = !templatesOpen)}
        >
          <Icon name="bookmark" size={14} />
          <span>{i18n.t.studio.templatesBtn}</span>
        </button>
        <button
          type="button"
          class="btn btn-sm"
          onclick={() => void onCopyActive()}
          disabled={!hasActiveCopy}
        >
          <Icon name={copiedActive ? 'check' : 'copy'} size={14} />
          <span>{copiedActive ? i18n.t.studio.copiedActiveBtn : i18n.t.studio.copyActiveBtn}</span>
        </button>
        <button
          type="button"
          class="btn btn-sm"
          onclick={() => void onCheckCompliance()}
          disabled={!activeVideoPath || (activeTarget === 'threads' && !thAttachVideo) || Boolean(busyMessage)}
        >
          <Icon name="shield" size={14} />
          <span>{i18n.t.studio.checkSpecsBtn}</span>
        </button>
        <button
          type="button"
          class="btn btn-sm"
          onclick={() => void onRunAiEnhance()}
          disabled={!project || Boolean(busyMessage)}
        >
          {busyAction === 'ai'
            ? i18n.t.studio.enhancingAiBtn
            : aiEnhanced
              ? i18n.t.studio.reEnhanceAiBtn
              : i18n.t.studio.enhanceAiBtn}
        </button>
      </div>
    </div>

    {#if templatesOpen}
      <TemplateLibraryDrawer
        {templates}
        saving={savingTemplate}
        onSaveCurrent={onSaveTemplate}
        onApply={onApplyTemplate}
        onDelete={onDeleteTemplate}
      />
    {/if}

    <div class="segmented-tabs" role="tablist" aria-label={i18n.t.studio.composerHeading}>
      {#each studioTargets as t}
        <button
          type="button"
          role="tab"
          aria-selected={activeTarget === t}
          aria-label={i18n.platformName(t)}
          class="seg-tab {activeTarget === t ? 'active' : ''}"
          onclick={() => {
            activeTarget = t;
            videoWarnings = [];
            specsCheckedClean = false;
          }}
        >
          {i18n.t.platformShort[t]}
        </button>
      {/each}
    </div>

    {#if specsCheckedClean}
      <div class="banner banner-accent" role="status">
        <div class="inline-row">
          <Icon name="check" size={15} />
          <span>{i18n.t.studio.specsOkMsg}</span>
        </div>
      </div>
    {/if}

    {#if videoWarnings.length > 0}
      <div class="banner banner-amber" role="alert">
        <div class="warn-list">
          {#each videoWarnings as w}
            <div>{w}</div>
          {/each}
        </div>
      </div>
    {/if}

    {#if activeTarget === 'youtube'}
      <div class="form">
        <div>
          <div class="label-row">
            <label class="field-label" for="yt-title">
              {i18n.t.studio.ytTitleLabel} ({i18n.t.studio.ytTitleLimit})
            </label>
            <div class="inline-row">
              <span class="mono counter {ytTitle.length > 100 ? 'over' : ''}">
                {ytTitle.length}/100
              </span>
              {#if titleAudit}
                <span
                  class="tag {titleAudit.score >= 80
                    ? 'tag-emerald'
                    : titleAudit.score >= 65
                      ? 'tag-amber'
                      : 'tag-danger'} mono"
                >
                  {i18n.t.studio.ctrScoreLabel}: {titleAudit.score}
                </span>
              {/if}
            </div>
          </div>
          <input
            id="yt-title"
            class="input"
            bind:value={ytTitle}
            oninput={() => void onRunTitleLint()}
            placeholder={i18n.t.studio.ytTitlePlaceholder}
          />
          {#if seo && seo.title_variants.length > 1}
            <div class="variant-pills">
              {#each seo.title_variants as v}
                <button
                  type="button"
                  class="variant-btn"
                  onclick={() => {
                    ytTitle = v.title;
                    titleAudit = v;
                  }}
                >
                  <span class="mono variant-score">{v.score}</span>
                  <span>{v.title}</span>
                </button>
              {/each}
            </div>
          {/if}
          {#if titleAudit && titleAudit.warnings.length > 0}
            <div class="hint-warn">{titleAudit.warnings.join(' · ')}</div>
          {/if}
        </div>

        <div>
          <label class="field-label" for="yt-desc">{i18n.t.studio.ytDescLabel}</label>
          <textarea
            id="yt-desc"
            class="textarea"
            rows="6"
            placeholder={i18n.t.studio.ytDescPlaceholder}
            bind:value={ytDescription}
          ></textarea>
        </div>

        <div>
          <div class="label-row">
            <label class="field-label" for="yt-tags">{i18n.t.studio.ytTagsLabel}</label>
            <span class="mono counter {ytTagsText.length > 500 ? 'over' : ''}">
              {ytTagsText.length}/500
            </span>
          </div>
          <input
            id="yt-tags"
            class="input"
            placeholder={i18n.t.studio.ytTagsPlaceholder}
            bind:value={ytTagsText}
          />
          <div class="budget-bar" aria-hidden="true">
            <div
              class="budget-fill {ytTagsText.length > 500 ? 'over' : ''}"
              style={`width: ${ytTagsUsagePct}%;`}
            ></div>
          </div>
        </div>

        <div>
          <label class="field-label" for="yt-first-comment">
            {i18n.t.studio.firstCommentLabel}
          </label>
          <input
            id="yt-first-comment"
            class="input"
            bind:value={ytFirstComment}
            placeholder={i18n.t.studio.firstCommentPlaceholder}
          />
        </div>

        <div class="grid-2">
          <div>
            <label class="field-label" for="yt-privacy">{i18n.t.studio.ytPrivacyLabel}</label>
            <select id="yt-privacy" class="select" bind:value={ytPrivacy}>
              <option value="private">{i18n.t.studio.ytPrivacyPrivate}</option>
              <option value="unlisted">{i18n.t.studio.ytPrivacyUnlisted}</option>
              <option value="public">{i18n.t.studio.ytPrivacyPublic}</option>
            </select>
            {#if config?.youtube_audit_locked_private}
              <div class="privacy-hint-row">
                <span class="field-hint">{i18n.t.studio.ytPrivacyAuditHint}</span>
                <button
                  type="button"
                  class="btn btn-sm"
                  disabled={unlockingPreAudit}
                  onclick={() => void onDisablePreAuditLock()}
                >
                  {i18n.t.studio.ytPrivacyDisableLockBtn}
                </button>
              </div>
            {:else if ytPrivacy !== 'private'}
              <div class="field-hint">{i18n.t.studio.ytPrivacyUnverifiedNote}</div>
            {/if}
          </div>
          <div>
            <label class="field-label" for="yt-playlist">{i18n.t.studio.ytPlaylistLabel}</label>
            <input
              id="yt-playlist"
              class="input mono"
              bind:value={ytPlaylistId}
              onblur={() => (ytPlaylistId = onNormalizePlaylistId(ytPlaylistId))}
              placeholder={i18n.t.studio.ytPlaylistPlaceholder}
            />
          </div>
        </div>

        <div class="grid-2">
          <div>
            <div class="label-row">
              <label class="field-label" for="yt-thumb">{i18n.t.studio.ytThumbLabel}</label>
              <button
                type="button"
                class="btn btn-sm btn-ghost"
                onclick={() => (ytFeedModalOpen = true)}
              >
                <Icon name="eye" size={13} />
                <span>{i18n.t.studio.ytFeedPreviewBtn}</span>
              </button>
            </div>
            <div class="input-with-btn">
              <input
                id="yt-thumb"
                class="input mono"
                bind:value={ytThumbPath}
                onblur={() => void onAuthorizeMediaPreview(ytThumbPath)}
                placeholder="thumb.jpg"
              />
              <button type="button" class="btn btn-sm" onclick={() => void onBrowseThumb()}>
                {i18n.t.studio.pickThumbBtn}
              </button>
              {#if ytThumbPath.trim()}
                <button
                  type="button"
                  class="btn btn-sm btn-ghost"
                  aria-label={i18n.t.studio.clearThumbAria}
                  onclick={() => (ytThumbPath = '')}
                >
                  <Icon name="close" size={13} />
                </button>
              {/if}
            </div>
          </div>
          <div>
            <label class="field-label" for="yt-srt">{i18n.t.studio.ytSrtLabel}</label>
            <div class="input-with-btn">
              <input
                id="yt-srt"
                class="input mono"
                bind:value={ytSrtPath}
                placeholder={i18n.t.studio.ytSrtPlaceholder}
              />
              <button type="button" class="btn btn-sm" onclick={() => void onBrowseSrt()}>
                {i18n.t.studio.pickSrtBtn}
              </button>
              {#if ytSrtPath.trim()}
                <button
                  type="button"
                  class="btn btn-sm btn-ghost"
                  aria-label={i18n.t.studio.clearSrtAria}
                  onclick={() => (ytSrtPath = '')}
                >
                  <Icon name="close" size={13} />
                </button>
              {/if}
            </div>
          </div>
        </div>

        <div class="yt-mobile-embedded">
          <div class="card-head mobile-prev-head">
            <span class="field-label">{i18n.t.studio.mobilePreviewHeading}</span>
            {#if ytTitle.length > 65}
              <span class="tag tag-amber mono">{ytTitle.length}/65</span>
            {/if}
          </div>
          <div class="yt-mobile-card-row">
            <div class="yt-mobile-thumb-wrap yt-mobile-thumb-side">
              {#if ytThumbPreviewUrl}
                <img
                  src={ytThumbPreviewUrl}
                  alt={i18n.t.studio.thumbPreviewAlt}
                  width="320"
                  height="180"
                  class="yt-mobile-thumb"
                />
              {:else}
                <div class="yt-mobile-empty">
                  <Icon name="frame" size={18} />
                  <span>{i18n.t.studio.mobilePreviewNoThumb}</span>
                </div>
              {/if}
              {#if project?.probe?.duration_sec}
                <span class="yt-mobile-dur mono">{formatDuration(project.probe.duration_sec)}</span>
              {/if}
            </div>
            <div class="yt-mobile-meta">
              <div class="yt-mobile-title {ytTitle.trim() ? '' : 'placeholder'}">
                {ytTitle.trim() || i18n.t.studio.ytTitlePlaceholder}
              </div>
              {#if ytTitle.length > 65}
                <div class="hint-warn">{i18n.t.studio.mobileTitleCutWarn}</div>
              {/if}
            </div>
          </div>
        </div>
      </div>
    {:else if activeTarget === 'youtube_shorts'}
      <div class="form">
        <div class="info-note">{i18n.t.studio.shortsInfo}</div>

        <div>
          <div class="label-row">
            <label class="field-label" for="shorts-title">
              {i18n.t.studio.shortsTitleLabel} ({i18n.t.studio.ytTitleLimit})
            </label>
            <span class="mono counter {shortsTitle.length > 100 ? 'over' : ''}">
              {shortsTitle.length}/100
            </span>
          </div>
          <input
            id="shorts-title"
            class="input"
            bind:value={shortsTitle}
            placeholder={i18n.t.studio.ytTitlePlaceholder}
          />
        </div>

        <div>
          <label class="field-label" for="shorts-desc">{i18n.t.studio.ytDescLabel}</label>
          <textarea
            id="shorts-desc"
            class="textarea"
            rows="5"
            bind:value={shortsDescription}
            placeholder={i18n.t.studio.ytDescPlaceholder}
          ></textarea>
        </div>

        <div>
          <div class="label-row">
            <label class="field-label" for="shorts-tags">{i18n.t.studio.ytTagsLabel}</label>
            <span class="mono counter {shortsTagsText.length > 500 ? 'over' : ''}">
              {shortsTagsText.length}/500
            </span>
          </div>
          <input
            id="shorts-tags"
            class="input"
            placeholder={i18n.t.studio.ytTagsPlaceholder}
            bind:value={shortsTagsText}
          />
          <div class="budget-bar" aria-hidden="true">
            <div
              class="budget-fill {shortsTagsText.length > 500 ? 'over' : ''}"
              style={`width: ${shortsTagsUsagePct}%;`}
            ></div>
          </div>
        </div>

        <div class="grid-2 shorts-meta-grid">
          <div>
            <label class="field-label" for="shorts-related">
              {i18n.t.studio.shortsRelatedLabel}
            </label>
            <input
              id="shorts-related"
              class="input mono"
              bind:value={shortsRelatedVideoId}
              placeholder={i18n.t.studio.shortsRelatedPlaceholder}
            />
          </div>
          <div>
            <label class="field-label" for="shorts-privacy">{i18n.t.studio.ytPrivacyLabel}</label>
            <select id="shorts-privacy" class="select" bind:value={ytPrivacy}>
              <option value="private">{i18n.t.studio.ytPrivacyPrivate}</option>
              <option value="unlisted">{i18n.t.studio.ytPrivacyUnlisted}</option>
              <option value="public">{i18n.t.studio.ytPrivacyPublic}</option>
            </select>
            {#if config?.youtube_audit_locked_private}
              <div class="privacy-hint-row">
                <span class="field-hint">{i18n.t.studio.ytPrivacyAuditHint}</span>
                <button
                  type="button"
                  class="btn btn-sm"
                  disabled={unlockingPreAudit}
                  onclick={() => void onDisablePreAuditLock()}
                >
                  {i18n.t.studio.ytPrivacyDisableLockBtn}
                </button>
              </div>
            {:else if ytPrivacy !== 'private'}
              <div class="field-hint">{i18n.t.studio.ytPrivacyUnverifiedNote}</div>
            {/if}
          </div>
        </div>

        <div>
          <label class="field-label" for="shorts-first-comment">
            {i18n.t.studio.firstCommentLabel}
          </label>
          <input
            id="shorts-first-comment"
            class="input"
            bind:value={shortsFirstComment}
            placeholder={i18n.t.studio.firstCommentPlaceholder}
          />
        </div>

        {#if config?.youtube_advanced_features_enabled}
          {#if lastPublishedShortId}
            <div class="banner banner-accent">
              <div class="inline-row">
                <Icon name="external" size={14} />
                <span>{i18n.t.studio.shortsRelatedStudioBtn}</span>
              </div>
              <button
                type="button"
                class="btn btn-sm btn-primary"
                onclick={() =>
                  void onOpenExternalUrl(
                    `https://studio.youtube.com/video/${encodeURIComponent(lastPublishedShortId ?? '')}/edit`,
                  )}
              >
                <Icon name="external" size={13} />
                <span>YouTube Studio</span>
              </button>
            </div>
          {/if}
        {:else}
          <div class="field-hint">{i18n.t.studio.shortsAdvancedMissingHint}</div>
        {/if}
      </div>
    {:else if activeTarget === 'instagram'}
      <div class="form">
        <div class="info-note">{i18n.t.studio.igInfo}</div>
        <div>
          <div class="label-row">
            <label class="field-label" for="ig-cap">{i18n.t.studio.igCaptionLabel}</label>
            <span class="mono counter {igCaption.length > 2200 ? 'over' : ''}">
              {igCaption.length}/2200
            </span>
          </div>
          <textarea id="ig-cap" class="textarea" rows="7" bind:value={igCaption}></textarea>
        </div>
        <div>
          <label class="field-label" for="ig-first-comment">
            {i18n.t.studio.firstCommentLabel}
          </label>
          <input
            id="ig-first-comment"
            class="input"
            bind:value={igFirstComment}
            placeholder={i18n.t.studio.firstCommentPlaceholder}
          />
        </div>
      </div>
    {:else if activeTarget === 'tiktok'}
      <div class="form">
        <div class="info-note">
          <strong>{i18n.t.studio.ttModeLabel}</strong>
          <span class="mono">{config?.tiktok_post_mode ?? 'UPLOAD'}</span>.
          {i18n.t.studio.ttInfo}
        </div>
        <div>
          <div class="label-row">
            <label class="field-label" for="tt-cap">{i18n.t.studio.ttCaptionLabel}</label>
            <span class="mono counter {ttCaption.length > 2000 ? 'over' : ''}">
              {ttCaption.length}/2000
            </span>
          </div>
          <textarea id="tt-cap" class="textarea" rows="7" bind:value={ttCaption}></textarea>
        </div>
      </div>
    {:else if activeTarget === 'facebook'}
      <div class="form">
        <div class="info-note">{i18n.t.studio.fbInfo}</div>
        <div>
          <label class="field-label" for="fb-title">{i18n.t.studio.fbTitleLabel}</label>
          <input id="fb-title" class="input" bind:value={fbTitle} />
        </div>
        <div>
          <label class="field-label" for="fb-cap">{i18n.t.studio.fbDescLabel}</label>
          <textarea id="fb-cap" class="textarea" rows="6" bind:value={fbCaption}></textarea>
        </div>
        <div>
          <label class="field-label" for="fb-first-comment">
            {i18n.t.studio.firstCommentLabel}
          </label>
          <input
            id="fb-first-comment"
            class="input"
            bind:value={fbFirstComment}
            placeholder={i18n.t.studio.firstCommentPlaceholder}
          />
        </div>
        <label class="studio-check">
          <input type="checkbox" bind:checked={fbAsReel} />
          <span>{i18n.t.studio.fbAsReel}</span>
        </label>
      </div>
    {:else}
      <div class="form">
        <div class="info-note">{i18n.t.studio.thInfo}</div>
        <div>
          <div class="label-row">
            <label class="field-label" for="th-text">{i18n.t.studio.thTextLabel}</label>
            <div class="inline-row">
              {#if thParts.length > 1}
                <span class="tag tag-accent mono">
                  {i18n.t.studio.thChainCountPrefix} {thParts.length} {i18n.t.studio.thChainCountUnit}
                </span>
                <span class="mono counter {thAnyOver500 ? 'over' : ''}">
                  {i18n.t.studio.maxShort} {thMaxPartLen}/500
                </span>
              {:else}
                <span class="mono counter {thText.length > 500 ? 'over' : ''}">
                  {thText.length}/500
                </span>
              {/if}
            </div>
          </div>
          <textarea
            id="th-text"
            class="textarea"
            rows="6"
            placeholder={i18n.t.studio.thTextPlaceholder}
            bind:value={thText}
          ></textarea>
          <div class="th-chain-bar">
            <span class="field-hint">{i18n.t.studio.thChainHint}</span>
            <button type="button" class="btn btn-sm" onclick={onAppendThreadReply}>
              {i18n.t.studio.thAddChainBtn}
            </button>
          </div>
        </div>
        <label class="studio-check">
          <input type="checkbox" bind:checked={thAttachVideo} />
          <span>{i18n.t.studio.thAttachVideo}</span>
        </label>
        <label class="studio-check">
          <input type="checkbox" bind:checked={thIsMadeWithAi} />
          <span>{i18n.t.studio.thMadeWithAiLabel}</span>
        </label>
        <div class="grid-2">
          <div>
            <label class="field-label" for="th-topic">{i18n.t.studio.thTopicTagLabel}</label>
            <input
              id="th-topic"
              class="input"
              placeholder={i18n.t.studio.thTopicTagPlaceholder}
              bind:value={thTopicTag}
            />
          </div>
          <div>
            <label class="field-label" for="th-reply">{i18n.t.studio.thReplyControlLabel}</label>
            <select id="th-reply" class="select" bind:value={thReplyControl}>
              <option value="everyone">{i18n.t.studio.thReplyEveryone}</option>
              <option value="accounts_you_follow">{i18n.t.studio.thReplyFollowing}</option>
              <option value="mentioned_only">{i18n.t.studio.thReplyMentioned}</option>
            </select>
          </div>
        </div>
      </div>
    {/if}

    {#if !(activeTarget === 'threads' && !thAttachVideo)}
      {@const masterPath = project?.master_video_path ?? project?.share_video_path ?? null}
      {@const masterName = masterPath ? (masterPath.split(/[\\/]/).pop() ?? masterPath) : null}
      {@const selectedSourceVal =
        activeMediaInfo.sourceKind === 'rendered_clip' && activeMediaInfo.clip
          ? activeMediaInfo.clip.output_path
          : activeMediaInfo.sourceKind === 'master_16x9'
            ? 'master'
            : ''}
      {@const activeFileName = activeMediaInfo.path
        ? (activeMediaInfo.path.split(/[\\/]/).pop() ?? activeMediaInfo.path)
        : null}
      <div class="publish-media-card">
        <div class="publish-media-head">
          <div class="inline-row">
            <Icon name="film" size={14} />
            <strong>{i18n.t.studio.publishMediaHeading}</strong>
          </div>
          <div class="publish-media-badges">
            {#if activeMediaInfo.path}
              <span class="tag {activeMediaInfo.isVertical ? 'tag-accent' : 'tag-neutral'} mono">
                {activeMediaInfo.isVertical
                  ? i18n.t.studio.publishMediaVerticalBadge
                  : i18n.t.studio.publishMediaMasterBadge}
              </span>
            {/if}
            {#if activeMediaInfo.clip?.face_tracked}
              <span class="tag tag-accent">Auto-Track</span>
            {/if}
            {#if activeMediaInfo.clip?.karaoke_burned}
              <span class="tag tag-neutral">Karaoke</span>
            {/if}
          </div>
        </div>

        {#if activeFileName}
          <div class="publish-media-meta mono">
            <span class="publish-media-file">{activeFileName}</span>
            {#if activeMediaInfo.clip}
              <span>
                {activeMediaInfo.clip.width}x{activeMediaInfo.clip.height} · {activeMediaInfo.clip.duration_sec.toFixed(1)}s
              </span>
            {:else if project?.probe}
              <span>
                {project.probe.width}x{project.probe.height} · {formatDuration(project.probe.duration_sec)}
              </span>
            {/if}
          </div>
        {/if}

        {#if masterPath || renderedClips.length > 0}
          <div class="publish-media-select-wrap">
            <label class="field-label" for="publish-media-select">
              {i18n.t.studio.publishMediaSourceLabel}
            </label>
            <select
              id="publish-media-select"
              class="select select-sm mono"
              value={selectedSourceVal}
              onchange={(e) => {
                const nextVal = e.currentTarget.value;
                publishMediaOverrides = { ...publishMediaOverrides, [activeTarget]: nextVal };
                const pickedClip = renderedClips.find((c) => c.output_path === nextVal);
                if (pickedClip) renderedClip = pickedClip;
                videoWarnings = [];
                specsCheckedClean = false;
              }}
            >
              {#if masterName}
                <option value="master">
                  {i18n.t.studio.publishMediaMasterOption} ({masterName}{project?.probe
                    ? ` · ${project.probe.width}x${project.probe.height}`
                    : ''})
                </option>
              {/if}
              {#each renderedClips as clip (clip.output_path)}
                {@const cname = clip.output_path.split(/[\\/]/).pop() ?? clip.output_path}
                <option value={clip.output_path}>
                  {i18n.t.studio.publishMediaClipOption}: {cname} ({clip.duration_sec.toFixed(1)}s{clip.face_tracked
                    ? ' · Auto-Track'
                    : ''})
                </option>
              {/each}
            </select>
          </div>
        {:else}
          <p class="publish-media-empty">{i18n.t.studio.publishMediaNoVideoWarn}</p>
        {/if}

        {#if activeMediaInfo.needsVerticalWarning}
          <div class="publish-media-warn" role="status">
            <span>{i18n.t.studio.publishMediaVerticalWarn}</span>
            <button type="button" class="btn btn-sm" onclick={onGoToClipBuilder}>
              <Icon name="scissors" size={12} />
              <span>{i18n.t.studio.publishMediaGoClipBtn}</span>
            </button>
          </div>
        {/if}
      </div>
    {/if}

    <StudioPreflightPanel
      {preflightReport}
      {runningPreflight}
      {autoQcReport}
      {runningAutoQc}
      hasActiveVideo={Boolean(activeVideoPath)}
      {onRunPreflight}
      {onRunAutoQc}
      {onOpenSettings}
    />

    <div class="publish-bar">
      <div class="sched-field">
        <label class="field-label" for="sched-time">{i18n.t.studio.scheduleTimeLabel}</label>
        <input
          id="sched-time"
          class="input mono"
          type="datetime-local"
          bind:value={scheduleLocal}
          oninput={() => {
            activeSchedPreset = null;
            appliedSlotNotice = null;
          }}
        />
        <div class="sched-presets">
          <button
            type="button"
            class="sched-chip {activeSchedPreset === 'plus2h' ? 'active' : ''}"
            aria-pressed={activeSchedPreset === 'plus2h'}
            onclick={() => onApplyQuickSchedule('plus2h')}
          >
            {i18n.t.studio.quickPlus2h}
          </button>
          <button
            type="button"
            class="sched-chip {activeSchedPreset === 'tomorrow19' ? 'active' : ''}"
            aria-pressed={activeSchedPreset === 'tomorrow19'}
            onclick={() => onApplyQuickSchedule('tomorrow19')}
          >
            {i18n.t.studio.quickTomorrow19}
          </button>
          <button
            type="button"
            class="sched-chip {activeSchedPreset === 'weekend19' ? 'active' : ''}"
            aria-pressed={activeSchedPreset === 'weekend19'}
            onclick={() => onApplyQuickSchedule('weekend19')}
          >
            {i18n.t.studio.quickWeekend19}
          </button>
        </div>
      </div>
      <div class="pub-btns">
        <button
          type="button"
          class="btn"
          aria-expanded={batchOpen}
          onclick={() => (batchOpen = !batchOpen)}
        >
          <span>{i18n.t.studio.batchToggleBtn}</span>
        </button>
        <button
          type="button"
          class="btn btn-amber"
          onclick={() => void onDispatchPublish(false)}
          disabled={!canPublish || Boolean(busyMessage)}
        >
          <Icon name="clock" size={14} />
          <span>{i18n.t.studio.scheduleBtn}</span>
        </button>
        <button
          type="button"
          class="btn btn-primary"
          onclick={() => void onDispatchPublish(true)}
          disabled={!canPublish || Boolean(busyMessage)}
        >
          <Icon name="send" size={14} />
          <span>{i18n.t.studio.publishNowBtn}</span>
        </button>
      </div>
    </div>

    {#if batchOpen}
      <StudioBatchDrawer
        targets={studioTargets}
        selected={batchTargets}
        staggerSeconds={batchStaggerSeconds}
        renderedClipCount={renderedClips.length}
        disabled={Boolean(busyMessage)}
        onToggleTarget={(t, checked) => {
          batchTargets[t] = checked;
        }}
        onStaggerChange={(sec) => {
          batchStaggerSeconds = sec;
        }}
        onApplyCampaignPreset={onApplyCampaignPreset}
        onDispatch={onDispatchBatch}
        onDispatchDrip={onDispatchDripCampaign}
      />
    {/if}
  </section>

  <YoutubeFeedPreviewModal
    open={ytFeedModalOpen}
    title={ytTitle}
    thumbUrl={ytThumbPreviewUrl}
    durationSec={project?.probe?.duration_sec ?? 600}
    onClose={() => (ytFeedModalOpen = false)}
  />
</div>

<style>
  .col {
    display: flex;
    flex-direction: column;
    gap: 14px;
    min-width: 0;
  }

  .card-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    flex-wrap: wrap;
    gap: 10px;
    margin-bottom: 14px;
  }

  .head-btn-row {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .inline-row {
    display: inline-flex;
    align-items: center;
    gap: 7px;
  }

  .composer-panel {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .composer-panel .card-head {
    margin-bottom: 0;
  }

  .segmented-tabs {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 5px;
    padding: 5px;
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    border: 1px solid var(--border);
  }

  .seg-tab {
    min-height: 36px;
    padding: 6px 8px;
    border: 1px solid transparent;
    background: transparent;
    border-radius: var(--radius-sm);
    font-size: 12px;
    font-weight: 600;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    transition: background-color 140ms ease, color 140ms ease, border-color 140ms ease;
  }

  .seg-tab:hover {
    color: var(--text);
  }

  .seg-tab.active {
    background: var(--accent);
    color: var(--accent-ink);
    font-weight: 700;
  }

  .warn-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 12.5px;
  }

  .form {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .counter {
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .counter.over {
    color: var(--danger);
    font-weight: 700;
  }

  .budget-bar {
    height: 4px;
    margin-top: 6px;
    border-radius: 999px;
    background: var(--bg-inset);
    overflow: hidden;
  }

  .budget-fill {
    height: 100%;
    background: var(--accent);
    border-radius: 999px;
    transition: width 140ms ease;
  }

  .budget-fill.over {
    background: var(--danger);
  }

  .variant-pills {
    display: flex;
    flex-direction: column;
    gap: 5px;
    margin-top: 7px;
  }

  .variant-btn {
    display: flex;
    align-items: center;
    gap: 8px;
    text-align: left;
    padding: 7px 10px;
    background: var(--bg-inset);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    font-size: 12.5px;
    color: var(--text-secondary);
    transition: border-color 140ms ease, color 140ms ease;
  }

  .variant-btn:hover {
    color: var(--text);
    border-color: var(--accent);
  }

  .variant-score {
    font-size: 11px;
    font-weight: 700;
    color: var(--accent);
    background: var(--accent-soft);
    padding: 2px 6px;
    border-radius: 4px;
  }

  .hint-warn {
    margin-top: 5px;
    font-size: 12px;
    color: var(--amber);
  }

  .mobile-prev-head {
    margin-bottom: 10px;
  }

  .yt-mobile-embedded {
    padding-top: 8px;
    border-top: 1px solid var(--border);
  }

  .yt-mobile-card-row {
    display: grid;
    grid-template-columns: 200px minmax(0, 1fr);
    gap: 12px;
    align-items: start;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    overflow: hidden;
  }

  .yt-mobile-thumb-side {
    width: 100%;
  }

  .yt-mobile-thumb-wrap {
    position: relative;
    width: 100%;
    aspect-ratio: 16 / 9;
    background: var(--bg-canvas);
    overflow: hidden;
  }

  .yt-mobile-thumb {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .yt-mobile-empty {
    width: 100%;
    height: 100%;
    padding: 12px;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 6px;
    text-align: center;
    font-size: 12px;
    color: var(--text-muted);
  }

  .yt-mobile-dur {
    position: absolute;
    right: 6px;
    bottom: 6px;
    padding: 2px 5px;
    border-radius: 4px;
    background: rgba(11, 13, 18, 0.86);
    color: #f4f6fa;
    font-size: 11px;
    font-weight: 600;
  }

  .yt-mobile-meta {
    padding: 9px 11px;
  }

  .yt-mobile-title {
    font-size: 13px;
    font-weight: 700;
    line-height: 1.35;
    color: var(--text);
    display: -webkit-box;
    line-clamp: 2;
    -webkit-line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    overflow-wrap: anywhere;
  }

  .yt-mobile-title.placeholder {
    color: var(--text-muted);
    font-weight: 500;
  }

  .th-chain-bar {
    margin-top: 6px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
  }

  .field-hint {
    margin-top: 6px;
    font-size: 12px;
    color: var(--text-muted);
    line-height: 1.45;
  }

  .privacy-hint-row {
    margin-top: 6px;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }

  .privacy-hint-row .field-hint {
    margin-top: 0;
    color: var(--amber);
    flex: 1 1 200px;
  }

  .info-note {
    padding: 10px 12px;
    background: var(--bg-inset);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    font-size: 12.5px;
    color: var(--text-secondary);
    line-height: 1.5;
  }

  .shorts-meta-grid {
    align-items: end;
  }

  .publish-media-card {
    padding: 12px 13px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border-strong);
    background: var(--bg-inset);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .publish-media-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
    font-size: 13px;
  }

  .publish-media-badges {
    display: inline-flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
  }

  .publish-media-meta {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .publish-media-file {
    color: var(--text);
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 100%;
  }

  .publish-media-select-wrap {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .publish-media-empty {
    margin: 0;
    font-size: 12px;
    color: var(--text-muted);
  }

  .publish-media-warn {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
    padding: 8px 10px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--amber-border);
    background: var(--amber-soft);
    color: var(--text);
    font-size: 12px;
    line-height: 1.45;
  }

  .publish-bar {
    padding-top: 14px;
    border-top: 1px solid var(--border);
    display: flex;
    justify-content: space-between;
    align-items: flex-end;
    flex-wrap: wrap;
    gap: 12px;
  }

  .sched-field {
    flex: 1 1 200px;
    min-width: 0;
  }

  .sched-presets {
    margin-top: 6px;
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .sched-chip {
    min-height: 28px;
    padding: 3px 9px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border);
    background: var(--bg-inset);
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 600;
  }

  .sched-chip:hover {
    border-color: var(--accent);
    color: var(--text);
  }

  .sched-chip.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent);
  }

  .pub-btns {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  @media (max-width: 1480px) {
    .segmented-tabs {
      grid-template-columns: repeat(3, minmax(0, 1fr));
    }
  }

  @media (max-width: 640px) {
    .segmented-tabs {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
    .seg-tab,
    .sched-chip {
      min-height: 44px;
    }
    .yt-mobile-card-row {
      grid-template-columns: 1fr;
    }
  }
</style>
