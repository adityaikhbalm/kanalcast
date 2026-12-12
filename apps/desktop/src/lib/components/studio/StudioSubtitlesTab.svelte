<script lang="ts">
  import { i18n } from '../../i18n/index.svelte';
  import type { StudioProState } from '../../studio/proState.svelte';
  import Icon from '../Icon.svelte';

  interface Props {
    pro: StudioProState;
    wordCount: number;
    hasSrt: boolean;
    subtitleEditorOpen: boolean;
    renderDirty?: boolean;
    onToggleSubtitleEditor: () => void;
  }

  let {
    pro,
    wordCount,
    hasSrt,
    subtitleEditorOpen,
    renderDirty = false,
    onToggleSubtitleEditor,
  }: Props = $props();
</script>

<div class="pro-box">
  <div class="pro-body">
    <div class="pro-stack">
      <p class="sub-ux-note">{i18n.t.studio.subtitlesRenderNote}</p>

      {#if renderDirty}
        <div class="render-dirty-note" role="status">
          <Icon name="alert" size={14} />
          <span>{i18n.t.studio.renderDirtyBanner}</span>
        </div>
      {/if}

      <div class="pro-row-between">
        <div>
          <label class="studio-check">
            <input type="checkbox" bind:checked={pro.burnSubtitles} />
            <span>{i18n.t.studio.burnSubtitles}</span>
          </label>
          <p class="sub-ux-hint">{i18n.t.studio.burnSubtitlesHint}</p>
        </div>
        <div class="inline-badges">
          {#if wordCount > 0}
            <span class="tag tag-accent mono">{i18n.t.studio.wordSyncBadge}</span>
          {/if}
          <button
            type="button"
            class="btn btn-sm {subtitleEditorOpen ? 'btn-primary' : ''}"
            disabled={!hasSrt}
            onclick={onToggleSubtitleEditor}
          >
            <Icon name="sliders" size={13} />
            <span>{i18n.t.studio.editSubtitlesBtn}</span>
          </button>
        </div>
      </div>

      {#if pro.burnSubtitles}
        <label class="studio-check">
          <input type="checkbox" bind:checked={pro.karaokeSubtitles} />
          <span>{i18n.t.studio.karaokeToggleLabel}</span>
        </label>

        <div class="pro-grid-3">
          <div>
            <label class="field-label" for="pro-sub-style">{i18n.t.studio.subtitleStyleLabel}</label>
            <select id="pro-sub-style" class="select select-sm" bind:value={pro.subtitleStyle}>
              <option value="cobalt">{i18n.t.studio.styleCobalt}</option>
              <option value="karaoke">{i18n.t.studio.styleKaraokeTeal}</option>
              <option value="amber">{i18n.t.studio.styleKaraokeAmber}</option>
              <option value="box">{i18n.t.studio.styleBox}</option>
              <option value="classic">{i18n.t.studio.styleClassic}</option>
            </select>
          </div>
          <div>
            <label class="field-label" for="pro-sub-font">{i18n.t.studio.subtitleFontLabel}</label>
            <select id="pro-sub-font" class="select select-sm" bind:value={pro.subtitleFont}>
              <option value="Segoe UI">Segoe UI Bold</option>
              <option value="Arial Black">Arial Black</option>
              <option value="Impact">Impact</option>
              <option value="Montserrat">Montserrat</option>
              <option value="Poppins">Poppins</option>
            </select>
          </div>
          <div>
            <label class="field-label" for="pro-sub-pos">{i18n.t.studio.subtitlePosLabel}</label>
            <select id="pro-sub-pos" class="select select-sm" bind:value={pro.subtitlePosition}>
              <option value="bottom_safe">{i18n.t.studio.subPosBottomSafe}</option>
              <option value="middle">{i18n.t.studio.subPosMiddle}</option>
              <option value="upper_mid">{i18n.t.studio.subPosUpperMid}</option>
            </select>
          </div>
        </div>

        <div class="pro-grid-2">
          <div>
            <div class="slider-head">
              <label class="field-label" for="pro-sub-words">{i18n.t.studio.subtitleMaxWordsLabel}</label>
              <span class="mono slider-val">{pro.subtitleMaxWords}</span>
            </div>
            <input
              id="pro-sub-words"
              class="studio-range"
              type="range"
              min="1"
              max="6"
              step="1"
              bind:value={pro.subtitleMaxWords}
            />
          </div>
          <div>
            <div class="slider-head">
              <label class="field-label" for="pro-sub-size">{i18n.t.studio.subtitleSizeLabel}</label>
              <span class="mono slider-val">{pro.subtitleFontSize}px</span>
            </div>
            <input
              id="pro-sub-size"
              class="studio-range"
              type="range"
              min="42"
              max="84"
              step="2"
              bind:value={pro.subtitleFontSize}
            />
          </div>
        </div>
      {/if}

      <div class="pro-divider"></div>

      <div class="pro-grid-hook">
        <div>
          <label class="field-label" for="pro-hook-text">{i18n.t.studio.hookBannerLabel}</label>
          <input
            id="pro-hook-text"
            class="input input-sm"
            placeholder={i18n.t.studio.hookBannerPlaceholder}
            bind:value={pro.hookBannerText}
          />
        </div>
        <div>
          <label class="field-label" for="pro-hook-sec">{i18n.t.studio.hookBannerDurLabel}</label>
          <input
            id="pro-hook-sec"
            class="input input-sm mono"
            type="number"
            min="1"
            max="8"
            step="0.5"
            bind:value={pro.hookBannerSec}
            onchange={() => pro.sanitizeHookSec()}
            onblur={() => pro.sanitizeHookSec()}
          />
        </div>
      </div>

      <div>
        <label class="field-label" for="pro-outro-cta">{i18n.t.studio.outroCtaLabel}</label>
        <input
          id="pro-outro-cta"
          class="input input-sm"
          placeholder={i18n.t.studio.outroCtaPlaceholder}
          bind:value={pro.outroCtaText}
        />
      </div>
    </div>
  </div>
</div>

<style>
  .pro-box {
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    overflow: hidden;
  }

  .pro-body {
    padding: 12px 14px;
  }

  .pro-stack {
    display: flex;
    flex-direction: column;
    gap: 11px;
  }

  .pro-row-between {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
  }

  .inline-badges {
    display: inline-flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
  }

  .pro-grid-2 {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 10px;
  }

  .pro-grid-3 {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 10px;
  }

  .pro-grid-hook {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 110px;
    gap: 10px;
  }

  .slider-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 6px;
  }

  .slider-val {
    font-size: 11.5px;
    color: var(--accent);
  }

  .pro-divider {
    height: 1px;
    background: var(--border);
  }

  .sub-ux-note {
    margin: 0;
    font-size: 11.5px;
    line-height: 1.4;
    color: var(--text-secondary);
  }

  .sub-ux-hint {
    margin: 3px 0 0 22px;
    font-size: 11px;
    line-height: 1.35;
    color: var(--text-muted);
  }

  .render-dirty-note {
    display: flex;
    align-items: flex-start;
    gap: 7px;
    padding: 7px 10px;
    border-radius: var(--radius-sm);
    background: var(--amber-soft);
    border: 1px solid rgba(217, 119, 6, 0.35);
    color: var(--text-primary);
    font-size: 11.5px;
    line-height: 1.35;
  }

  @media (max-width: 720px) {
    .pro-grid-2,
    .pro-grid-3,
    .pro-grid-hook {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
