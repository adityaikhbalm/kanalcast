<script lang="ts">
  import { onMount } from 'svelte';
  import { api, buildBrowserPreviewState, isTauriRuntime } from './lib/api';
  import Icon from './lib/components/Icon.svelte';
  import SidebarNav, {
    type NavSettingsTab,
    type NavTab,
  } from './lib/components/SidebarNav.svelte';
  import { i18n, type Locale } from './lib/i18n/index.svelte';
  import {
    buildCalendarDateDefaultLocal,
    computeNextSlotLocalDatetime,
  } from './lib/timezones';
  import type { AlgorithmReport, ScheduledJob, SystemStatus } from './lib/types';
  import {
    checkSignedAppUpdate,
    createInitialUpdateState,
    downloadAndInstallSignedUpdate,
    type AppUpdateState,
  } from './lib/updater';
  import DashboardView from './lib/views/DashboardView.svelte';
  import type AboutViewType from './lib/views/AboutView.svelte';
  import type CalendarViewType from './lib/views/CalendarView.svelte';
  import type SettingsViewType from './lib/views/SettingsView.svelte';
  import type StudioViewType from './lib/views/StudioView.svelte';
  import type TrendRadarViewType from './lib/views/TrendRadarView.svelte';

  let activeTab = $state<NavTab>('dashboard');
  let settingsTab = $state<NavSettingsTab>('accounts');
  let sidebarCollapsed = $state(false);

  let status = $state.raw<SystemStatus | null>(null);
  let report = $state.raw<AlgorithmReport | null>(null);
  let jobs = $state.raw<ScheduledJob[]>([]);
  let loading = $state(true);
  let loadError = $state<string | null>(null);
  let previewMode = $state(false);
  let savingTimezone = $state(false);
  let updateState = $state<AppUpdateState>(createInitialUpdateState());
  let startupUpdateChecked = false;
  let refreshSeq = 0;
  let jobsSeq = 0;
  let tzSeq = 0;

  let suggestedSlot = $state('');
  let suggestedSlotSeq = $state(0);
  let trendIdeaTitle = $state('');
  let trendIdeaIsShort = $state(false);
  let trendIdeaSeq = $state(0);
  let studioMounted = $state(false);
  // Reactive so the 90s idle-unmount $effect re-arms once Studio finishes rendering/saving.
  let studioCanUnmountWhenIdle = $state(true);
  let studioIdleUnmountTimer: ReturnType<typeof setTimeout> | null = null;
  let TrendRadarViewLazy = $state.raw<typeof TrendRadarViewType | null>(null);
  let StudioViewLazy = $state.raw<typeof StudioViewType | null>(null);
  let CalendarViewLazy = $state.raw<typeof CalendarViewType | null>(null);
  let SettingsViewLazy = $state.raw<typeof SettingsViewType | null>(null);
  let AboutViewLazy = $state.raw<typeof AboutViewType | null>(null);

  async function ensureTabLoaded(tab: NavTab) {
    try {
      if (tab === 'trends' && !TrendRadarViewLazy) {
        TrendRadarViewLazy = (await import('./lib/views/TrendRadarView.svelte')).default;
      } else if (tab === 'studio') {
        studioMounted = true;
        if (!StudioViewLazy) {
          StudioViewLazy = (await import('./lib/views/StudioView.svelte')).default;
        }
      } else if (tab === 'calendar' && !CalendarViewLazy) {
        CalendarViewLazy = (await import('./lib/views/CalendarView.svelte')).default;
      } else if (tab === 'settings' && !SettingsViewLazy) {
        SettingsViewLazy = (await import('./lib/views/SettingsView.svelte')).default;
      } else if (tab === 'about' && !AboutViewLazy) {
        AboutViewLazy = (await import('./lib/views/AboutView.svelte')).default;
      }
    } catch (err) {
      loadError = String(err);
    }
  }

  $effect(() => {
    void ensureTabLoaded(activeTab);
    if (activeTab === 'studio') {
      if (studioIdleUnmountTimer) {
        clearTimeout(studioIdleUnmountTimer);
        studioIdleUnmountTimer = null;
      }
      return;
    }
    if (studioMounted && studioCanUnmountWhenIdle) {
      if (studioIdleUnmountTimer) clearTimeout(studioIdleUnmountTimer);
      // Reclaim Studio keepalive RAM (~30-120 MB) after 90s away when clean and idle.
      studioIdleUnmountTimer = setTimeout(() => {
        studioIdleUnmountTimer = null;
        if (activeTab !== 'studio' && studioCanUnmountWhenIdle) {
          studioMounted = false;
        }
      }, 90_000);
    } else if (studioIdleUnmountTimer) {
      clearTimeout(studioIdleUnmountTimer);
      studioIdleUnmountTimer = null;
    }
    return () => {
      if (studioIdleUnmountTimer) {
        clearTimeout(studioIdleUnmountTimer);
        studioIdleUnmountTimer = null;
      }
    };
  });

  const SOCIAL_PLATFORMS = ['youtube', 'instagram', 'facebook', 'threads', 'tiktok'];
  let connectedPlatformsCount = $derived(
    status?.credentials.filter(
      (c) => SOCIAL_PLATFORMS.includes(c.platform) && c.configured && c.has_token,
    ).length ?? 0,
  );
  let ffmpegReady = $derived(Boolean(status?.ffmpeg_version));
  let aiOrWhisperReady = $derived(
    Boolean(
      status?.whisper_status?.ready ||
        status?.credentials.some((c) => c.platform === 'llm_assistant' && c.configured),
    ),
  );

  async function refreshJobs() {
    if (!isTauriRuntime()) return;
    const seq = ++jobsSeq;
    try {
      const next = await api.listJobs();
      if (seq === jobsSeq) {
        jobs = next;
      }
    } catch {
      // Keep previous jobs snapshot on transient refresh failure
    }
  }

  async function refreshStatusAndReport() {
    if (!isTauriRuntime()) return;
    const seq = ++refreshSeq;
    try {
      const [st, rep] = await Promise.all([api.getSystemStatus(), api.getAlgorithmReport()]);
      if (seq !== refreshSeq) return;
      status = st;
      report = rep;
      i18n.syncFromConfig(st.config.ui_language);
    } catch (err) {
      if (seq === refreshSeq) loadError = String(err);
    }
  }

  async function refreshAll() {
    const seq = ++refreshSeq;
    const jSeq = ++jobsSeq;
    loading = true;
    loadError = null;

    if (!isTauriRuntime()) {
      previewMode = true;
      const preview = buildBrowserPreviewState();
      status = preview.status;
      report = preview.report;
      jobs = preview.jobs;
      loading = false;
      return;
    }

    try {
      // Decouple Dashboard first paint from waiting on system status & jobs list.
      const reportPromise = api.getAlgorithmReport().then((rep) => {
        if (seq === refreshSeq) {
          report = rep;
          loading = false;
        }
        return rep;
      });
      const statusPromise = api.getSystemStatus().then((st) => {
        if (seq === refreshSeq) {
          status = st;
          i18n.syncFromConfig(st.config.ui_language);
          if (!startupUpdateChecked && st.config.auto_update_enabled !== false) {
            startupUpdateChecked = true;
            void checkForUpdates(true);
          }
        }
        return st;
      });
      const jobsPromise = api.listJobs().then((jb) => {
        if (jSeq === jobsSeq) {
          jobs = jb;
        }
        return jb;
      });
      await Promise.all([reportPromise, statusPromise, jobsPromise]);
    } catch (err) {
      if (seq === refreshSeq) {
        loadError = String(err);
      }
    } finally {
      if (seq === refreshSeq) {
        loading = false;
      }
    }
  }

  async function checkForUpdates(silent = false) {
    if (!isTauriRuntime()) {
      if (!silent) {
        updateState = {
          ...updateState,
          checking: false,
          previewNotice: true,
          error: null,
          lastCheckedAt: new Date().toISOString(),
        };
      }
      return;
    }
    if (updateState.checking || updateState.downloading) return;
    updateState = {
      ...updateState,
      checking: true,
      previewNotice: false,
      error: null,
      upToDate: false,
    };
    try {
      const res = await checkSignedAppUpdate();
      updateState = {
        ...updateState,
        checking: false,
        availableVersion: res.available ? res.version : null,
        releaseNotes: res.available ? res.notes : null,
        upToDate: !res.available,
        lastCheckedAt: new Date().toISOString(),
        dismissed: res.available ? false : updateState.dismissed,
      };
    } catch (err) {
      updateState = {
        ...updateState,
        checking: false,
        error: silent ? null : String(err),
        lastCheckedAt: new Date().toISOString(),
      };
    }
  }

  async function installAvailableUpdate() {
    if (updateState.checking || updateState.downloading) return;
    updateState = {
      ...updateState,
      downloading: true,
      downloadPercent: 0,
      error: null,
    };
    try {
      await downloadAndInstallSignedUpdate((pct) => {
        updateState = { ...updateState, downloadPercent: pct };
      });
      updateState = { ...updateState, downloading: false };
    } catch (err) {
      updateState = {
        ...updateState,
        downloading: false,
        error: String(err),
      };
    }
  }

  async function handleToggleAutoUpdate(enabled: boolean) {
    if (!status?.config) return;
    const nextCfg = { ...status.config, auto_update_enabled: enabled };
    if (isTauriRuntime()) {
      const updated = await api.saveConfig(nextCfg);
      if (status) {
        status = { ...status, config: updated };
      }
    } else {
      status = { ...status, config: nextCfg };
    }
  }

  async function handleLanguageChange(next: Locale) {
    i18n.set(next);
    if (isTauriRuntime() && status?.config) {
      try {
        const updated = await api.saveConfig({ ...status.config, ui_language: next });
        if (status) {
          status = { ...status, config: updated };
        }
      } catch {
        // Keep localStorage preference active even if config save fails
      }
    }
  }

  async function handleTimezoneChange(nextTz: string): Promise<boolean> {
    const clean = nextTz.trim();
    if (!clean || !status?.config || clean === status.config.timezone) {
      return true;
    }
    const seq = ++tzSeq;
    savingTimezone = true;
    try {
      if (isTauriRuntime()) {
        const updated = await api.saveConfig({ ...status.config, timezone: clean });
        const nextReport = await api.getAlgorithmReport();
        if (seq !== tzSeq) return false;
        if (status) {
          status = { ...status, config: updated };
        }
        report = nextReport;
      } else {
        status = { ...status, config: { ...status.config, timezone: clean } };
        if (report) {
          report = { ...report, timezone: clean };
        }
      }
      return true;
    } catch (err) {
      if (seq === tzSeq) loadError = String(err);
      return false;
    } finally {
      if (seq === tzSeq) savingTimezone = false;
    }
  }

  function nextDateForSlot(weekdayMon0: number, hour: number): string {
    return computeNextSlotLocalDatetime(
      weekdayMon0,
      hour,
      status?.config?.timezone || 'Asia/Jakarta',
    );
  }

  function handlePickSlot(weekday: number, hour: number) {
    suggestedSlot = nextDateForSlot(weekday, hour);
    suggestedSlotSeq += 1;
    selectTab('studio');
  }

  function handlePickCalendarDate(dateKey: string) {
    const clean = dateKey.trim();
    if (!/^\d{4}-\d{2}-\d{2}$/.test(clean)) {
      selectTab('studio');
      return;
    }
    suggestedSlot = buildCalendarDateDefaultLocal(clean);
    suggestedSlotSeq += 1;
    selectTab('studio');
  }

  function handleUseTrendIdea(titleHint: string, isShort: boolean) {
    trendIdeaTitle = titleHint;
    trendIdeaIsShort = isShort;
    trendIdeaSeq += 1;
    selectTab('studio');
  }

  function handleConsumeExternalSlot(seq: number) {
    if (seq === suggestedSlotSeq) {
      suggestedSlot = '';
    }
  }

  function handleConsumeTrendIdea(seq: number) {
    if (seq === trendIdeaSeq) {
      trendIdeaTitle = '';
    }
  }

  function selectTab(tab: NavTab) {
    activeTab = tab;
  }

  function openSettings(subTab: NavSettingsTab = 'accounts') {
    settingsTab = subTab;
    selectTab('settings');
  }

  onMount(() => {
    void refreshAll();
    const updatePoll = setInterval(() => {
      if (
        isTauriRuntime() &&
        status?.config.auto_update_enabled !== false &&
        !updateState.availableVersion
      ) {
        void checkForUpdates(true);
      }
    }, 60 * 60 * 1000);
    return () => clearInterval(updatePoll);
  });
