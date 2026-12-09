<script lang="ts">
  import { formatDuration, openExternalUrl } from '../../api';
  import { i18n } from '../../i18n/index.svelte';
  import { normalizePlaylistId } from '../../studioPayloads';
  import type { StudioSession } from '../../studio/studioSession.svelte';
  import type { AppConfig } from '../../types';
  import Icon from '../Icon.svelte';
  import YoutubeFeedPreviewModal from './YoutubeFeedPreviewModal.svelte';

  interface Props {
    studio: StudioSession;
    config: AppConfig | null;
  }

  let { studio, config }: Props = $props();
  let ytFeedModalOpen = $state(false);
</script>

{#snippet ytPrivacyField(selectId: string)}
  <div>
    <label class="field-label" for={selectId}>{i18n.t.studio.ytPrivacyLabel}</label>
    <select id={selectId} class="select" bind:value={studio.composer.ytPrivacy}>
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
          disabled={studio.composer.unlockingPreAudit}
          onclick={() => void studio.disablePreAuditLock()}
        >
          {i18n.t.studio.ytPrivacyDisableLockBtn}
        </button>
      </div>
    {:else if studio.composer.ytPrivacy !== 'private'}
      <div class="field-hint">{i18n.t.studio.ytPrivacyUnverifiedNote}</div>
    {/if}
  </div>
{/snippet}

{#if studio.composer.activeTarget === 'youtube'}
  <div class="form">
    <div>
      <div class="label-row">
        <label class="field-label" for="yt-title">
          {i18n.t.studio.ytTitleLabel} ({i18n.t.studio.ytTitleLimit})
        </label>
        <div class="inline-row">
          <span class="mono counter {studio.composer.ytTitle.length > 100 ? 'over' : ''}">
            {studio.composer.ytTitle.length}/100
          </span>
          {#if studio.composer.titleAudit}
            <span
              class="tag {studio.composer.titleAudit.score >= 80
                ? 'tag-emerald'
                : studio.composer.titleAudit.score >= 65
                  ? 'tag-amber'
                  : 'tag-danger'} mono"
            >
              {i18n.t.studio.ctrScoreLabel}: {studio.composer.titleAudit.score}
            </span>
          {/if}
        </div>
      </div>
      <input
        id="yt-title"
        class="input"
        bind:value={studio.composer.ytTitle}
        oninput={() => studio.runTitleLint()}
        placeholder={i18n.t.studio.ytTitlePlaceholder}
      />
      {#if studio.seo && studio.seo.title_variants.length > 1}
        <div class="variant-pills">
          {#each studio.seo.title_variants as v (v.title)}
            <button
              type="button"
              class="variant-btn"
              onclick={() => {
                studio.composer.ytTitle = v.title;
                studio.composer.titleAudit = v;
              }}
            >
              <span class="mono variant-score">{v.score}</span>
              <span>{v.title}</span>
            </button>
          {/each}
        </div>
      {/if}
      {#if studio.composer.titleAudit && studio.composer.titleAudit.warnings.length > 0}
        <div class="hint-warn">{studio.composer.titleAudit.warnings.join(' · ')}</div>
      {/if}
    </div>

    <div>
      <label class="field-label" for="yt-desc">{i18n.t.studio.ytDescLabel}</label>
      <textarea
        id="yt-desc"
        class="textarea"
        rows="6"
        placeholder={i18n.t.studio.ytDescPlaceholder}
        bind:value={studio.composer.ytDescription}
      ></textarea>
    </div>

    <div>
      <div class="label-row">
        <label class="field-label" for="yt-tags">{i18n.t.studio.ytTagsLabel}</label>
        <span class="mono counter {studio.composer.ytTagsText.length > 500 ? 'over' : ''}">
          {studio.composer.ytTagsText.length}/500
        </span>
      </div>
      <input
        id="yt-tags"
        class="input"
        placeholder={i18n.t.studio.ytTagsPlaceholder}
        bind:value={studio.composer.ytTagsText}
      />
      <div class="budget-bar" aria-hidden="true">
        <div
          class="budget-fill {studio.composer.ytTagsText.length > 500 ? 'over' : ''}"
          style:transform="scaleX({Math.min(100, Math.max(0, studio.composer.ytTagsUsagePct)) / 100})"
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
        bind:value={studio.composer.ytFirstComment}
        placeholder={i18n.t.studio.firstCommentPlaceholder}
      />
    </div>

    <div class="grid-2">
      {@render ytPrivacyField('yt-privacy')}
      <div>
        <label class="field-label" for="yt-playlist">{i18n.t.studio.ytPlaylistLabel}</label>
        <input
          id="yt-playlist"
          class="input mono"
          bind:value={studio.composer.ytPlaylistId}
          onblur={() => (studio.composer.ytPlaylistId = normalizePlaylistId(studio.composer.ytPlaylistId))}
          placeholder={i18n.t.studio.ytPlaylistPlaceholder}
        />
      </div>
    </div>

    <div class="responsive-pair-grid">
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
            bind:value={studio.composer.ytThumbPath}
            onblur={() => void studio.authorizeMediaPreview(studio.composer.ytThumbPath)}
            placeholder={i18n.t.studio.thumbPathPlaceholder}
          />
          <button type="button" class="btn btn-sm" onclick={() => void studio.browseThumb()}>
            {i18n.t.studio.pickThumbBtn}
          </button>
          {#if studio.composer.ytThumbPath.trim()}
            <button
              type="button"
              class="btn btn-sm btn-ghost"
              aria-label={i18n.t.studio.clearThumbAria}
              onclick={() => (studio.composer.ytThumbPath = '')}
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
            bind:value={studio.composer.ytSrtPath}
            placeholder={i18n.t.studio.ytSrtPlaceholder}
          />
          <button type="button" class="btn btn-sm" onclick={() => void studio.browseSrt()}>
            {i18n.t.studio.pickSrtBtn}
          </button>
          {#if studio.composer.ytSrtPath.trim()}
            <button
              type="button"
              class="btn btn-sm btn-ghost"
              aria-label={i18n.t.studio.clearSrtAria}
              onclick={() => (studio.composer.ytSrtPath = '')}
            >
              <Icon name="close" size={13} />
            </button>
          {/if}
        </div>
      </div>
    </div>

    <label class="studio-check">
      <input type="checkbox" bind:checked={studio.composer.ytContainsSyntheticMedia} />
      <span>{i18n.t.studio.ytSyntheticMediaLabel}</span>
    </label>
    <label class="studio-check">
      <input type="checkbox" bind:checked={studio.composer.ytMadeForKids} />
      <span>{i18n.t.studio.ytMadeForKidsLabel}</span>
    </label>

    <div class="yt-mobile-embedded">
      <div class="card-head mobile-prev-head">
        <span class="field-label">{i18n.t.studio.mobilePreviewHeading}</span>
        {#if studio.composer.ytTitle.length > 65}
          <span class="tag tag-amber mono">{studio.composer.ytTitle.length}/65</span>
        {/if}
      </div>
      <div class="yt-mobile-card-row">
        <div class="yt-mobile-thumb-wrap yt-mobile-thumb-side">
          {#if studio.composer.ytThumbPreviewUrl}
            <img
              src={studio.composer.ytThumbPreviewUrl}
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
          {#if studio.project?.probe?.duration_sec}
            <span class="yt-mobile-dur mono">
              {formatDuration(studio.project.probe.duration_sec)}
            </span>
          {/if}
        </div>
        <div class="yt-mobile-meta">
          <div class="yt-mobile-title {studio.composer.ytTitle.trim() ? '' : 'placeholder'}">
            {studio.composer.ytTitle.trim() || i18n.t.studio.ytTitlePlaceholder}
          </div>
          {#if studio.composer.ytTitle.length > 65}
            <div class="hint-warn">{i18n.t.studio.mobileTitleCutWarn}</div>
          {/if}
        </div>
      </div>
    </div>
  </div>
{:else if studio.composer.activeTarget === 'youtube_shorts'}
  <div class="form">
    <div class="info-note">{i18n.t.studio.shortsInfo}</div>

    <div>
      <div class="label-row">
        <label class="field-label" for="shorts-title">
          {i18n.t.studio.shortsTitleLabel} ({i18n.t.studio.ytTitleLimit})
        </label>
        <span class="mono counter {studio.composer.shortsTitle.length > 100 ? 'over' : ''}">
          {studio.composer.shortsTitle.length}/100
        </span>
      </div>
      <input
        id="shorts-title"
        class="input"
        bind:value={studio.composer.shortsTitle}
        placeholder={i18n.t.studio.ytTitlePlaceholder}
      />
    </div>

    <div>
      <label class="field-label" for="shorts-desc">{i18n.t.studio.ytDescLabel}</label>
      <textarea
        id="shorts-desc"
        class="textarea"
        rows="5"
        bind:value={studio.composer.shortsDescription}
        placeholder={i18n.t.studio.ytDescPlaceholder}
      ></textarea>
    </div>

    <div>
      <div class="label-row">
        <label class="field-label" for="shorts-tags">{i18n.t.studio.ytTagsLabel}</label>
        <span class="mono counter {studio.composer.shortsTagsText.length > 500 ? 'over' : ''}">
          {studio.composer.shortsTagsText.length}/500
        </span>
      </div>
      <input
        id="shorts-tags"
        class="input"
        placeholder={i18n.t.studio.ytTagsPlaceholder}
        bind:value={studio.composer.shortsTagsText}
      />
      <div class="budget-bar" aria-hidden="true">
        <div
          class="budget-fill {studio.composer.shortsTagsText.length > 500 ? 'over' : ''}"
          style:transform="scaleX({Math.min(100, Math.max(0, studio.composer.shortsTagsUsagePct)) / 100})"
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
          bind:value={studio.composer.shortsRelatedVideoId}
          placeholder={i18n.t.studio.shortsRelatedPlaceholder}
        />
      </div>
      {@render ytPrivacyField('shorts-privacy')}
    </div>

    <div>
      <label class="field-label" for="shorts-first-comment">
        {i18n.t.studio.firstCommentLabel}
      </label>
      <input
        id="shorts-first-comment"
        class="input"
        bind:value={studio.composer.shortsFirstComment}
        placeholder={i18n.t.studio.firstCommentPlaceholder}
      />
    </div>

    <label class="studio-check">
      <input type="checkbox" bind:checked={studio.composer.ytContainsSyntheticMedia} />
      <span>{i18n.t.studio.ytSyntheticMediaLabel}</span>
    </label>
    <label class="studio-check">
      <input type="checkbox" bind:checked={studio.composer.ytMadeForKids} />
      <span>{i18n.t.studio.ytMadeForKidsLabel}</span>
    </label>

    {#if config?.youtube_advanced_features_enabled}
      {#if studio.composer.lastPublishedShortId}
        <div class="banner banner-accent">
          <div class="inline-row">
            <Icon name="external" size={14} />
            <span>{i18n.t.studio.shortsRelatedStudioBtn}</span>
          </div>
          <button
            type="button"
            class="btn btn-sm btn-primary"
            onclick={() =>
              void openExternalUrl(
                `https://studio.youtube.com/video/${encodeURIComponent(studio.composer.lastPublishedShortId ?? '')}/edit`,
              ).catch(() => {})}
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
{:else if studio.composer.activeTarget === 'instagram'}
  <div class="form">
    <div class="info-note">{i18n.t.studio.igInfo}</div>
    <div>
      <div class="label-row">
        <label class="field-label" for="ig-cap">{i18n.t.studio.igCaptionLabel}</label>
        <span class="mono counter {studio.composer.igCaption.length > 2200 ? 'over' : ''}">
          {studio.composer.igCaption.length}/2200
        </span>
      </div>
      <textarea id="ig-cap" class="textarea" rows="7" bind:value={studio.composer.igCaption}></textarea>
    </div>
    <div>
      <label class="field-label" for="ig-first-comment">
        {i18n.t.studio.firstCommentLabel}
      </label>
      <input
        id="ig-first-comment"
        class="input"
        bind:value={studio.composer.igFirstComment}
        placeholder={i18n.t.studio.firstCommentPlaceholder}
      />
    </div>
    <label class="studio-check">
      <input type="checkbox" bind:checked={studio.composer.igIsAiGenerated} />
      <span>{i18n.t.studio.igAiGeneratedLabel}</span>
    </label>
    <label class="studio-check">
      <input type="checkbox" bind:checked={studio.composer.igIsTrialReel} />
      <span>{i18n.t.studio.igTrialReelLabel}</span>
    </label>
  </div>
{:else if studio.composer.activeTarget === 'tiktok'}
  <div class="form">
    <div class="info-note">
      <strong>{i18n.t.studio.ttModeLabel}</strong>
      <span class="mono">{config?.tiktok_post_mode ?? 'UPLOAD'}</span>.
      {i18n.t.studio.ttInfo}
    </div>
    <div>
      <div class="label-row">
        <label class="field-label" for="tt-cap">{i18n.t.studio.ttCaptionLabel}</label>
        <span class="mono counter {studio.composer.ttCaption.length > 2000 ? 'over' : ''}">
          {studio.composer.ttCaption.length}/2000
        </span>
      </div>
      <textarea id="tt-cap" class="textarea" rows="7" bind:value={studio.composer.ttCaption}></textarea>
    </div>
    <label class="studio-check">
      <input type="checkbox" bind:checked={studio.composer.ttIsAigc} />
      <span>{i18n.t.studio.ttAigcLabel}</span>
    </label>
  </div>
{:else if studio.composer.activeTarget === 'facebook'}
  <div class="form">
    <div class="info-note">{i18n.t.studio.fbInfo}</div>
    <div>
      <label class="field-label" for="fb-title">{i18n.t.studio.fbTitleLabel}</label>
      <input id="fb-title" class="input" bind:value={studio.composer.fbTitle} />
    </div>
    <div>
      <label class="field-label" for="fb-cap">{i18n.t.studio.fbDescLabel}</label>
      <textarea id="fb-cap" class="textarea" rows="6" bind:value={studio.composer.fbCaption}></textarea>
    </div>
    <div>
      <label class="field-label" for="fb-first-comment">
        {i18n.t.studio.firstCommentLabel}
      </label>
      <input
        id="fb-first-comment"
        class="input"
        bind:value={studio.composer.fbFirstComment}
        placeholder={i18n.t.studio.firstCommentPlaceholder}
      />
    </div>
    <label class="studio-check">
      <input type="checkbox" bind:checked={studio.composer.fbAsReel} />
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
          {#if studio.composer.thParts.length > 1}
            <span class="tag tag-accent mono">
              {i18n.t.studio.thChainCountPrefix} {studio.composer.thParts.length} {i18n.t.studio.thChainCountUnit}
            </span>
            <span class="mono counter {studio.composer.thAnyOver500 ? 'over' : ''}">
              {i18n.t.studio.maxShort} {studio.composer.thMaxPartLen}/500
            </span>
          {:else}
            <span class="mono counter {studio.composer.thText.length > 500 ? 'over' : ''}">
              {studio.composer.thText.length}/500
            </span>
          {/if}
        </div>
      </div>
      <textarea
        id="th-text"
        class="textarea"
        rows="6"
        placeholder={i18n.t.studio.thTextPlaceholder}
        bind:value={studio.composer.thText}
      ></textarea>
      <div class="th-chain-bar">
        <span class="field-hint">{i18n.t.studio.thChainHint}</span>
        <button type="button" class="btn btn-sm" onclick={() => studio.composer.appendThreadReply()}>
          {i18n.t.studio.thAddChainBtn}
        </button>
      </div>
    </div>
    <label class="studio-check">
      <input type="checkbox" bind:checked={studio.composer.thAttachVideo} />
      <span>{i18n.t.studio.thAttachVideo}</span>
    </label>
    <label class="studio-check">
      <input type="checkbox" bind:checked={studio.composer.thIsMadeWithAi} />
      <span>{i18n.t.studio.thMadeWithAiLabel}</span>
    </label>
    <div class="grid-2">
      <div>
        <label class="field-label" for="th-topic">{i18n.t.studio.thTopicTagLabel}</label>
        <input
          id="th-topic"
          class="input"
          placeholder={i18n.t.studio.thTopicTagPlaceholder}
          bind:value={studio.composer.thTopicTag}
        />
      </div>
      <div>
        <label class="field-label" for="th-reply">{i18n.t.studio.thReplyControlLabel}</label>
        <select id="th-reply" class="select" bind:value={studio.composer.thReplyControl}>
          <option value="everyone">{i18n.t.studio.thReplyEveryone}</option>
          <option value="accounts_you_follow">{i18n.t.studio.thReplyFollowing}</option>
          <option value="mentioned_only">{i18n.t.studio.thReplyMentioned}</option>
        </select>
      </div>
    </div>
  </div>
{/if}

<YoutubeFeedPreviewModal
  open={ytFeedModalOpen}
  title={studio.composer.ytTitle}
  thumbUrl={studio.composer.ytThumbPreviewUrl}
  durationSec={studio.project?.probe?.duration_sec ?? 600}
  onClose={() => (ytFeedModalOpen = false)}
/>

<style>
  .card-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    flex-wrap: wrap;
    gap: 10px;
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
    width: 100%;
    height: 100%;
    background: var(--accent);
    border-radius: 999px;
    transform-origin: left center;
    transition: transform 140ms ease;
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

  @media (max-width: 640px) {
    .yt-mobile-card-row {
      grid-template-columns: 1fr;
    }
  }
</style>
