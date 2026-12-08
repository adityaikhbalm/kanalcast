<script lang="ts">
  import Icon from '../Icon.svelte';
  import { formatDuration } from '../../api';
  import { i18n } from '../../i18n/index.svelte';
  import type {
    ProjectImport,
    RenderProgressEvent,
    WhisperDownloadProgress,
    WhisperStatus,
  } from '../../types';

  interface Props {
    projectPathInput: string;
    project: ProjectImport | null;
    recentProjects: ProjectImport[];
    busyMessage: string | null;
    autoWhisperOnImport: boolean;
    narrationSource: 'none' | 'script_file' | 'whisper_audio';
    whisperStatus: WhisperStatus | null;
    activeContextLabel: string;
    saveIndicator: 'idle' | 'saving' | 'saved';
    appliedSlotNotice: string | null;
    showWhisperSetupBanner: boolean;
    downloadingWhisper: boolean;
    dismissedWhisperPrompt: boolean;
    whisperProgress: WhisperDownloadProgress | null;
    activeOfflineModelSizeMb: number;
    renderProgress: RenderProgressEvent | null;
    onImportPath: (path: string) => Promise<void> | void;
    onBrowseVideo: () => Promise<void> | void;
    onBrowseFolder: () => Promise<void> | void;
    onAttachScript: () => Promise<void> | void;
    onOpenProjectFile: () => Promise<void> | void;
    onSaveProjectFile: () => Promise<void> | void;
    onToggleAutoWhisper: (checked: boolean) => void;
    onClearScript: () => void;
    onResumeProject: (rp: ProjectImport) => Promise<void> | void;
    onRemoveRecentProject: (id: string) => Promise<void> | void;
    onQuickDownloadWhisper: () => Promise<void> | void;
    onOpenAiSettings: () => void;
    onCancelRender?: () => Promise<void> | void;
  }

  let {
    projectPathInput = $bindable(),
    project,
    recentProjects,
    busyMessage,
    autoWhisperOnImport,
    narrationSource,
    whisperStatus,
    activeContextLabel,
    saveIndicator,
    appliedSlotNotice = $bindable(),
    showWhisperSetupBanner,
    downloadingWhisper,
    dismissedWhisperPrompt = $bindable(),
    whisperProgress,
    activeOfflineModelSizeMb,
    renderProgress,
    onImportPath,
    onBrowseVideo,
    onBrowseFolder,
    onAttachScript,
    onOpenProjectFile,
    onSaveProjectFile,
    onToggleAutoWhisper,
    onClearScript,
    onResumeProject,
    onRemoveRecentProject,
    onQuickDownloadWhisper,
    onOpenAiSettings,
    onCancelRender,
  }: Props = $props();
  const RECENT_INITIAL_CAP = 8;
  let showAllRecent = $state(false);
  let visibleRecentProjects = $derived(
    showAllRecent ? recentProjects : recentProjects.slice(0, RECENT_INITIAL_CAP),
  );
</script>

