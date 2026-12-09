<script lang="ts">
  import { formatDuration } from '../../api';
  import { i18n } from '../../i18n/index.svelte';
  import type { StudioSession } from '../../studio/studioSession.svelte';
  import type { ClipPreset } from '../../types';
  import Icon from '../Icon.svelte';

  interface Props {
    studio: StudioSession;
  }

  let { studio }: Props = $props();

  let editingClipId = $state<string | null>(null);
  let clipDraftLabel = $state('');
  let clipDraftStart = $state(0);
  let clipDraftEnd = $state(30);
  let clipDraftHook = $state('');
  let clipRangeError = $state<string | null>(null);

  $effect(() => {
    const projId = studio.project?.id;
    const list = studio.project?.recommended_clips ?? [];
    void projId;
    if (editingClipId !== null && !list.some((c) => c.id === editingClipId)) {
      editingClipId = null;
      clipRangeError = null;
    }
  });

  function startEditClip(c: ClipPreset) {
    editingClipId = c.id;
    clipDraftLabel = c.label;
    clipDraftStart = c.start_sec;
    clipDraftEnd = c.end_sec;
    clipDraftHook = c.hook_banner_text ?? '';
    clipRangeError = null;
  }

  function saveEditClip(id: string) {
    if (
      !Number.isFinite(clipDraftStart) ||
      !Number.isFinite(clipDraftEnd) ||
      clipDraftStart < 0 ||
      clipDraftEnd <= clipDraftStart + 0.5
    ) {
      clipRangeError = i18n.t.studio.errClipRangeMin;
      return;
    }
    clipRangeError = null;
    studio.updateRecommendedClip(id, {
      label: clipDraftLabel,
      start_sec: clipDraftStart,
      end_sec: clipDraftEnd,
      hook_banner_text: clipDraftHook,
    });
    editingClipId = null;
  }
</script>

