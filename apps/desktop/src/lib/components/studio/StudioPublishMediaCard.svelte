<script lang="ts">
  import { formatDuration } from '../../api';
  import { i18n } from '../../i18n/index.svelte';
  import type { StudioSession } from '../../studio/studioSession.svelte';
  import Icon from '../Icon.svelte';

  interface Props {
    studio: StudioSession;
    onGoToClipBuilder: () => void;
  }

  let { studio, onGoToClipBuilder }: Props = $props();
</script>

{#if !(studio.composer.activeTarget === 'threads' && !studio.composer.thAttachVideo)}
  {@const masterPath = studio.project?.master_video_path ?? studio.project?.share_video_path ?? null}
  {@const masterName = masterPath ? (masterPath.split(/[\\/]/).pop() ?? masterPath) : null}
  {@const mediaInfo = studio.activeMediaInfo}
  {@const selectedSourceVal =
    mediaInfo.sourceKind === 'rendered_clip' && mediaInfo.clip
      ? mediaInfo.clip.output_path
      : mediaInfo.sourceKind === 'master_16x9'
        ? 'master'
        : ''}
  {@const activeFileName = mediaInfo.path
    ? (mediaInfo.path.split(/[\\/]/).pop() ?? mediaInfo.path)
    : null}

  <div class="publish-media-card">
    <div class="publish-media-head">
      <div class="inline-row">
        <Icon name="film" size={14} />
        <strong>{i18n.t.studio.publishMediaHeading}</strong>
      </div>
      <div class="publish-media-badges">
        {#if mediaInfo.path}
          <span class="tag {mediaInfo.isVertical ? 'tag-accent' : 'tag-neutral'} mono">
            {mediaInfo.isVertical
              ? i18n.t.studio.publishMediaVerticalBadge
              : i18n.t.studio.publishMediaMasterBadge}
          </span>
        {/if}
        {#if mediaInfo.clip?.face_tracked}
          <span class="tag tag-accent">{i18n.t.studio.badgeAutoTrack}</span>
        {/if}
        {#if mediaInfo.clip?.karaoke_burned}
          <span class="tag tag-neutral">{i18n.t.studio.badgeKaraoke}</span>
        {/if}
      </div>
    </div>

    {#if activeFileName}
      <div class="publish-media-meta mono">
        <span class="publish-media-file">{activeFileName}</span>
        {#if mediaInfo.clip}
          <span>
            {mediaInfo.clip.width}x{mediaInfo.clip.height} · {mediaInfo.clip.duration_sec.toFixed(1)}s
          </span>
        {:else if studio.project?.probe}
          <span>
            {studio.project.probe.width}x{studio.project.probe.height} · {formatDuration(studio.project.probe.duration_sec)}
          </span>
        {/if}
      </div>
    {/if}

    {#if masterPath || studio.clips.renderedClips.length > 0}
      <div class="publish-media-select-wrap">
        <label class="field-label" for="publish-media-select">
          {i18n.t.studio.publishMediaSourceLabel}
        </label>
        <select
          id="publish-media-select"
          class="select select-sm mono"
          value={selectedSourceVal}
          onchange={(e) => {
            const nextVal = e.currentTarget.value;
            studio.composer.setMediaOverride(studio.composer.activeTarget, nextVal);
            const pickedClip = studio.clips.renderedClips.find((c) => c.output_path === nextVal);
            if (pickedClip) studio.clips.renderedClip = pickedClip;
          }}
        >
          {#if masterName}
            <option value="master">
              {i18n.t.studio.publishMediaMasterOption} ({masterName}{studio.project?.probe
                ? ` · ${studio.project.probe.width}x${studio.project.probe.height}`
                : ''})
            </option>
          {/if}
          {#each studio.clips.renderedClips as clip (clip.output_path)}
            {@const cname = clip.output_path.split(/[\\/]/).pop() ?? clip.output_path}
            <option value={clip.output_path}>
              {i18n.t.studio.publishMediaClipOption}: {cname} ({clip.duration_sec.toFixed(1)}s{clip.face_tracked
                ? ` · ${i18n.t.studio.badgeAutoTrack}`
                : ''})
            </option>
          {/each}
        </select>
      </div>
    {:else}
      <p class="publish-media-empty">{i18n.t.studio.publishMediaNoVideoWarn}</p>
    {/if}

    {#if mediaInfo.needsVerticalWarning}
      <div class="publish-media-warn" role="status">
        <span>{i18n.t.studio.publishMediaVerticalWarn}</span>
        <button type="button" class="btn btn-sm" onclick={onGoToClipBuilder}>
          <Icon name="scissors" size={12} />
          <span>{i18n.t.studio.publishMediaGoClipBtn}</span>
        </button>
      </div>
    {/if}
  </div>
{/if}

<style>
  .publish-media-card {
    padding: 12px 13px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border-strong);
    background: var(--bg-inset);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .publish-media-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
    font-size: 13px;
  }

  .publish-media-badges {
    display: inline-flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
  }

  .publish-media-meta {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .publish-media-file {
    color: var(--text);
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 100%;
  }

  .publish-media-select-wrap {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .publish-media-empty {
    margin: 0;
    font-size: 12px;
    color: var(--text-muted);
  }

  .publish-media-warn {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
    padding: 8px 10px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--amber-border);
    background: var(--amber-soft);
    color: var(--text);
    font-size: 12px;
    line-height: 1.45;
  }
</style>
