<script lang="ts">
  import { i18n } from '../i18n/index.svelte';
  import type { EncoderCapabilities, VerticalCropMode } from '../types';
  import Icon from './Icon.svelte';

  type ProTab = 'subtitle' | 'audio' | 'brand' | 'export';

  interface Props {
    cropMode: VerticalCropMode;
    burnSubtitles: boolean;
    karaokeSubtitles: boolean;
    subtitleStyle: string;
    subtitleFont: string;
    subtitlePosition: string;
    subtitleFontSize: number;
    subtitleMaxWords: number;
    hookBannerText: string;
    hookBannerSec: number;
    outroCtaText: string;
    wordCount: number;
    hasSrt: boolean;
    removeSilence: boolean;
    silenceThresholdDb: number;
    silenceMinSec: number;
    voiceEnhance: boolean;
    bgmPath: string;
    bgmVolume: number;
    targetLufs: number;
    showProgressBar: boolean;
    watermarkPath: string;
    watermarkOpacity: number;
    watermarkPosition: string;
    splitFaceZoom: number;
    splitFaceX: number;
    splitFaceY: number;
    outputFps: number;
    hwEncoder: string;
    encoderCaps: EncoderCapabilities | null;
    subtitleEditorOpen: boolean;
    mode?: 'all' | 'subtitles' | 'audio_brand_export';
    onToggleSubtitleEditor: () => void;
    onPickBgm: () => void;
    onPickWatermark: () => void;
  }

  let {
    cropMode,
    burnSubtitles = $bindable(),
    karaokeSubtitles = $bindable(),
    subtitleStyle = $bindable(),
    subtitleFont = $bindable(),
    subtitlePosition = $bindable(),
    subtitleFontSize = $bindable(),
    subtitleMaxWords = $bindable(),
    hookBannerText = $bindable(),
    hookBannerSec = $bindable(),
    outroCtaText = $bindable(),
    wordCount,
    hasSrt,
    removeSilence = $bindable(),
    silenceThresholdDb = $bindable(),
    silenceMinSec = $bindable(),
    voiceEnhance = $bindable(),
    bgmPath = $bindable(),
    bgmVolume = $bindable(),
    targetLufs = $bindable(),
    showProgressBar = $bindable(),
    watermarkPath = $bindable(),
    watermarkOpacity = $bindable(),
    watermarkPosition = $bindable(),
    splitFaceZoom = $bindable(),
    splitFaceX = $bindable(),
    splitFaceY = $bindable(),
    outputFps = $bindable(),
    hwEncoder = $bindable(),
    encoderCaps,
    subtitleEditorOpen,
    mode = 'all',
    onToggleSubtitleEditor,
    onPickBgm,
    onPickWatermark,
  }: Props = $props();

  let activeTab = $state<ProTab>('subtitle');
  let effectiveTab = $derived<ProTab>(
    mode === 'subtitles'
      ? 'subtitle'
      : mode === 'audio_brand_export' && activeTab === 'subtitle'
        ? 'audio'
        : activeTab,
  );
  let isSplitMode = $derived(cropMode === 'split_top_face' || cropMode === 'split_top_screen');

  function applySplitPreset(x: number, y: number, zoom: number) {
    splitFaceX = x;
    splitFaceY = y;
    splitFaceZoom = zoom;
  }
</script>