</script>

<a class="skip-link" href="#main-content">{i18n.t.skipToContent}</a>

<div class="shell {sidebarCollapsed ? 'collapsed' : ''}">
  <SidebarNav
    {activeTab}
    {sidebarCollapsed}
    {status}
    jobsCount={jobs.length}
    availableUpdateVersion={updateState.availableVersion}
    {savingTimezone}
    onSelectTab={selectTab}
    onSetSidebarCollapsed={(collapsed) => (sidebarCollapsed = collapsed)}
    onOpenSettings={openSettings}
    onLanguageChange={handleLanguageChange}
    onTimezoneChange={handleTimezoneChange}
  />

  <!-- Main Workspace Canvas -->
  <main id="main-content" class="main">
    <div class="main-inner">
      {#if previewMode}
        <div class="banner banner-amber preview-banner" role="status">
          <div class="preview-body">
            <Icon name="alert" size={16} />
            <span>{i18n.t.chrome.previewBanner}</span>
          </div>
        </div>
      {/if}

      {#if updateState.availableVersion && !updateState.dismissed}
        <div class="banner banner-accent update-banner" role="status">
          <div class="update-banner-body">
            <Icon name="shield" size={16} />
            <span>
              {i18n.t.about.updatesBannerReady}
              <strong class="mono">v{updateState.availableVersion}</strong>
              {#if updateState.downloading}
                <span class="mono">({updateState.downloadPercent}%)</span>
              {/if}
              {#if updateState.error && activeTab !== 'about'}
                <span class="update-banner-err"> - {updateState.error}</span>
              {/if}
            </span>
          </div>
          <div class="update-banner-actions">
            {#if activeTab !== 'about'}
              <button type="button" class="btn btn-sm" onclick={() => selectTab('about')}>
                {i18n.t.about.updatesBannerDetailsBtn}
              </button>
            {/if}
            <button
              type="button"
              class="btn btn-primary btn-sm"
              disabled={updateState.checking || updateState.downloading}
              onclick={() => void installAvailableUpdate()}
            >
              {updateState.downloading
                ? `${i18n.t.about.updatesInstallingBtn} (${updateState.downloadPercent}%)`
                : i18n.t.about.updatesInstallBtn}
            </button>
            <button
              type="button"
              class="btn btn-sm btn-ghost"
              disabled={updateState.downloading}
              aria-label={i18n.t.chrome.dismissNotice}
              onclick={() => (updateState = { ...updateState, dismissed: true })}
            >
              <Icon name="close" size={14} />
            </button>
          </div>
        </div>
      {/if}

      {#if loadError && !(activeTab === 'dashboard' && !report)}
        <div class="banner banner-danger update-banner" role="alert">
          <div class="update-banner-body">
            <span>{loadError}</span>
          </div>
          <button
            type="button"
            class="btn btn-sm btn-ghost"
            aria-label={i18n.t.chrome.dismissNotice}
            onclick={() => (loadError = null)}
          >
            <Icon name="close" size={14} />
          </button>
        </div>
      {/if}

      {#if activeTab === 'dashboard'}
        <DashboardView
          {report}
          credentials={status?.credentials ?? []}
          {loading}
          {loadError}
          hasConnectedPlatform={connectedPlatformsCount > 0}
          {ffmpegReady}
          connectedCount={connectedPlatformsCount}
          totalPlatforms={SOCIAL_PLATFORMS.length}
          {aiOrWhisperReady}
          {savingTimezone}
          onRefresh={refreshAll}
          onChangeTimezone={async (tz) => {
            await handleTimezoneChange(tz);
          }}
          onPickBestSlot={handlePickSlot}
          onOpenSettings={() => openSettings('accounts')}
          onOpenAiSettings={() => openSettings('ai')}
          onOpenStudio={() => selectTab('studio')}
        />
      {:else if activeTab === 'trends'}
        {#if TrendRadarViewLazy}
          <TrendRadarViewLazy
            config={status?.config ?? null}
            onOpenSettings={() => openSettings('accounts')}
            onUseIdeaInStudio={handleUseTrendIdea}
          />
        {/if}
      {:else if activeTab === 'calendar'}
        {#if CalendarViewLazy}
          <CalendarViewLazy
            {jobs}
            onRefresh={refreshJobs}
            onOpenStudio={() => selectTab('studio')}
            onScheduleDate={handlePickCalendarDate}
            onOpenSettings={(sub) => openSettings(sub)}
          />
        {/if}
      {:else if activeTab === 'settings'}
        {#if SettingsViewLazy}
          <SettingsViewLazy
            {status}
            activeSubTab={settingsTab}
            onSubTabChange={(t) => (settingsTab = t)}
            onRefresh={refreshStatusAndReport}
            onChangeLanguage={handleLanguageChange}
          />
        {/if}
      {:else if activeTab === 'about'}
        {#if AboutViewLazy}
          <AboutViewLazy
            {status}
            {updateState}
            {connectedPlatformsCount}
            onCheckUpdate={() => void checkForUpdates(false)}
            onInstallUpdate={() => void installAvailableUpdate()}
            onToggleAutoUpdate={handleToggleAutoUpdate}
            onOpenSettings={() => openSettings('accounts')}
          />
        {/if}
      {/if}

      {#if studioMounted && StudioViewLazy}
        <div class="studio-keepalive" hidden={activeTab !== 'studio'}>
          <StudioViewLazy
            isActive={activeTab === 'studio'}
            config={status?.config ?? null}
            whisperStatus={status?.whisper_status ?? null}
            suggestedScheduleLocal={suggestedSlot}
            suggestedScheduleSeq={suggestedSlotSeq}
            trendIdeaTitle={trendIdeaTitle}
            trendIdeaIsShort={trendIdeaIsShort}
            trendIdeaSeq={trendIdeaSeq}
            onConsumeExternalSlot={handleConsumeExternalSlot}
            onConsumeTrendIdea={handleConsumeTrendIdea}
            onJobCreated={refreshJobs}
            onRefreshStatus={refreshStatusAndReport}
            onIdleStateChange={(canUnmount) => (studioCanUnmountWhenIdle = canUnmount)}
            onOpenAiSettings={() => openSettings('ai')}
            onOpenSettings={(sub) => openSettings(sub)}
          />
        </div>
      {/if}
    </div>
  </main>
</div>

<style>
  .studio-keepalive[hidden] {
    display: none;
  }

  .shell {
    display: grid;
    grid-template-columns: 236px minmax(0, 1fr);
    height: 100vh;
    height: 100dvh;
    overflow: hidden;
  }

  .shell.collapsed {
    grid-template-columns: 68px minmax(0, 1fr);
  }

  .main {
    overflow-y: auto;
    overflow-x: hidden;
    padding: 22px 26px 32px;
    min-width: 0;
  }

  .main-inner {
    max-width: 1440px;
    width: 100%;
    min-width: 0;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  .preview-banner {
    margin-bottom: 2px;
  }

  .preview-body {
    display: inline-flex;
    align-items: flex-start;
    gap: 9px;
  }

  .update-banner {
    margin-bottom: 16px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 10px;
  }

  .update-banner-body {
    display: inline-flex;
    align-items: center;
    gap: 9px;
    font-size: 13px;
  }

  .update-banner-actions {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  @media (max-width: 900px) {
    .shell,
    .shell.collapsed {
      grid-template-columns: 1fr;
      grid-template-rows: auto minmax(0, 1fr);
    }

    .main {
      padding: 16px 14px 28px;
    }
  }
</style>
