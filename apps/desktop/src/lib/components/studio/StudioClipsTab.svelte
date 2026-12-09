<script lang="ts">
  import { i18n } from '../../i18n/index.svelte';
  import type { StudioSession } from '../../studio/studioSession.svelte';
  import { handleTablistKeydown } from '../../tablistNav';
  import type { ClipBuilderMode } from '../../types';
  import StudioClipBin from './StudioClipBin.svelte';
  import StudioMontageBuilder from './StudioMontageBuilder.svelte';
  import StudioStandaloneClipsPanel from './StudioStandaloneClipsPanel.svelte';

  const CLIP_MODES: readonly ClipBuilderMode[] = ['standalone', 'montage'] as const;

  interface Props {
    studio: StudioSession;
  }

  let { studio }: Props = $props();
</script>

<div class="mode-switch" role="tablist" aria-label={i18n.t.studio.clipModeTabListAria}>
  <button
    id="clip-mode-tab-standalone"
    type="button"
    role="tab"
    tabindex={studio.clips.clipBuilderMode === 'standalone' ? 0 : -1}
    aria-selected={studio.clips.clipBuilderMode === 'standalone'}
    aria-controls="clip-mode-panel-standalone"
    class="mode-opt {studio.clips.clipBuilderMode === 'standalone' ? 'active' : ''}"
    onclick={() => (studio.clips.clipBuilderMode = 'standalone')}
    onkeydown={(e) =>
      handleTablistKeydown(
        e,
        CLIP_MODES,
        studio.clips.clipBuilderMode,
        (m) => (studio.clips.clipBuilderMode = m),
      )}
  >
    {i18n.t.studio.clipModeStandalone}
  </button>
  <button
    id="clip-mode-tab-montage"
    type="button"
    role="tab"
    tabindex={studio.clips.clipBuilderMode === 'montage' ? 0 : -1}
    aria-selected={studio.clips.clipBuilderMode === 'montage'}
    aria-controls="clip-mode-panel-montage"
    class="mode-opt {studio.clips.clipBuilderMode === 'montage' ? 'active' : ''}"
    onclick={() => (studio.clips.clipBuilderMode = 'montage')}
    onkeydown={(e) =>
      handleTablistKeydown(
        e,
        CLIP_MODES,
        studio.clips.clipBuilderMode,
        (m) => (studio.clips.clipBuilderMode = m),
      )}
  >
    {i18n.t.studio.clipModeMontage}
    {#if studio.clips.montageSegments.length > 0}
      <span class="tag tag-neutral mono">{studio.clips.montageSegments.length}</span>
    {/if}
  </button>
</div>

<div
  role="tabpanel"
  id={`clip-mode-panel-${studio.clips.clipBuilderMode}`}
  aria-labelledby={`clip-mode-tab-${studio.clips.clipBuilderMode}`}
>
  {#if studio.clips.clipBuilderMode === 'standalone'}
    <StudioStandaloneClipsPanel {studio} />
  {:else}
    <StudioMontageBuilder {studio} />
  {/if}
</div>

<StudioClipBin {studio} />

<style>
  .mode-switch {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 4px;
    padding: 4px;
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    border: 1px solid var(--border);
  }

  .mode-opt {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    min-height: 36px;
    padding: 6px 10px;
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    font-size: 12.5px;
    font-weight: 600;
  }

  .mode-opt:hover {
    color: var(--text);
  }

  .mode-opt.active {
    background: var(--accent);
    color: var(--accent-ink);
    font-weight: 700;
  }
</style>
