<script lang="ts">
  import Icon from '../Icon.svelte';
  import { i18n } from '../../i18n/index.svelte';
  import {
    ALL_WORLD_TIMEZONES,
    CONTENT_LANGUAGES,
    INDONESIA_TIMEZONES,
    INDONESIA_TZ_IDS,
  } from '../../settingsConfig';
  import type { AppConfig } from '../../types';

  interface Props {
    draft: AppConfig;
    onDetectTimezone: () => void;
  }

  let { draft = $bindable(), onDetectTimezone }: Props = $props();
</script>

<section class="panel">
  <div class="panel-head-row">
    <div>
      <h2 class="section-title">{i18n.t.settings.brandHeading}</h2>
      <p class="sub-note">{i18n.t.settings.brandDesc}</p>
    </div>
  </div>

  <div class="form">
    <div class="grid-2">
      <div>
        <label class="field-label" for="cfg-def-lang">{i18n.t.settings.contentLangLabel}</label>
        <select id="cfg-def-lang" class="select" bind:value={draft.default_language}>
          {#each CONTENT_LANGUAGES as lang}
            <option value={lang.code}>{lang.label}</option>
          {/each}
        </select>
      </div>
      <div>
        <label class="field-label" for="cfg-tz">{i18n.t.settings.timezoneLabel}</label>
        <div class="input-with-btn">
          <select id="cfg-tz" class="select mono" bind:value={draft.timezone}>
            <optgroup label={i18n.t.settings.tzGroupIndonesia}>
              {#each INDONESIA_TIMEZONES as tz}
                <option value={tz.id}>{tz.label}</option>
              {/each}
            </optgroup>
            {#if draft.timezone && !INDONESIA_TZ_IDS.has(draft.timezone) && !ALL_WORLD_TIMEZONES.includes(draft.timezone)}
              <option value={draft.timezone}>{draft.timezone}</option>
            {/if}
            <optgroup label={i18n.t.settings.tzGroupAll}>
              {#each ALL_WORLD_TIMEZONES as tz}
                <option value={tz}>{tz}</option>
              {/each}
            </optgroup>
          </select>
          <button type="button" class="btn btn-sm" onclick={onDetectTimezone}>
            <Icon name="clock" size={12} />
            <span>{i18n.t.settings.tzDetectBtn}</span>
          </button>
        </div>
      </div>
    </div>

    <div>
      <label class="field-label" for="cfg-brand-footer">
        {i18n.t.settings.brandFooterLabel}
      </label>
      <textarea
        id="cfg-brand-footer"
        class="textarea"
        rows="4"
        bind:value={draft.brand_youtube_footer}
        placeholder={i18n.t.settings.brandFooterPlaceholder}
      ></textarea>
    </div>

    <div class="grid-2">
      <div>
        <label class="field-label" for="cfg-brand-tags">
          {i18n.t.settings.brandTagsLabel}
        </label>
        <input
          id="cfg-brand-tags"
          class="input"
          bind:value={draft.brand_default_tags}
          placeholder={i18n.t.settings.brandTagsPlaceholder}
        />
      </div>
      <div>
        <label class="field-label" for="cfg-brand-cta">
          {i18n.t.settings.brandCtaLabel}
        </label>
        <input
          id="cfg-brand-cta"
          class="input"
          bind:value={draft.brand_short_cta}
          placeholder={i18n.t.settings.brandCtaPlaceholder}
        />
      </div>
    </div>

    <div>
      <label class="field-label" for="cfg-brand-tone">
        {i18n.t.settings.brandAiToneLabel}
      </label>
      <textarea
        id="cfg-brand-tone"
        class="textarea"
        rows="3"
        bind:value={draft.brand_ai_instructions}
        placeholder={i18n.t.settings.brandAiTonePlaceholder}
      ></textarea>
    </div>
  </div>
</section>

<style>
  .panel-head-row {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    flex-wrap: wrap;
    gap: 10px 14px;
    margin-bottom: 14px;
  }

  .panel-head-row > div {
    flex: 1 1 200px;
    min-width: 0;
  }

  .sub-note {
    margin: 4px 0 0 0;
    color: var(--text-muted);
    font-size: 12.5px;
    line-height: 1.45;
  }

  .input-with-btn .select {
    flex: 1;
    min-width: 0;
  }

  .form {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
</style>
