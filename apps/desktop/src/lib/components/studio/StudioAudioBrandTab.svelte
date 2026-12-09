<script lang="ts">
  import { i18n } from '../../i18n/index.svelte';
  import type { StudioProState } from '../../studio/proState.svelte';
  import { handleTablistKeydown } from '../../tablistNav';
  import type { EncoderCapabilities, VerticalCropMode } from '../../types';
  import Icon from '../Icon.svelte';

  type AudioBrandTab = 'audio' | 'brand' | 'export';
  const AUDIO_BRAND_TABS: readonly AudioBrandTab[] = ['audio', 'brand', 'export'] as const;

  interface Props {
    pro: StudioProState;
    cropMode: VerticalCropMode;
    encoderCaps: EncoderCapabilities | null;
    onPickBgm: () => void;
    onPickWatermark: () => void;
  }

  let { pro, cropMode, encoderCaps, onPickBgm, onPickWatermark }: Props = $props();

  let activeTab = $state<AudioBrandTab>('audio');
  let isSplitMode = $derived(cropMode === 'split_top_face' || cropMode === 'split_top_screen');

  function isSplitPresetActive(x: number, y: number, zoom: number): boolean {
    return (
      Math.abs(pro.splitFaceX - x) < 0.02 &&
      Math.abs(pro.splitFaceY - y) < 0.02 &&
      Math.abs(pro.splitFaceZoom - zoom) < 0.05
    );
  }
</script>

