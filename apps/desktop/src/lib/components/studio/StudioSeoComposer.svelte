<script lang="ts">
  import { i18n } from '../../i18n/index.svelte';
  import { STUDIO_TARGETS } from '../../studio/composerState.svelte';
  import type { StudioSession } from '../../studio/studioSession.svelte';
  import { handleTablistKeydown } from '../../tablistNav';
  import type { AppConfig } from '../../types';
  import Icon from '../Icon.svelte';
  import TemplateLibraryDrawer from '../TemplateLibraryDrawer.svelte';
  import StudioPlatformForms from './StudioPlatformForms.svelte';
  import StudioPreflightPanel from './StudioPreflightPanel.svelte';
  import StudioPublishBar from './StudioPublishBar.svelte';
  import StudioPublishMediaCard from './StudioPublishMediaCard.svelte';

  interface Props {
    studio: StudioSession;
    config: AppConfig | null;
    onGoToClipBuilder: () => void;
    onOpenSettings?: (subTab: 'accounts' | 'ai' | 'brand' | 'advanced') => void;
  }

  let { studio, config, onGoToClipBuilder, onOpenSettings }: Props = $props();
  let templatesOpen = $state(false);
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
          onclick={() => void studio.copyActivePlatformCopy()}
          disabled={!studio.composer.hasActiveCopy}
        >
          <Icon name={studio.composer.copiedActive ? 'check' : 'copy'} size={14} />
          <span>
            {studio.composer.copiedActive
              ? i18n.t.studio.copiedActiveBtn
              : i18n.t.studio.copyActiveBtn}
          </span>
        </button>
        <button
          type="button"
          class="btn btn-sm"
          onclick={() => void studio.checkCompliance()}
          disabled={!studio.activeVideoPath ||
            (studio.composer.activeTarget === 'threads' && !studio.composer.thAttachVideo) ||
            Boolean(studio.busyMessage)}
        >
          <Icon name="shield" size={14} />
          <span>{i18n.t.studio.checkSpecsBtn}</span>
        </button>
        <button
          type="button"
          class="btn btn-sm"
          onclick={() => void studio.runAiEnhance()}
          disabled={!studio.project || Boolean(studio.busyMessage)}
        >
          {studio.busyAction === 'ai'
            ? i18n.t.studio.enhancingAiBtn
            : studio.aiEnhanced
              ? i18n.t.studio.reEnhanceAiBtn
              : i18n.t.studio.enhanceAiBtn}
        </button>
      </div>
    </div>

    {#if templatesOpen}
      <TemplateLibraryDrawer
        templates={studio.templates}
        saving={studio.savingTemplate}
        onSaveCurrent={(name) => studio.handleSaveTemplate(name)}
        onApply={(tpl) => studio.handleApplyTemplate(tpl)}
        onDelete={(id) => studio.handleDeleteTemplate(id)}
      />
    {/if}

    <div class="segmented-tabs" role="tablist" aria-label={i18n.t.studio.composerPlatformTabListAria}>
      {#each STUDIO_TARGETS as t (t)}
        <button
          id={`composer-tab-${t}`}
          type="button"
          role="tab"
          tabindex={studio.composer.activeTarget === t ? 0 : -1}
          aria-selected={studio.composer.activeTarget === t}
          aria-controls={`composer-panel-${t}`}
          aria-label={i18n.platformName(t)}
          class="seg-tab {studio.composer.activeTarget === t ? 'active' : ''}"
          onclick={() => studio.composer.setTarget(t)}
          onkeydown={(e) =>
            handleTablistKeydown(
              e,
              STUDIO_TARGETS,
              studio.composer.activeTarget,
              (next) => studio.composer.setTarget(next),
            )}
        >
          {i18n.t.platformShort[t]}
        </button>
      {/each}
    </div>

    {#if studio.composer.specsCheckedClean}
      <div class="banner banner-accent" role="status">
        <div class="inline-row">
          <Icon name="check" size={15} />
          <span>{i18n.t.studio.specsOkMsg}</span>
        </div>
      </div>
    {/if}

    {#if studio.composer.videoWarnings.length > 0}
      <div class="banner banner-amber" role="alert">
        <div class="warn-list">
          {#each studio.composer.videoWarnings as w}
            <div>{w}</div>
          {/each}
        </div>
      </div>
    {/if}

    <div
      role="tabpanel"
      id={`composer-panel-${studio.composer.activeTarget}`}
      aria-labelledby={`composer-tab-${studio.composer.activeTarget}`}
    >
      <StudioPlatformForms {studio} {config} />
    </div>

    <StudioPublishMediaCard {studio} {onGoToClipBuilder} />

    <StudioPreflightPanel
      preflightReport={studio.composer.preflightReport}
      runningPreflight={studio.composer.runningPreflight}
      autoQcReport={studio.composer.autoQcReport}
      runningAutoQc={studio.composer.runningAutoQc}
      hasActiveVideo={Boolean(studio.activeVideoPath)}
      onRunPreflight={() => studio.runStudioPreflight()}
      onRunAutoQc={() => studio.runStudioAutoQc()}
      onCancelAutoQc={() => studio.cancelStudioAutoQc()}
      {onOpenSettings}
    />

    <StudioPublishBar {studio} />
  </section>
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
  }

  .composer-panel {
    display: flex;
    flex-direction: column;
    gap: 14px;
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

  @media (max-width: 640px) {
    .segmented-tabs {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
    .seg-tab {
      min-height: 44px;
    }
  }
</style>
