<script lang="ts">
  import { i18n } from '../i18n/index.svelte';
  import Icon from './Icon.svelte';

  interface Props {
    hasProject: boolean;
    projectName?: string | null;
    hasPreparedAssets: boolean;
    canPublish: boolean;
  }

  let { hasProject, projectName = null, hasPreparedAssets, canPublish }: Props = $props();

  let activeStep = $derived(!hasProject ? 1 : !hasPreparedAssets ? 2 : 3);
</script>

<nav class="workflow-bar" aria-label={i18n.t.studio.workflowAria}>
  <div class="wf-step {hasProject ? 'done' : activeStep === 1 ? 'active' : ''}">
    <span class="wf-num mono" aria-hidden="true">
      {#if hasProject}
        <Icon name="check" size={12} />
      {:else}
        1
      {/if}
    </span>
    <div class="wf-copy">
      <div class="wf-title">{i18n.t.studio.step1Title}</div>
      <div class="wf-desc">
        {hasProject && projectName ? projectName : i18n.t.studio.step1Desc}
      </div>
    </div>
  </div>

  <div class="wf-sep" aria-hidden="true"></div>

  <div class="wf-step {hasPreparedAssets ? 'done' : activeStep === 2 ? 'active' : ''}">
    <span class="wf-num mono" aria-hidden="true">
      {#if hasPreparedAssets}
        <Icon name="check" size={12} />
      {:else}
        2
      {/if}
    </span>
    <div class="wf-copy">
      <div class="wf-title">{i18n.t.studio.step2Title}</div>
      <div class="wf-desc">{i18n.t.studio.step2Desc}</div>
    </div>
  </div>

  <div class="wf-sep" aria-hidden="true"></div>

  <div class="wf-step {hasProject && canPublish && activeStep === 3 ? 'active' : ''}">
    <span class="wf-num mono" aria-hidden="true">3</span>
    <div class="wf-copy">
      <div class="wf-title">{i18n.t.studio.step3Title}</div>
      <div class="wf-desc">{i18n.t.studio.step3Desc}</div>
    </div>
  </div>
</nav>

<style>
  .workflow-bar {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 24px minmax(0, 1fr) 24px minmax(0, 1fr);
    align-items: center;
    gap: 8px;
    padding: 12px 16px;
    background: var(--bg-surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
  }

  .wf-step {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }

  .wf-num {
    width: 26px;
    height: 26px;
    border-radius: 50%;
    flex-shrink: 0;
    display: grid;
    place-items: center;
    font-size: 11.5px;
    font-weight: 700;
    background: var(--bg-inset);
    border: 1px solid var(--border-strong);
    color: var(--text-muted);
  }

  .wf-step.active .wf-num {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent);
  }

  .wf-step.done .wf-num {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--accent-ink);
  }

  .wf-copy {
    min-width: 0;
  }

  .wf-title {
    font-size: 12.5px;
    font-weight: 700;
    color: var(--text);
    line-height: 1.25;
  }

  .wf-desc {
    font-size: 11.5px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .wf-sep {
    height: 1px;
    background: var(--border);
  }

  @media (max-width: 820px) {
    .workflow-bar {
      grid-template-columns: 1fr;
      gap: 10px;
    }

    .wf-sep {
      display: none;
    }
  }
</style>