<!-- Source Import Bar -->
<section class="panel import-panel">
  <div class="import-bar">
    <div class="import-left">
      <label class="field-label" for="proj-path">{i18n.t.studio.sourceLabel}</label>
      <div class="path-input-row">
        <input
          id="proj-path"
          class="input mono"
          placeholder={i18n.t.studio.sourcePlaceholder}
          bind:value={projectPathInput}
          onkeydown={(e) => {
            if (e.key === 'Enter') void onImportPath(projectPathInput);
          }}
        />
        <button
          type="button"
          class="btn btn-sm load-path-btn"
          onclick={() => void onImportPath(projectPathInput)}
          disabled={!projectPathInput.trim() || Boolean(busyMessage)}
        >
          {i18n.t.studio.loadPathBtn}
        </button>
      </div>
    </div>
    <div class="import-actions">
      <button
        type="button"
        class="btn btn-primary"
        onclick={() => void onBrowseVideo()}
        disabled={Boolean(busyMessage)}
      >
        <Icon name="film" size={15} />
        <span>{i18n.t.studio.pickVideo}</span>
      </button>
      <button
        type="button"
        class="btn"
        onclick={() => void onBrowseFolder()}
        disabled={Boolean(busyMessage)}
      >
        <Icon name="folder" size={15} />
        <span>{i18n.t.studio.pickFolder}</span>
      </button>
      <button
        type="button"
        class="btn"
        onclick={() => void onAttachScript()}
        disabled={!project || Boolean(busyMessage)}
      >
        <span>{i18n.t.studio.pickScriptBtn}</span>
      </button>
      <button
        type="button"
        class="btn"
        onclick={() => void onOpenProjectFile()}
        disabled={Boolean(busyMessage)}
      >
        <Icon name="folder" size={14} />
        <span>{i18n.t.studio.openProjectFileBtn}</span>
      </button>
      <button
        type="button"
        class="btn"
        onclick={() => void onSaveProjectFile()}
        disabled={!project || Boolean(busyMessage)}
      >
        <Icon name="save" size={14} />
        <span>{i18n.t.studio.saveProjectFileBtn}</span>
      </button>
    </div>
  </div>

  <div class="auto-whisper-row">
    <label class="studio-check">
      <input
        type="checkbox"
        checked={autoWhisperOnImport}
        onchange={(e) => onToggleAutoWhisper(e.currentTarget.checked)}
      />
      <span>{i18n.t.studio.autoWhisperToggleLabel}</span>
    </label>
  </div>

  {#if project}
    <div class="context-bar">
      <span class="recent-label">{i18n.t.studio.contextSourceLabel}</span>
      <span
        class="tag {narrationSource === 'script_file' || narrationSource === 'whisper_audio'
          ? 'tag-accent'
          : whisperStatus?.ready
            ? 'tag-neutral'
            : 'tag-amber'}"
      >
        {activeContextLabel}
      </span>
      {#if narrationSource === 'script_file'}
        <button
          type="button"
          class="btn btn-sm btn-ghost"
          onclick={onClearScript}
          aria-label={i18n.t.studio.clearScriptAria}
        >
          <Icon name="close" size={12} />
        </button>
      {/if}
      {#if saveIndicator !== 'idle'}
        <span class="tag {saveIndicator === 'saving' ? 'tag-amber' : 'tag-neutral'} save-badge">
          {saveIndicator === 'saving'
            ? i18n.t.studio.workspaceSaving
            : i18n.t.studio.workspaceAutoSaved}
        </span>
      {/if}
    </div>
  {/if}

  {#if recentProjects.length > 0}
    <div class="recent-bar">
      <span class="recent-label">{i18n.t.studio.recentProjectsLabel}</span>
      <div class="recent-list">
        {#each visibleRecentProjects as rp (rp.id)}
          <div class="recent-pill {project?.id === rp.id ? 'active' : ''}">
            <button
              type="button"
              class="recent-open"
              onclick={() => void onResumeProject(rp)}
              title={rp.root_dir}
            >
              <span class="recent-name">{rp.name}</span>
              {#if rp.probe}
                <span class="mono recent-dur">{formatDuration(rp.probe.duration_sec)}</span>
              {/if}
            </button>
            <button
              type="button"
              class="recent-del"
              aria-label={`${i18n.t.studio.deleteProjectAria}: ${rp.name}`}
              onclick={() => void onRemoveRecentProject(rp.id)}
            >
              <Icon name="close" size={12} />
            </button>
          </div>
        {/each}
        {#if recentProjects.length > RECENT_INITIAL_CAP}
          <button
            type="button"
            class="btn btn-sm btn-ghost"
            onclick={() => (showAllRecent = !showAllRecent)}
          >
            {showAllRecent
              ? i18n.t.chrome.showLessBtn
              : `${i18n.t.chrome.showMoreBtn} (+${recentProjects.length - RECENT_INITIAL_CAP})`}
          </button>
        {/if}
      </div>
    </div>
  {/if}
</section>

{#if appliedSlotNotice}
  <div class="banner banner-accent" role="status">
    <div class="inline-row">
      <Icon name="clock" size={15} />
      <span>
        {i18n.t.studio.slotAppliedNotice}
        <strong class="mono">{appliedSlotNotice}</strong>
      </span>
    </div>
    <button type="button" class="btn btn-sm btn-ghost" onclick={() => (appliedSlotNotice = null)}>
      <Icon name="close" size={14} />
      <span class="sr-only">{i18n.t.chrome.dismissNotice}</span>
    </button>
  </div>
{/if}

{#if showWhisperSetupBanner || downloadingWhisper}
  <section class="panel whisper-guide-banner" aria-label={i18n.t.studio.whisperPromptTitle}>
    <div class="whisper-guide-head">
      <div class="inline-row">
        <Icon name="alert" size={16} />
        <strong>{i18n.t.studio.whisperPromptTitle}</strong>
      </div>
      {#if !downloadingWhisper}
        <button
          type="button"
          class="btn btn-sm btn-ghost"
          onclick={() => (dismissedWhisperPrompt = true)}
        >
          <Icon name="close" size={14} />
          <span class="sr-only">{i18n.t.chrome.dismissNotice}</span>
        </button>
      {/if}
    </div>

    <p class="whisper-guide-body">{i18n.t.studio.whisperPromptBody}</p>

    {#if downloadingWhisper && whisperProgress}
      <div class="dl-progress-box" role="status" aria-live="polite">
        <div class="label-row">
          <span class="mono dl-stage">
            {i18n.t.studio.whisperDownloadingMsg} ({whisperProgress.stage})
          </span>
          <span class="mono dl-stage">
            {whisperProgress.percent}%
            {#if whisperProgress.total_mb > 0}
              ({whisperProgress.downloaded_mb.toFixed(1)}/{whisperProgress.total_mb.toFixed(0)} MB)
            {/if}
          </span>
        </div>
        <div class="dl-track">
          <div class="dl-fill" style={`width: ${whisperProgress.percent}%;`}></div>
        </div>
      </div>
    {:else}
      <div class="whisper-guide-actions">
        <button
          type="button"
          class="btn btn-primary btn-sm"
          onclick={() => void onQuickDownloadWhisper()}
        >
          {i18n.t.studio.whisperDownloadQuickBtn} (~{activeOfflineModelSizeMb} MB)
        </button>
        <button type="button" class="btn btn-sm" onclick={() => void onAttachScript()}>
          {i18n.t.studio.pickScriptBtn}
        </button>
        <button type="button" class="btn btn-sm" onclick={onOpenAiSettings}>
          <Icon name="sliders" size={13} />
          <span>{i18n.t.studio.whisperOpenSettingsBtn}</span>
        </button>
        <button
          type="button"
          class="btn btn-sm btn-ghost"
          onclick={() => (dismissedWhisperPrompt = true)}
        >
          {i18n.t.studio.whisperContinueMetaBtn}
        </button>
      </div>
    {/if}
  </section>
{/if}

{#if busyMessage}
  <div class="banner banner-amber" role="status" aria-live="polite">
    <div class="busy-stack">
      <div class="busy-head">
        <span>{busyMessage}</span>
        {#if onCancelRender}
          <button
            type="button"
            class="btn btn-sm btn-danger"
            onclick={() => void onCancelRender?.()}
          >
            <Icon name="close" size={12} />
            <span>{i18n.t.studio.cancelRenderBtn}</span>
          </button>
        {/if}
      </div>
      {#if renderProgress}
        <div class="render-prog-meta mono">
          <span>
            {renderProgress.stage === 'silence_scan'
              ? i18n.t.studio.renderStageSilence
              : renderProgress.stage === 'face_track'
                ? i18n.t.studio.renderStageTrack
                : renderProgress.stage.startsWith('render:')
                  ? `${i18n.t.studio.renderStageEncode} (${renderProgress.stage.slice(7)})`
                  : i18n.t.studio.renderStagePrepare}
          </span>
          <span>
            {renderProgress.percent}%
            {#if renderProgress.speed}
              · {renderProgress.speed}
            {/if}
          </span>
        </div>
        <div class="dl-track">
          <div class="dl-fill" style={`width: ${renderProgress.percent}%;`}></div>
        </div>
      {/if}
    </div>
  </div>
{/if}

<style>
  .import-panel {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .import-bar {
    display: flex;
    gap: 12px;
    align-items: flex-end;
    flex-wrap: wrap;
  }

  .import-left {
    flex: 1 1 320px;
    min-width: 0;
  }

  .path-input-row {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .path-input-row .input {
    flex: 1 1 auto;
    min-width: 0;
  }

  .load-path-btn {
    flex-shrink: 0;
    white-space: nowrap;
  }

  .import-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .auto-whisper-row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  .context-bar {
    padding-top: 10px;
    border-top: 1px solid var(--border);
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }

  .save-badge {
    margin-left: auto;
  }

  .recent-bar {
    padding-top: 10px;
    border-top: 1px solid var(--border);
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }

  .recent-label {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-muted);
    white-space: nowrap;
  }

  .recent-list {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    min-width: 0;
  }

  .recent-pill {
    display: inline-flex;
    align-items: stretch;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    overflow: hidden;
    max-width: 240px;
  }

  .recent-pill.active {
    border-color: var(--accent);
    background: var(--accent-soft);
  }

  .recent-open {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 5px 9px;
    border: none;
    background: transparent;
    color: var(--text);
    font-size: 12px;
    font-weight: 600;
    min-width: 0;
  }

  .recent-open:hover {
    background: var(--bg-hover);
  }

  .recent-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .recent-dur {
    font-size: 11px;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .recent-del {
    display: inline-grid;
    place-items: center;
    width: 26px;
    border: none;
    border-left: 1px solid var(--border);
    background: transparent;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .recent-del:hover {
    background: var(--bg-hover);
    color: var(--danger);
  }

  .inline-row {
    display: inline-flex;
    align-items: center;
    gap: 7px;
  }

  .whisper-guide-banner {
    border-color: var(--amber-border);
    background: var(--amber-soft);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .whisper-guide-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .whisper-guide-body {
    margin: 0;
    font-size: 13px;
    color: var(--text-secondary);
    line-height: 1.45;
  }

  .whisper-guide-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .dl-stage {
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .busy-stack {
    display: flex;
    flex-direction: column;
    gap: 6px;
    width: 100%;
  }

  .busy-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }

  .render-prog-meta {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 8px;
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  @media (max-width: 640px) {
    .recent-open,
    .recent-del {
      min-height: 44px;
    }
    .recent-del {
      width: 38px;
    }
    .path-input-row {
      flex-wrap: wrap;
    }
  }
</style>
