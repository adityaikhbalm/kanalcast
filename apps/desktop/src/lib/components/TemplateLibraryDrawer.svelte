<script lang="ts">
  import { i18n } from '../i18n/index.svelte';
  import type { ContentTemplate } from '../types';
  import Icon from './Icon.svelte';

  interface Props {
    templates: ContentTemplate[];
    saving: boolean;
    onSaveCurrent: (name: string) => void;
    onApply: (tpl: ContentTemplate) => void;
    onDelete: (id: string) => void;
  }

  let { templates, saving, onSaveCurrent, onApply, onDelete }: Props = $props();

  let newName = $state('');

  function submitSave() {
    const clean = newName.trim();
    if (!clean) return;
    onSaveCurrent(clean);
    newName = '';
  }
</script>

<section class="tpl-drawer" aria-label={i18n.t.studio.templatesHeading}>
  <div class="tpl-head">
    <div class="tpl-title-row">
      <Icon name="bookmark" size={14} />
      <strong class="tpl-title">{i18n.t.studio.templatesHeading}</strong>
    </div>
  </div>

  <div class="input-with-btn">
    <input
      class="input"
      bind:value={newName}
      placeholder={i18n.t.studio.templateNamePlaceholder}
      onkeydown={(e) => {
        if (e.key === 'Enter') submitSave();
      }}
    />
    <button
      type="button"
      class="btn btn-primary btn-sm"
      disabled={saving || !newName.trim()}
      onclick={submitSave}
    >
      {i18n.t.studio.templateSaveBtn}
    </button>
  </div>

  {#if templates.length === 0}
    <p class="tpl-empty">{i18n.t.studio.templateEmptyNote}</p>
  {:else}
    <div class="tpl-list">
      {#each templates as tpl (tpl.id)}
        <div class="tpl-row">
          <div class="tpl-meta">
            <strong class="tpl-name">{tpl.name}</strong>
            <div class="tpl-tags mono">
              <span>{tpl.crop_mode}</span>
              {#if tpl.auto_track_face}
                <span>· Auto-Track</span>
              {/if}
              {#if tpl.karaoke_subtitles}
                <span>· {tpl.subtitle_style}</span>
              {/if}
            </div>
          </div>
          <div class="tpl-actions">
            <button type="button" class="btn btn-sm" onclick={() => onApply(tpl)}>
              {i18n.t.studio.templateApplyBtn}
            </button>
            <button
              type="button"
              class="btn btn-sm btn-ghost"
              aria-label={`${i18n.t.studio.templateDeleteAria}: ${tpl.name}`}
              onclick={() => onDelete(tpl.id)}
            >
              <Icon name="close" size={13} />
            </button>
          </div>
        </div>
      {/each}
    </div>
  {/if}
</section>

<style>
  .tpl-drawer {
    padding: 13px 14px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border);
    background: var(--bg-inset);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .tpl-title-row {
    display: inline-flex;
    align-items: center;
    gap: 7px;
  }

  .tpl-title {
    font-size: 13px;
    font-weight: 700;
  }

  .tpl-empty {
    margin: 0;
    font-size: 12px;
    color: var(--text-muted);
    line-height: 1.45;
  }

  .tpl-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .tpl-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 8px 10px;
    border-radius: var(--radius-sm);
    background: var(--bg-surface);
    border: 1px solid var(--border);
    flex-wrap: wrap;
  }

  .tpl-meta {
    min-width: 0;
    flex: 1 1 160px;
  }

  .tpl-name {
    font-size: 12.5px;
    font-weight: 700;
    display: block;
  }

  .tpl-tags {
    font-size: 11px;
    color: var(--text-muted);
  }

  .tpl-actions {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
</style>