<div class="presets">
  <div class="presets-head">
    <span class="field-label presets-label">{i18n.t.studio.presetsHeading}</span>
    <div class="head-btn-row">
      {#if !studio.project || studio.project.recommended_clips.length === 0}
        <button
          type="button"
          class="btn btn-sm"
          onclick={() => void studio.runAiAutoClip('fresh')}
          disabled={!studio.project || Boolean(studio.busyMessage)}
        >
          <Icon name="pulse" size={13} />
          <span>
            {studio.busyAction === 'ai_clips'
              ? i18n.t.studio.aiAutoClippingBtn
              : i18n.t.studio.aiAutoClipBtn}
          </span>
        </button>
      {:else}
        <button
          type="button"
          class="btn btn-sm"
          onclick={() => void studio.runAiAutoClip('variation')}
          disabled={Boolean(studio.busyMessage)}
        >
          <Icon name="pulse" size={13} />
          <span>
            {studio.busyAction === 'ai_clips_more'
              ? i18n.t.studio.aiClipsMoreBusyBtn
              : i18n.t.studio.aiClipsMoreBtn}
          </span>
        </button>
        <button
          type="button"
          class="btn btn-sm"
          onclick={() => void studio.runAiAutoClip('fresh')}
          disabled={Boolean(studio.busyMessage)}
        >
          <Icon name="refresh" size={13} />
          <span>
            {studio.busyAction === 'ai_clips'
              ? i18n.t.studio.aiAutoClippingBtn
              : i18n.t.studio.aiClipsRegenerateBtn}
          </span>
        </button>
        <button
          type="button"
          class="btn btn-sm btn-ghost"
          onclick={() => studio.clearAllRecommendedClips()}
          disabled={Boolean(studio.busyMessage)}
        >
          <Icon name="close" size={12} />
          <span>{i18n.t.studio.aiClipsClearAllBtn}</span>
        </button>
        {#if studio.project.recommended_clips.length > 1}
          <button
            type="button"
            class="btn btn-sm"
            onclick={() => void studio.renderAllRecommendedClips()}
            disabled={Boolean(studio.busyMessage)}
          >
            <Icon name="scissors" size={13} />
            <span>
              {i18n.t.studio.renderAllClipsBtn} ({studio.project.recommended_clips.length})
            </span>
          </button>
        {/if}
      {/if}
      <button
        type="button"
        class="btn btn-sm"
        onclick={() => studio.createManualClipFromRange()}
        disabled={!studio.project || studio.clips.clipEnd <= studio.clips.clipStart + 0.5 || Boolean(studio.busyMessage)}
      >
        <Icon name="plus" size={13} />
        <span>{i18n.t.studio.createManualClipBtn}</span>
      </button>
    </div>
  </div>

  {#if studio.project && studio.project.recommended_clips.length > 0}
    <div class="preset-list">
      {#each studio.project.recommended_clips as c (c.id)}
        {@const isPresetActive = studio.clips.selectedPresetId === c.id}
        <div
          class="preset-card {isPresetActive ? 'active' : ''} {editingClipId === c.id ? 'editing' : ''}"
        >
          {#if editingClipId === c.id}
            <div class="inline-editor">
              <div class="inline-editor-grid">
                <label class="inline-field">
                  <span class="field-label">{i18n.t.studio.clipEditTitleLabel}</span>
                  <input type="text" class="input input-sm" bind:value={clipDraftLabel} />
                </label>
                <label class="inline-field">
                  <span class="field-label">{i18n.t.studio.clipEditHookLabel}</span>
                  <input type="text" class="input input-sm" bind:value={clipDraftHook} />
                </label>
              </div>
              <div class="inline-editor-row">
                <label class="inline-field-sm">
                  <span class="field-label">{i18n.t.studio.montageSceneStartLabel}</span>
                  <input
                    type="number"
                    class="input input-sm mono"
                    step="0.5"
                    min="0"
                    bind:value={clipDraftStart}
                  />
                </label>
                <label class="inline-field-sm">
                  <span class="field-label">{i18n.t.studio.montageSceneEndLabel}</span>
                  <input
                    type="number"
                    class="input input-sm mono"
                    step="0.5"
                    min="1"
                    bind:value={clipDraftEnd}
                  />
                </label>
                <button
                  type="button"
                  class="btn btn-sm btn-ghost"
                  disabled={studio.clips.clipEnd <= studio.clips.clipStart + 0.5}
                  onclick={() => {
                    clipDraftStart = Math.round(studio.clips.clipStart * 10) / 10;
                    clipDraftEnd = Math.round(studio.clips.clipEnd * 10) / 10;
                  }}
                >
                  {i18n.t.studio.clipEditUsePlayerRangeBtn}
                </button>
              </div>
              {#if clipRangeError}
                <p class="inline-error" role="alert">{clipRangeError}</p>
              {/if}
              <div class="inline-editor-actions">
                <button
                  type="button"
                  class="btn btn-primary btn-sm"
                  onclick={() => saveEditClip(c.id)}
                >
                  <Icon name="check" size={12} />
                  <span>{i18n.t.studio.clipEditSaveBtn}</span>
                </button>
                <button
                  type="button"
                  class="btn btn-sm btn-ghost"
                  onclick={() => {
                    editingClipId = null;
                    clipRangeError = null;
                  }}
                >
                  {i18n.t.studio.clipEditCancelBtn}
                </button>
              </div>
            </div>
          {:else}
            <button
              type="button"
              class="preset-main"
              onclick={() => void studio.selectPreset(c, true)}
            >
              <div class="preset-top">
                <Icon name="play" size={12} />
                <strong>{c.label}</strong>
                {#if c.score != null}
                  <span class="tag tag-accent mono preset-score">{c.score}/100</span>
                {/if}
              </div>
              <div class="preset-sub">
                <span class="mono preset-time">
                  {formatDuration(c.start_sec)} - {formatDuration(c.end_sec)}
                </span>
                {#if c.reason}
                  <span class="preset-reason">{c.reason}</span>
                {/if}
              </div>
            </button>
            <div class="preset-actions">
              <button
                type="button"
                class="btn btn-sm preset-render-btn"
                disabled={!studio.project || Boolean(studio.busyMessage)}
                onclick={() => void studio.renderSpecificPreset(c)}
              >
                <Icon name="scissors" size={12} />
                <span>{i18n.t.studio.renderThisClipBtn}</span>
              </button>
              <button
                type="button"
                class="btn btn-sm btn-ghost preset-edit-btn"
                aria-label={i18n.t.studio.editClipAria}
                title={i18n.t.studio.editClipAria}
                disabled={Boolean(studio.busyMessage)}
                onclick={() => startEditClip(c)}
              >
                <Icon name="edit" size={12} />
              </button>
              <button
                type="button"
                class="btn btn-sm btn-ghost preset-delete-btn"
                aria-label={i18n.t.studio.deleteClipAria}
                title={i18n.t.studio.deleteClipAria}
                disabled={Boolean(studio.busyMessage)}
                onclick={() => studio.deleteRecommendedClip(c.id)}
              >
                <Icon name="close" size={12} />
              </button>
            </div>
          {/if}
        </div>
      {/each}
    </div>
  {:else}
    <p class="deck-empty-hint">{i18n.t.studio.noRecommendedClipsEmpty}</p>
  {/if}
</div>

<style>
  .presets {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .presets-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
  }

  .presets-label {
    margin: 0;
  }

  .deck-empty-hint {
    margin: 0;
    font-size: 12.5px;
    color: var(--text-muted);
    line-height: 1.5;
  }

  .preset-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .preset-card {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 6px 8px;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    transition: border-color 140ms ease, background-color 140ms ease;
  }

  .preset-card:hover {
    border-color: var(--border-strong);
    background: var(--bg-elevated);
  }

  .preset-card.active {
    border-color: var(--accent);
    background: var(--accent-soft);
  }

  .preset-card.editing {
    flex-direction: column;
    align-items: stretch;
  }

  .preset-main {
    flex: 1 1 auto;
    min-width: 0;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 4px;
    padding: 4px 6px;
    border: none;
    background: transparent;
    color: var(--text);
    text-align: left;
  }

  .preset-top {
    display: inline-flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    font-size: 12.5px;
  }

  .preset-sub {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    width: 100%;
  }

  .preset-score {
    font-size: 10.5px;
    padding: 1px 6px;
  }

  .preset-time {
    font-size: 11px;
    color: var(--accent);
    font-weight: 600;
  }

  .preset-reason {
    font-size: 11.5px;
    color: var(--text-muted);
    overflow: hidden;
    display: -webkit-box;
    line-clamp: 1;
    -webkit-line-clamp: 1;
    -webkit-box-orient: vertical;
  }

  .preset-render-btn {
    flex-shrink: 0;
  }

  .preset-actions {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }

  .preset-delete-btn,
  .preset-edit-btn {
    min-width: 30px;
    padding: 4px 6px;
    color: var(--text-muted);
  }

  .preset-edit-btn:hover:not(:disabled) {
    color: var(--accent);
  }

  .preset-delete-btn:hover:not(:disabled) {
    color: var(--danger);
  }

  .inline-editor {
    width: 100%;
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 4px 2px;
  }

  .inline-editor-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px;
  }

  .inline-editor-row {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    gap: 8px;
  }

  .inline-field,
  .inline-field-sm {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }

  .inline-field-sm {
    width: 110px;
  }

  .inline-field .field-label,
  .inline-field-sm .field-label {
    margin: 0;
    font-size: 11px;
  }

  .inline-editor-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .inline-error {
    margin: 0;
    font-size: 11.5px;
    color: var(--danger);
    font-weight: 600;
  }

  @media (max-width: 640px) {
    .preset-card {
      flex-direction: column;
      align-items: stretch;
    }
    .preset-actions {
      justify-content: flex-end;
    }
    .preset-delete-btn,
    .preset-edit-btn {
      min-width: 40px;
      min-height: 40px;
    }
    .inline-editor-grid {
      grid-template-columns: 1fr;
    }
  }
</style>