<div class="pro-box {mode !== 'all' ? 'embedded' : ''}">
  {#if mode !== 'subtitles'}
    <div class="pro-head">
      <div class="pro-tabs" role="tablist" aria-label={i18n.t.studio.proToolsTitle}>
        {#if mode === 'all'}
          <button
            type="button"
            role="tab"
            aria-selected={effectiveTab === 'subtitle'}
            class="pro-tab {effectiveTab === 'subtitle' ? 'active' : ''}"
            onclick={() => (activeTab = 'subtitle')}
          >
            {i18n.t.studio.proTabSubtitle}
          </button>
        {/if}
        <button
          type="button"
          role="tab"
          aria-selected={effectiveTab === 'audio'}
          class="pro-tab {effectiveTab === 'audio' ? 'active' : ''}"
          onclick={() => (activeTab = 'audio')}
        >
          {i18n.t.studio.proTabAudio}
          {#if removeSilence || voiceEnhance || bgmPath.trim()}
            <span class="tab-dot" aria-hidden="true"></span>
          {/if}
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={effectiveTab === 'brand'}
          class="pro-tab {effectiveTab === 'brand' ? 'active' : ''}"
          onclick={() => (activeTab = 'brand')}
        >
          {i18n.t.studio.proTabBrand}
          {#if isSplitMode || showProgressBar || watermarkPath.trim()}
            <span class="tab-dot" aria-hidden="true"></span>
          {/if}
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={effectiveTab === 'export'}
          class="pro-tab {effectiveTab === 'export' ? 'active' : ''}"
          onclick={() => (activeTab = 'export')}
        >
          {i18n.t.studio.proTabExport}
        </button>
      </div>
    </div>
  {/if}

  <div class="pro-body">
    {#if effectiveTab === 'subtitle'}
      <div class="pro-stack">
        <div class="pro-row-between">
          <label class="studio-check">
            <input type="checkbox" bind:checked={burnSubtitles} />
            <span>{i18n.t.studio.burnSubtitles}</span>
          </label>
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

        {#if burnSubtitles}
          <label class="studio-check">
            <input type="checkbox" bind:checked={karaokeSubtitles} />
            <span>{i18n.t.studio.karaokeToggleLabel}</span>
          </label>

          <div class="pro-grid-3">
            <div>
              <label class="field-label" for="pro-sub-style">{i18n.t.studio.subtitleStyleLabel}</label>
              <select id="pro-sub-style" class="select select-sm" bind:value={subtitleStyle}>
                <option value="cobalt">{i18n.t.studio.styleCobalt}</option>
                <option value="karaoke">{i18n.t.studio.styleKaraokeTeal}</option>
                <option value="amber">{i18n.t.studio.styleKaraokeAmber}</option>
                <option value="box">{i18n.t.studio.styleBox}</option>
                <option value="classic">{i18n.t.studio.styleClassic}</option>
              </select>
            </div>
            <div>
              <label class="field-label" for="pro-sub-font">{i18n.t.studio.subtitleFontLabel}</label>
              <select id="pro-sub-font" class="select select-sm" bind:value={subtitleFont}>
                <option value="Segoe UI">Segoe UI Bold</option>
                <option value="Arial Black">Arial Black</option>
                <option value="Impact">Impact</option>
                <option value="Montserrat">Montserrat</option>
                <option value="Poppins">Poppins</option>
              </select>
            </div>
            <div>
              <label class="field-label" for="pro-sub-pos">{i18n.t.studio.subtitlePosLabel}</label>
              <select id="pro-sub-pos" class="select select-sm" bind:value={subtitlePosition}>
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
                <span class="mono slider-val">{subtitleMaxWords}</span>
              </div>
              <input
                id="pro-sub-words"
                class="studio-range"
                type="range"
                min="1"
                max="6"
                step="1"
                bind:value={subtitleMaxWords}
              />
            </div>
            <div>
              <div class="slider-head">
                <label class="field-label" for="pro-sub-size">{i18n.t.studio.subtitleSizeLabel}</label>
                <span class="mono slider-val">{subtitleFontSize}px</span>
              </div>
              <input
                id="pro-sub-size"
                class="studio-range"
                type="range"
                min="42"
                max="84"
                step="2"
                bind:value={subtitleFontSize}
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
              bind:value={hookBannerText}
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
              bind:value={hookBannerSec}
            />
          </div>
        </div>

        <div>
          <label class="field-label" for="pro-outro-cta">{i18n.t.studio.outroCtaLabel}</label>
          <input
            id="pro-outro-cta"
            class="input input-sm"
            placeholder={i18n.t.studio.outroCtaPlaceholder}
            bind:value={outroCtaText}
          />
        </div>
      </div>
    {:else if effectiveTab === 'audio'}
      <div class="pro-stack">
        <div class="toggle-card">
          <label class="studio-check">
            <input type="checkbox" bind:checked={removeSilence} />
            <span><strong>{i18n.t.studio.removeSilenceLabel}</strong></span>
          </label>
          <p class="pro-hint">{i18n.t.studio.removeSilenceHint}</p>
          {#if removeSilence}
            <div class="pro-grid-2">
              <div>
                <div class="slider-head">
                  <label class="field-label" for="pro-sil-db">{i18n.t.studio.silenceThresholdLabel}</label>
                  <span class="mono slider-val">{silenceThresholdDb} dB</span>
                </div>
                <input
                  id="pro-sil-db"
                  class="studio-range"
                  type="range"
                  min="-50"
                  max="-22"
                  step="1"
                  bind:value={silenceThresholdDb}
                />
              </div>
              <div>
                <div class="slider-head">
                  <label class="field-label" for="pro-sil-min">{i18n.t.studio.silenceMinSecLabel}</label>
                  <span class="mono slider-val">{silenceMinSec.toFixed(2)}s</span>
                </div>
                <input
                  id="pro-sil-min"
                  class="studio-range"
                  type="range"
                  min="0.3"
                  max="2.0"
                  step="0.05"
                  bind:value={silenceMinSec}
                />
              </div>
            </div>
          {/if}
        </div>

        <div class="toggle-card">
          <label class="studio-check">
            <input type="checkbox" bind:checked={voiceEnhance} />
            <span><strong>{i18n.t.studio.voiceEnhanceLabel}</strong></span>
          </label>
          <p class="pro-hint">{i18n.t.studio.voiceEnhanceHint}</p>
        </div>

        <div>
          <label class="field-label" for="pro-bgm-path">{i18n.t.studio.bgmLabel}</label>
          <div class="path-row">
            <input
              id="pro-bgm-path"
              class="input input-sm mono"
              placeholder={i18n.t.studio.bgmPlaceholder}
              bind:value={bgmPath}
            />
            <button type="button" class="btn btn-sm" onclick={onPickBgm}>
              {i18n.t.studio.bgmPickBtn}
            </button>
            {#if bgmPath.trim()}
              <button
                type="button"
                class="btn btn-sm btn-ghost"
                aria-label={i18n.t.studio.clearBgmAria}
                onclick={() => (bgmPath = '')}
              >
                <Icon name="close" size={13} />
              </button>
            {/if}
          </div>
        </div>

        <div class="pro-grid-2">
          <div>
            <div class="slider-head">
              <label class="field-label" for="pro-bgm-vol">{i18n.t.studio.bgmVolumeLabel}</label>
              <span class="mono slider-val">{Math.round(bgmVolume * 100)}%</span>
            </div>
            <input
              id="pro-bgm-vol"
              class="studio-range"
              type="range"
              min="0.05"
              max="0.60"
              step="0.01"
              disabled={!bgmPath.trim()}
              bind:value={bgmVolume}
            />
          </div>
          <div>
            <div class="slider-head">
              <label class="field-label" for="pro-lufs">{i18n.t.studio.targetLufsLabel}</label>
              <span class="mono slider-val">{targetLufs.toFixed(0)} LUFS</span>
            </div>
            <input
              id="pro-lufs"
              class="studio-range"
              type="range"
              min="-18"
              max="-11"
              step="1"
              bind:value={targetLufs}
            />
          </div>
        </div>
      </div>
    {:else if effectiveTab === 'brand'}
      <div class="pro-stack">
        {#if isSplitMode}
          <div class="toggle-card">
            <strong class="sub-section-title">{i18n.t.studio.splitControlsTitle}</strong>
            <div class="preset-pills">
              <button type="button" class="btn btn-sm" onclick={() => applySplitPreset(0, 0, 1.5)}>
                {i18n.t.studio.splitPresetCenter}
              </button>
              <button type="button" class="btn btn-sm" onclick={() => applySplitPreset(0.85, 0.85, 2.4)}>
                {i18n.t.studio.splitPresetBotRight}
              </button>
              <button type="button" class="btn btn-sm" onclick={() => applySplitPreset(-0.85, 0.85, 2.4)}>
                {i18n.t.studio.splitPresetBotLeft}
              </button>
              <button type="button" class="btn btn-sm" onclick={() => applySplitPreset(0.85, -0.85, 2.4)}>
                {i18n.t.studio.splitPresetTopRight}
              </button>
            </div>
            <div class="pro-grid-3">
              <div>
                <div class="slider-head">
                  <label class="field-label" for="pro-sp-zoom">{i18n.t.studio.splitZoomLabel}</label>
                  <span class="mono slider-val">{splitFaceZoom.toFixed(1)}x</span>
                </div>
                <input
                  id="pro-sp-zoom"
                  class="studio-range"
                  type="range"
                  min="1.0"
                  max="3.2"
                  step="0.1"
                  bind:value={splitFaceZoom}
                />
              </div>
              <div>
                <div class="slider-head">
                  <label class="field-label" for="pro-sp-x">{i18n.t.studio.splitXLabel}</label>
                  <span class="mono slider-val">{Math.round(splitFaceX * 100)}%</span>
                </div>
                <input
                  id="pro-sp-x"
                  class="studio-range"
                  type="range"
                  min="-1"
                  max="1"
                  step="0.05"
                  bind:value={splitFaceX}
                />
              </div>
              <div>
                <div class="slider-head">
                  <label class="field-label" for="pro-sp-y">{i18n.t.studio.splitYLabel}</label>
                  <span class="mono slider-val">{Math.round(splitFaceY * 100)}%</span>
                </div>
                <input
                  id="pro-sp-y"
                  class="studio-range"
                  type="range"
                  min="-1"
                  max="1"
                  step="0.05"
                  bind:value={splitFaceY}
                />
              </div>
            </div>
          </div>
        {/if}

        <label class="studio-check">
          <input type="checkbox" bind:checked={showProgressBar} />
          <span>{i18n.t.studio.progressBarLabel}</span>
        </label>

        <div>
          <label class="field-label" for="pro-wm-path">{i18n.t.studio.watermarkLabel}</label>
          <div class="path-row">
            <input
              id="pro-wm-path"
              class="input input-sm mono"
              placeholder={i18n.t.studio.watermarkPlaceholder}
              bind:value={watermarkPath}
            />
            <button type="button" class="btn btn-sm" onclick={onPickWatermark}>
              {i18n.t.studio.watermarkPickBtn}
            </button>
            {#if watermarkPath.trim()}
              <button
                type="button"
                class="btn btn-sm btn-ghost"
                aria-label={i18n.t.studio.clearWatermarkAria}
                onclick={() => (watermarkPath = '')}
              >
                <Icon name="close" size={13} />
              </button>
            {/if}
          </div>
        </div>

        <div class="pro-grid-2">
          <div>
            <div class="slider-head">
              <label class="field-label" for="pro-wm-op">{i18n.t.studio.watermarkOpacityLabel}</label>
              <span class="mono slider-val">{Math.round(watermarkOpacity * 100)}%</span>
            </div>
            <input
              id="pro-wm-op"
              class="studio-range"
              type="range"
              min="0.15"
              max="1.0"
              step="0.05"
              disabled={!watermarkPath.trim()}
              bind:value={watermarkOpacity}
            />
          </div>
          <div>
            <label class="field-label" for="pro-wm-pos">{i18n.t.studio.watermarkPosLabel}</label>
            <select
              id="pro-wm-pos"
              class="select select-sm"
              disabled={!watermarkPath.trim()}
              bind:value={watermarkPosition}
            >
              <option value="top_right">{i18n.t.studio.wmTopRight}</option>
              <option value="top_left">{i18n.t.studio.wmTopLeft}</option>
              <option value="bottom_left">{i18n.t.studio.wmBottomLeft}</option>
            </select>
          </div>
        </div>
      </div>
    {:else}
      <div class="pro-stack">
        <div class="pro-grid-2">
          <div>
            <label class="field-label" for="pro-fps">{i18n.t.studio.outputFpsLabel}</label>
            <select id="pro-fps" class="select select-sm" bind:value={outputFps}>
              <option value={30}>{i18n.t.studio.fps30}</option>
              <option value={60}>{i18n.t.studio.fps60}</option>
              <option value={0}>{i18n.t.studio.fpsSource}</option>
            </select>
          </div>
          <div>
            <label class="field-label" for="pro-enc">{i18n.t.studio.hwEncoderLabel}</label>
            <select id="pro-enc" class="select select-sm" bind:value={hwEncoder}>
              <option value="auto">{i18n.t.studio.encAuto}</option>
              <option value="cpu">{i18n.t.studio.encCpu}</option>
              <option value="nvenc">{i18n.t.studio.encNvenc}</option>
              <option value="qsv">{i18n.t.studio.encQsv}</option>
              <option value="amf">{i18n.t.studio.encAmf}</option>
            </select>
          </div>
        </div>

        {#if encoderCaps && encoderCaps.available.length > 0}
          <div class="enc-row">
            <span class="pro-hint">{i18n.t.studio.encDetectedPrefix}</span>
            {#each encoderCaps.available as enc}
              <span class="tag {enc === encoderCaps.recommended ? 'tag-accent' : 'tag-neutral'} mono">
                {enc.toUpperCase()}
              </span>
            {/each}
          </div>
        {/if}
      </div>
    {/if}
  </div>
</div>

<style>
  .pro-box {
    margin-top: 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    overflow: hidden;
  }

  .pro-box.embedded {
    margin-top: 0;
  }

  .pro-head {
    padding: 8px 10px 0;
    border-bottom: 1px solid var(--border);
    background: var(--bg-surface);
  }

  .pro-tabs {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }

  .pro-tab {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 34px;
    padding: 6px 11px;
    border: 1px solid transparent;
    border-bottom: none;
    border-radius: var(--radius-sm) var(--radius-sm) 0 0;
    background: transparent;
    color: var(--text-muted);
    font-size: 12px;
    font-weight: 600;
    transition: color 140ms ease, background-color 140ms ease;
  }

  .pro-tab:hover {
    color: var(--text);
  }

  .pro-tab.active {
    background: var(--bg-inset);
    border-color: var(--border);
    color: var(--accent);
    font-weight: 700;
  }

  .tab-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--accent);
  }

  .pro-body {
    padding: 12px 14px;
  }

  .pro-stack {
    display: flex;
    flex-direction: column;
    gap: 10px;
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

  .select-sm,
  .input-sm {
    min-height: 36px;
    padding-top: 6px;
    padding-bottom: 6px;
    font-size: 12.5px;
  }

  .select-sm {
    padding-right: 30px;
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

  .studio-range {
    width: 100%;
    accent-color: var(--accent);
  }

  .pro-divider {
    height: 1px;
    background: var(--border);
  }

  .toggle-card {
    padding: 10px 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-surface);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .sub-section-title {
    font-size: 12.5px;
    font-weight: 700;
  }

  .pro-hint {
    margin: 0;
    font-size: 12px;
    color: var(--text-muted);
    line-height: 1.45;
  }

  .path-row {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .preset-pills {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .enc-row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
  }

  @media (max-width: 720px) {
    .pro-grid-2,
    .pro-grid-3,
    .pro-grid-hook {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
