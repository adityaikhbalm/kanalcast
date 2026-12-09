<script lang="ts">
  import { i18n } from '../i18n/index.svelte';
  import { requiredVisionModelsFor } from '../studioWorkspace';
  import type { VisionDownloadProgress, VisionStatus } from '../types';
  import DownloadProgressBox from './DownloadProgressBox.svelte';
  import Icon from './Icon.svelte';

  interface Props {
    subjectMode: string;
    modelTier: string;
    visionStatus: VisionStatus | null;
    downloading: boolean;
    progress: VisionDownloadProgress | null;
    compact?: boolean;
    subjectLabel?: string;
    tierLabel?: string;
    idPrefix?: string;
    onSubjectChange: (next: string) => void;
    onTierChange: (next: string) => void;
    onDownloadPack: () => Promise<void> | void;
    onDeleteModel: (modelId: string) => Promise<void> | void;
  }

  let {
    subjectMode,
    modelTier,
    visionStatus,
    downloading,
    progress,
    compact = false,
    subjectLabel = i18n.t.studio.visionSubjectLabel,
    tierLabel = i18n.t.studio.visionTierLabel,
    idPrefix = 'vision',
    onSubjectChange,
    onTierChange,
    onDownloadPack,
    onDeleteModel,
  }: Props = $props();

  let manageOpen = $state(false);
  let confirmDeleteId = $state<string | null>(null);
  let deletingId = $state<string | null>(null);

  let requiredIds = $derived(requiredVisionModelsFor(subjectMode, modelTier));
  let installedModels = $derived((visionStatus?.models ?? []).filter((m) => m.installed));
  let activeReady = $derived(
    requiredIds.every((id) => installedModels.some((m) => m.id === id)),
  );
  let missingMb = $derived(
    requiredIds.reduce((sum, id) => {
      const m = visionStatus?.models.find((x) => x.id === id);
      return sum + (m && !m.installed ? m.size_mb : 0);
    }, 0),
  );

  async function handleDeleteClick(modelId: string) {
    if (confirmDeleteId !== modelId) {
      confirmDeleteId = modelId;
      return;
    }
    confirmDeleteId = null;
    deletingId = modelId;
    try {
      await onDeleteModel(modelId);
    } finally {
      deletingId = null;
    }
  }
</script>

<div class="vision-pack-wrap">
  <div class="grid-2">
    <div>
      <label class="field-label" for="{idPrefix}-subject">{subjectLabel}</label>
      <select
        id="{idPrefix}-subject"
        class="select"
        value={subjectMode}
        onchange={(e) => onSubjectChange(e.currentTarget.value)}
      >
        <option value="auto">{i18n.t.studio.visionSubjectAuto}</option>
        <option value="human_animal">{i18n.t.studio.visionSubjectHumanAnimal}</option>
        <option value="anime_character">{i18n.t.studio.visionSubjectAnime}</option>
      </select>
    </div>
    <div>
      <label class="field-label" for="{idPrefix}-tier">{tierLabel}</label>
      <select
        id="{idPrefix}-tier"
        class="select"
        value={modelTier}
        onchange={(e) => onTierChange(e.currentTarget.value)}
      >
        <option value="light">{i18n.t.studio.visionTierLight}</option>
        <option value="medium">{i18n.t.studio.visionTierMedium}</option>
        <option value="heavy">{i18n.t.studio.visionTierHeavy}</option>
      </select>
    </div>
  </div>

  {#if downloading && progress}
    <DownloadProgressBox
      label={`${i18n.t.studio.visionDownloadingBtn} (${progress.model_id})`}
      percent={progress.percent}
      meta={progress.total_mb > 0
        ? `${progress.downloaded_mb.toFixed(1)}/${progress.total_mb.toFixed(0)} MB`
        : ''}
      {compact}
    />
  {:else}
    <div class="inline-row">
      {#if activeReady}
        {#if !compact}
          <button type="button" class="btn btn-sm" disabled>
            <Icon name="check" size={14} />
            <span>{i18n.t.settings.visionPackReadyBtn}</span>
          </button>
        {/if}
      {:else}
        <button
          type="button"
          class="btn btn-primary btn-sm"
          disabled={downloading}
          onclick={() => void onDownloadPack()}
        >
          <span>
            {compact
              ? `${i18n.t.studio.visionDownloadPackBtn} (~${Math.max(1, Math.round(missingMb))} MB)`
              : `${i18n.t.settings.visionDownloadPackBtn} (~${Math.max(1, Math.round(missingMb))} MB)`}
          </span>
        </button>
      {/if}

      {#if compact && installedModels.length > 0}
        <button
          type="button"
          class="btn btn-sm btn-ghost"
          onclick={() => (manageOpen = !manageOpen)}
        >
          {i18n.t.studio.visionManageModelsToggle}
        </button>
      {/if}
    </div>
  {/if}

  {#if installedModels.length > 0 && (!compact || manageOpen)}
    <div class="vp-installed">
      {#if !compact}
        <span class="field-label">{i18n.t.settings.visionModelsHeading}</span>
      {/if}
      {#each installedModels as vm}
        {@const isInPack = requiredIds.includes(vm.id)}
        <div class="vp-installed-row">
          <div class="vp-installed-meta">
            <strong class="mono vp-name">{vm.id}</strong>
            {#if !compact}
              <span class="tag {isInPack ? 'tag-accent' : 'tag-neutral'}">
                {vm.label} (~{vm.size_mb} MB)
              </span>
            {:else}
              <span class="mono vp-size">(~{vm.size_mb} MB)</span>
            {/if}
          </div>
          <button
            type="button"
            class="btn btn-sm {confirmDeleteId === vm.id ? 'btn-danger' : 'btn-ghost'}"
            disabled={deletingId === vm.id}
            onclick={() => void handleDeleteClick(vm.id)}
          >
            {confirmDeleteId === vm.id
              ? i18n.t.studio.visionConfirmDeleteBtn
              : i18n.t.studio.visionDeleteModelBtn}
          </button>
        </div>
      {/each}
    </div>
  {/if}
</div>

<style>
  .vision-pack-wrap {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .vp-installed {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 10px 12px;
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    border: 1px solid var(--border);
  }

  .vp-installed-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
  }

  .vp-installed-meta {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .vp-name,
  .vp-size {
    font-size: 12px;
  }

  .vp-size {
    color: var(--text-muted);
  }
</style>