<div class="pro-box">
  <div class="pro-head">
    <div class="pro-tabs" role="tablist" aria-label={i18n.t.studio.audioBrandTabListAria}>
      <button
        id="pro-tab-audio"
        type="button"
        role="tab"
        tabindex={activeTab === 'audio' ? 0 : -1}
        aria-selected={activeTab === 'audio'}
        aria-controls="pro-panel-audio"
        class="pro-tab {activeTab === 'audio' ? 'active' : ''}"
        onclick={() => (activeTab = 'audio')}
        onkeydown={(e) => handleTablistKeydown(e, AUDIO_BRAND_TABS, activeTab, (t) => (activeTab = t))}
      >
        {i18n.t.studio.proTabAudio}
        {#if pro.removeSilence || pro.voiceEnhance || pro.bgmPath.trim()}
          <span class="tab-dot" aria-hidden="true"></span>
        {/if}
      </button>
      <button
        id="pro-tab-brand"
        type="button"
        role="tab"
        tabindex={activeTab === 'brand' ? 0 : -1}
        aria-selected={activeTab === 'brand'}
        aria-controls="pro-panel-brand"
        class="pro-tab {activeTab === 'brand' ? 'active' : ''}"
        onclick={() => (activeTab = 'brand')}
        onkeydown={(e) => handleTablistKeydown(e, AUDIO_BRAND_TABS, activeTab, (t) => (activeTab = t))}
      >
        {i18n.t.studio.proTabBrand}
        {#if isSplitMode || pro.showProgressBar || pro.watermarkPath.trim()}
          <span class="tab-dot" aria-hidden="true"></span>
        {/if}
      </button>
      <button
        id="pro-tab-export"
        type="button"
        role="tab"
        tabindex={activeTab === 'export' ? 0 : -1}
        aria-selected={activeTab === 'export'}
        aria-controls="pro-panel-export"
        class="pro-tab {activeTab === 'export' ? 'active' : ''}"
        onclick={() => (activeTab = 'export')}
        onkeydown={(e) => handleTablistKeydown(e, AUDIO_BRAND_TABS, activeTab, (t) => (activeTab = t))}
      >
        {i18n.t.studio.proTabExport}
      </button>
    </div>
  </div>

  <div
    class="pro-body"
    role="tabpanel"
    id={`pro-panel-${activeTab}`}
    aria-labelledby={`pro-tab-${activeTab}`}
  >
    {#if activeTab === 'audio'}
      <div class="pro-stack">
        <div class="toggle-card">
          <label class="studio-check">
            <input type="checkbox" bind:checked={pro.removeSilence} />
            <span><strong>{i18n.t.studio.removeSilenceLabel}</strong></span>
          </label>
          <p class="pro-hint">{i18n.t.studio.removeSilenceHint}</p>
          {#if pro.removeSilence}
            <div class="pro-grid-2">
              <div>
                <div class="slider-head">
                  <label class="field-label" for="pro-sil-db">{i18n.t.studio.silenceThresholdLabel}</label>
                  <span class="mono slider-val">{pro.silenceThresholdDb} dB</span>
                </div>
                <input
                  id="pro-sil-db"
                  class="studio-range"
                  type="range"
                  min="-50"
                  max="-22"
                  step="1"
                  bind:value={pro.silenceThresholdDb}
                />
              </div>
              <div>
                <div class="slider-head">
                  <label class="field-label" for="pro-sil-min">{i18n.t.studio.silenceMinSecLabel}</label>
                  <span class="mono slider-val">{pro.silenceMinSec.toFixed(2)}s</span>
                </div>
                <input
                  id="pro-sil-min"
                  class="studio-range"
                  type="range"
                  min="0.3"
                  max="2.0"
                  step="0.05"
                  bind:value={pro.silenceMinSec}
                />
              </div>
            </div>
          {/if}
        </div>

        <div class="toggle-card">
          <label class="studio-check">
            <input type="checkbox" bind:checked={pro.voiceEnhance} />
            <span><strong>{i18n.t.studio.voiceEnhanceLabel}</strong></span>
          </label>
          <p class="pro-hint">{i18n.t.studio.voiceEnhanceHint}</p>
        </div>

        <div>
          <label class="field-label" for="pro-bgm-path">{i18n.t.studio.bgmLabel}</label>
          <div class="input-with-btn">
            <input
              id="pro-bgm-path"
              class="input input-sm mono"
              placeholder={i18n.t.studio.bgmPlaceholder}
              bind:value={pro.bgmPath}
            />
            <button type="button" class="btn btn-sm" onclick={onPickBgm}>
              {i18n.t.studio.bgmPickBtn}
            </button>
            {#if pro.bgmPath.trim()}
              <button
                type="button"
                class="btn btn-sm btn-ghost"
                aria-label={i18n.t.studio.clearBgmAria}
                onclick={() => (pro.bgmPath = '')}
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
              <span class="mono slider-val">{Math.round(pro.bgmVolume * 100)}%</span>
            </div>
            <input
              id="pro-bgm-vol"
              class="studio-range"
              type="range"
              min="0.05"
              max="0.60"
              step="0.01"
              disabled={!pro.bgmPath.trim()}
              bind:value={pro.bgmVolume}
            />
          </div>
          <div>
            <div class="slider-head">
              <label class="field-label" for="pro-lufs">{i18n.t.studio.targetLufsLabel}</label>
              <span class="mono slider-val">{pro.targetLufs.toFixed(0)} LUFS</span>
            </div>
            <input
              id="pro-lufs"
              class="studio-range"
              type="range"
              min="-18"
              max="-11"
              step="1"
              bind:value={pro.targetLufs}
            />
          </div>
        </div>
      </div>
    {:else if activeTab === 'brand'}
      <div class="pro-stack">
        {#if isSplitMode}
          <div class="toggle-card">
            <strong class="sub-section-title">{i18n.t.studio.splitControlsTitle}</strong>
            <div class="preset-pills">
              <button
                type="button"
                class="btn btn-sm {isSplitPresetActive(0, 0, 1.5) ? 'btn-primary' : ''}"
                aria-pressed={isSplitPresetActive(0, 0, 1.5)}
                onclick={() => pro.applySplitPreset(0, 0, 1.5)}
              >
                {i18n.t.studio.splitPresetCenter}
              </button>
              <button
                type="button"
                class="btn btn-sm {isSplitPresetActive(0.85, 0.85, 2.4) ? 'btn-primary' : ''}"
                aria-pressed={isSplitPresetActive(0.85, 0.85, 2.4)}
                onclick={() => pro.applySplitPreset(0.85, 0.85, 2.4)}
              >
                {i18n.t.studio.splitPresetBotRight}
              </button>
              <button
                type="button"
                class="btn btn-sm {isSplitPresetActive(-0.85, 0.85, 2.4) ? 'btn-primary' : ''}"
                aria-pressed={isSplitPresetActive(-0.85, 0.85, 2.4)}
                onclick={() => pro.applySplitPreset(-0.85, 0.85, 2.4)}
              >
                {i18n.t.studio.splitPresetBotLeft}
              </button>
              <button
                type="button"
                class="btn btn-sm {isSplitPresetActive(0.85, -0.85, 2.4) ? 'btn-primary' : ''}"
                aria-pressed={isSplitPresetActive(0.85, -0.85, 2.4)}
                onclick={() => pro.applySplitPreset(0.85, -0.85, 2.4)}
              >
                {i18n.t.studio.splitPresetTopRight}
              </button>
            </div>
            <div class="pro-grid-3">
              <div>
                <div class="slider-head">
                  <label class="field-label" for="pro-sp-zoom">{i18n.t.studio.splitZoomLabel}</label>
                  <span class="mono slider-val">{pro.splitFaceZoom.toFixed(1)}x</span>
                </div>
                <input
                  id="pro-sp-zoom"
                  class="studio-range"
                  type="range"
                  min="1.0"
                  max="3.2"
                  step="0.1"
                  bind:value={pro.splitFaceZoom}
                />
              </div>
              <div>
                <div class="slider-head">
                  <label class="field-label" for="pro-sp-x">{i18n.t.studio.splitXLabel}</label>
                  <span class="mono slider-val">{Math.round(pro.splitFaceX * 100)}%</span>
                </div>
                <input
                  id="pro-sp-x"
                  class="studio-range"
                  type="range"
                  min="-1"
                  max="1"
                  step="0.05"
                  bind:value={pro.splitFaceX}
                />
              </div>
              <div>
                <div class="slider-head">
                  <label class="field-label" for="pro-sp-y">{i18n.t.studio.splitYLabel}</label>
                  <span class="mono slider-val">{Math.round(pro.splitFaceY * 100)}%</span>
                </div>
                <input
                  id="pro-sp-y"
                  class="studio-range"
                  type="range"
                  min="-1"
                  max="1"
                  step="0.05"
                  bind:value={pro.splitFaceY}
                />
              </div>
            </div>
          </div>
        {/if}

        <label class="studio-check">
          <input type="checkbox" bind:checked={pro.showProgressBar} />
          <span>{i18n.t.studio.progressBarLabel}</span>
        </label>

        <div>
          <label class="field-label" for="pro-wm-path">{i18n.t.studio.watermarkLabel}</label>
          <div class="input-with-btn">
            <input
              id="pro-wm-path"
              class="input input-sm mono"
              placeholder={i18n.t.studio.watermarkPlaceholder}
              bind:value={pro.watermarkPath}
            />
            <button type="button" class="btn btn-sm" onclick={onPickWatermark}>
              {i18n.t.studio.watermarkPickBtn}
            </button>
            {#if pro.watermarkPath.trim()}
              <button
                type="button"
                class="btn btn-sm btn-ghost"
                aria-label={i18n.t.studio.clearWatermarkAria}
                onclick={() => (pro.watermarkPath = '')}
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
              <span class="mono slider-val">{Math.round(pro.watermarkOpacity * 100)}%</span>
            </div>
            <input
              id="pro-wm-op"
              class="studio-range"
              type="range"
              min="0.15"
              max="1.0"
              step="0.05"
              disabled={!pro.watermarkPath.trim()}
              bind:value={pro.watermarkOpacity}
            />
          </div>
          <div>
            <label class="field-label" for="pro-wm-pos">{i18n.t.studio.watermarkPosLabel}</label>
            <select
              id="pro-wm-pos"
              class="select select-sm"
              disabled={!pro.watermarkPath.trim()}
              bind:value={pro.watermarkPosition}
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
            <select id="pro-fps" class="select select-sm" bind:value={pro.outputFps}>
              <option value={30}>{i18n.t.studio.fps30}</option>
              <option value={60}>{i18n.t.studio.fps60}</option>
              <option value={0}>{i18n.t.studio.fpsSource}</option>
            </select>
          </div>
          <div>
            <label class="field-label" for="pro-enc">{i18n.t.studio.hwEncoderLabel}</label>
            <select id="pro-enc" class="select select-sm" bind:value={pro.hwEncoder}>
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
            {#each encoderCaps.available as enc (enc)}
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
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    overflow: hidden;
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
    color: var(--text);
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
    gap: 11px;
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
    .pro-grid-3 {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
