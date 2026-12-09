<script lang="ts">
  import { onMount } from 'svelte';
  import { APP_VERSION, api, buildBrowserPreviewState, isTauriRuntime } from './lib/api';
  import BrandMark from './lib/components/BrandMark.svelte';
  import Icon, { type IconName } from './lib/components/Icon.svelte';
  import TimezoneQuickSelect from './lib/components/TimezoneQuickSelect.svelte';
  import { focusTrap } from './lib/focusTrap';
  import { i18n, type Locale } from './lib/i18n/index.svelte';
  import {
    buildCalendarDateDefaultLocal,
    computeNextSlotLocalDatetime,
    formatTimezoneCompact,
  } from './lib/timezones';
  import { theme } from './lib/theme.svelte';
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

  type Tab = 'dashboard' | 'trends' | 'studio' | 'calendar' | 'settings' | 'about';
  type SettingsTab = 'accounts' | 'ai' | 'brand' | 'advanced';

  let activeTab = $state<Tab>('dashboard');
  let settingsTab = $state<SettingsTab>('accounts');
  let sidebarCollapsed = $state(false);
  let mobileMenuOpen = $state(false);
  let mobileTriggerEl: HTMLButtonElement | null = $state(null);
  let mobileCloseEl: HTMLButtonElement | null = $state(null);

  let status = $state.raw<SystemStatus | null>(null);
  let report = $state.raw<AlgorithmReport | null>(null);
  let jobs = $state.raw<ScheduledJob[]>([]);
  let loading = $state(true);
  let loadError = $state<string | null>(null);
  let previewMode = $state(false);
  let savingTimezone = $state(false);
  let tzPopoverOpen = $state(false);
  let tzPopoverVisible = $derived(tzPopoverOpen && !sidebarCollapsed);
  let tzTriggerEl: HTMLButtonElement | null = $state(null);
  let tzCloseEl: HTMLButtonElement | null = $state(null);
  let updateState = $state<AppUpdateState>(createInitialUpdateState());
  let startupUpdateChecked = false;
  let refreshSeq = 0;
  let tzSeq = 0;

  let suggestedSlot = $state('');
  let suggestedSlotSeq = $state(0);
  let trendIdeaTitle = $state('');
  let trendIdeaIsShort = $state(false);
  let trendIdeaSeq = $state(0);
  let studioMounted = $state(false);
  let studioCanUnmountWhenIdle = true;
  let studioIdleUnmountTimer: ReturnType<typeof setTimeout> | null = null;
  let TrendRadarViewLazy = $state.raw<typeof TrendRadarViewType | null>(null);
  let StudioViewLazy = $state.raw<typeof StudioViewType | null>(null);
  let CalendarViewLazy = $state.raw<typeof CalendarViewType | null>(null);
  let SettingsViewLazy = $state.raw<typeof SettingsViewType | null>(null);
  let AboutViewLazy = $state.raw<typeof AboutViewType | null>(null);

  async function ensureTabLoaded(tab: Tab) {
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
    if (studioMounted) {
      if (studioIdleUnmountTimer) clearTimeout(studioIdleUnmountTimer);
      // Reclaim Studio keepalive RAM (~30-120 MB) after 90s away when clean and idle.
      studioIdleUnmountTimer = setTimeout(() => {
        studioIdleUnmountTimer = null;
        if (activeTab !== 'studio' && studioCanUnmountWhenIdle) {
          studioMounted = false;
        }
      }, 90_000);
    }
    return () => {
      if (studioIdleUnmountTimer) {
        clearTimeout(studioIdleUnmountTimer);
        studioIdleUnmountTimer = null;
      }
    };
  });

  let tzWrapEl: HTMLDivElement | null = $state(null);

  function closeTzPopover(restoreFocus = false) {
    tzPopoverOpen = false;
    if (restoreFocus) {
      queueMicrotask(() => tzTriggerEl?.focus());
    }
  }

  function handleWindowPointerDown(e: MouseEvent) {
    if (!tzPopoverVisible) return;
    const target = e.target as Node | null;
    if (tzWrapEl && target && !tzWrapEl.contains(target)) {
      closeTzPopover(false);
    }
  }

  const SOCIAL_PLATFORMS = ['youtube', 'instagram', 'facebook', 'threads', 'tiktok'];
  let connectedPlatformsCount = $derived(
    status?.credentials.filter((c) => SOCIAL_PLATFORMS.includes(c.platform) && c.has_token).length ?? 0,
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
    try {
      jobs = await api.listJobs();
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
        if (seq === refreshSeq) {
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
    if (updateState.downloading) return;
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
      status = { ...status, config: updated };
    } else {
      status = { ...status, config: nextCfg };
    }
  }

  async function handleLanguageChange(next: Locale) {
    i18n.set(next);
    if (isTauriRuntime() && status?.config) {
      try {
        const updated = await api.saveConfig({ ...status.config, ui_language: next });
        status = { ...status, config: updated };
      } catch {
        // Keep localStorage preference active even if config save fails
      }
    }
  }

  async function handleTimezoneChange(nextTz: string) {
    const clean = nextTz.trim();
    if (!clean || !status?.config || clean === status.config.timezone) {
      closeTzPopover();
      return;
    }
    const seq = ++tzSeq;
    savingTimezone = true;
    try {
      if (isTauriRuntime()) {
        const updated = await api.saveConfig({ ...status.config, timezone: clean });
        const nextReport = await api.getAlgorithmReport();
        if (seq !== tzSeq) return;
        status = { ...status, config: updated };
        report = nextReport;
      } else {
        status = { ...status, config: { ...status.config, timezone: clean } };
        if (report) {
          report = { ...report, timezone: clean };
        }
      }
      closeTzPopover(true);
    } catch (err) {
      if (seq === tzSeq) loadError = String(err);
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

  function selectTab(tab: Tab) {
    activeTab = tab;
    if (mobileMenuOpen) {
      closeMobileMenu();
    }
  }

  function openSettings(subTab: SettingsTab = 'accounts') {
    settingsTab = subTab;
    selectTab('settings');
  }

  function openMobileMenu() {
    sidebarCollapsed = false;
    mobileMenuOpen = true;
    queueMicrotask(() => mobileCloseEl?.focus());
  }

  function closeMobileMenu() {
    mobileMenuOpen = false;
    mobileTriggerEl?.focus();
  }

  function handleWindowKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      if (tzPopoverVisible) {
        e.preventDefault();
        closeTzPopover(true);
        return;
      }
      if (mobileMenuOpen) {
        e.preventDefault();
        closeMobileMenu();
      }
    }
  }

  const workspaceNav: { id: Tab; icon: IconName; label: () => string }[] = [
    { id: 'dashboard', icon: 'pulse', label: () => i18n.t.nav.dashboard },
    { id: 'trends', icon: 'trend', label: () => i18n.t.nav.trends },
    { id: 'studio', icon: 'frame', label: () => i18n.t.nav.studio },
    { id: 'calendar', icon: 'calendar', label: () => i18n.t.nav.calendar },
  ];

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

<svelte:window onkeydown={handleWindowKeydown} onpointerdown={handleWindowPointerDown} />

<a class="skip-link" href="#main-content">{i18n.t.skipToContent}</a>

<div class="shell {sidebarCollapsed ? 'collapsed' : ''}">
  <!-- Mobile / Narrow Top Chrome -->
  <header class="mobile-bar">
    <button
      bind:this={mobileTriggerEl}
      type="button"
      class="btn btn-sm mobile-menu-btn"
      aria-expanded={mobileMenuOpen}
      aria-controls="studio-sidebar"
      aria-label={i18n.t.nav.openMenu}
      onclick={() => (mobileMenuOpen ? closeMobileMenu() : openMobileMenu())}
    >
      <Icon name="menu" size={16} />
      <span>{i18n.t.nav.menuLabel}</span>
    </button>

    <div class="mobile-brand">
      <BrandMark size={26} />
      <span class="brand-name">KanalCast</span>
    </div>

    <div class="mobile-controls">
      <div class="lang-switch" role="group" aria-label={i18n.t.chrome.languageMenuAria}>
        <button
          type="button"
          class="lang-opt {i18n.locale === 'id' ? 'active' : ''}"
          aria-pressed={i18n.locale === 'id'}
          onclick={() => void handleLanguageChange('id')}
        >
          ID
        </button>
        <button
          type="button"
          class="lang-opt {i18n.locale === 'en' ? 'active' : ''}"
          aria-pressed={i18n.locale === 'en'}
          onclick={() => void handleLanguageChange('en')}
        >
          EN
        </button>
      </div>

      <button
        type="button"
        class="icon-btn"
        aria-label={theme.mode === 'dark'
          ? i18n.t.chrome.switchToLight
          : i18n.t.chrome.switchToDark}
        onclick={() => theme.toggle()}
      >
        <Icon name={theme.mode === 'dark' ? 'sun' : 'moon'} size={15} />
      </button>
    </div>
  </header>

  {#if mobileMenuOpen}
    <button
      type="button"
      class="drawer-backdrop"
      aria-label={i18n.t.nav.closeMenu}
      onclick={closeMobileMenu}
    ></button>
  {/if}

  <!-- Broadcast Navigation Rail -->
  <aside
    id="studio-sidebar"
    class="sidebar {mobileMenuOpen ? 'open' : ''}"
    aria-label={i18n.t.nav.primaryNavAria}
    use:focusTrap={{
      active: mobileMenuOpen,
      onEscape: closeMobileMenu,
      restoreFocus: true,
      initialFocus: mobileCloseEl,
    }}
  >
    <div class="brand-row">
      <div class="brand">
        <BrandMark size={32} />
        {#if !sidebarCollapsed}
          <div class="brand-text">
            <div class="brand-name">KanalCast</div>
            <div class="brand-sub mono">v{status?.version ?? APP_VERSION}</div>
          </div>
        {/if}
      </div>

      <button
        type="button"
        class="icon-btn collapse-btn"
        aria-expanded={!sidebarCollapsed}
        aria-label={sidebarCollapsed ? i18n.t.nav.expandSidebar : i18n.t.nav.collapseSidebar}
        title={sidebarCollapsed ? i18n.t.nav.expandSidebar : i18n.t.nav.collapseSidebar}
        onclick={() => {
          sidebarCollapsed = !sidebarCollapsed;
          if (sidebarCollapsed) tzPopoverOpen = false;
        }}
      >
        <Icon name="sidebar" size={15} />
      </button>

      <button
        bind:this={mobileCloseEl}
        type="button"
        class="icon-btn mobile-close-btn"
        aria-label={i18n.t.nav.closeMenu}
        onclick={closeMobileMenu}
      >
        <Icon name="close" size={16} />
      </button>
    </div>

    <nav class="nav" aria-label={i18n.t.nav.groupWorkspace}>
      {#if !sidebarCollapsed}
        <div class="nav-group-label">{i18n.t.nav.groupWorkspace}</div>
      {/if}

      {#each workspaceNav as item}
        {@const isActive = activeTab === item.id}
        <button
          type="button"
          class="nav-item {isActive ? 'active' : ''}"
          aria-current={isActive ? 'page' : undefined}
          title={sidebarCollapsed ? item.label() : undefined}
          aria-label={item.label()}
          onclick={() => selectTab(item.id)}
        >
          <span class="nav-signal" aria-hidden="true"></span>
          <Icon name={item.icon} size={17} />
          {#if !sidebarCollapsed}
            <span class="nav-label">{item.label()}</span>
            {#if item.id === 'calendar'}
              <span class="nav-count mono">{jobs.length}</span>
            {/if}
          {/if}
        </button>
      {/each}

      {#if !sidebarCollapsed}
        <div class="nav-group-label system-group">{i18n.t.nav.groupSystem}</div>
      {:else}
        <div class="nav-divider" aria-hidden="true"></div>
      {/if}

      <button
        type="button"
        class="nav-item {activeTab === 'settings' ? 'active' : ''}"
        aria-current={activeTab === 'settings' ? 'page' : undefined}
        title={sidebarCollapsed ? i18n.t.nav.settings : undefined}
        aria-label={i18n.t.nav.settings}
        onclick={() => selectTab('settings')}
      >
        <span class="nav-signal" aria-hidden="true"></span>
        <Icon name="sliders" size={17} />
        {#if !sidebarCollapsed}
          <span class="nav-label">{i18n.t.nav.settings}</span>
        {/if}
      </button>

      <button
        type="button"
        class="nav-item {activeTab === 'about' ? 'active' : ''}"
        aria-current={activeTab === 'about' ? 'page' : undefined}
        title={sidebarCollapsed ? i18n.t.nav.about : undefined}
        aria-label={i18n.t.nav.about}
        onclick={() => selectTab('about')}
      >
        <span class="nav-signal" aria-hidden="true"></span>
        <Icon name="info" size={17} />
        {#if !sidebarCollapsed}
          <span class="nav-label">{i18n.t.nav.about}</span>
          {#if updateState.availableVersion}
            <span class="nav-update-dot" aria-label={i18n.t.about.updateDotAria}></span>
          {/if}
        {:else if updateState.availableVersion}
          <span class="nav-update-dot collapsed-dot" aria-label={i18n.t.about.updateDotAria}></span>
        {/if}
      </button>
    </nav>

    <div class="side-foot">
      <!-- Language & Theme Control Dock -->
      <div class="utility-dock {sidebarCollapsed ? 'stacked' : ''}">
        <div class="lang-control">
          {#if !sidebarCollapsed}
            <span class="util-icon" aria-hidden="true">
              <Icon name="globe" size={14} />
            </span>
          {/if}
          <div class="lang-switch" role="group" aria-label={i18n.t.chrome.languageMenuAria}>
            <button
              type="button"
              class="lang-opt {i18n.locale === 'id' ? 'active' : ''}"
              aria-pressed={i18n.locale === 'id'}
              onclick={() => void handleLanguageChange('id')}
            >
              ID
            </button>
            <button
              type="button"
              class="lang-opt {i18n.locale === 'en' ? 'active' : ''}"
              aria-pressed={i18n.locale === 'en'}
              onclick={() => void handleLanguageChange('en')}
            >
              EN
            </button>
          </div>
        </div>

        <button
          type="button"
          class="icon-btn theme-btn"
          aria-label={theme.mode === 'dark'
            ? i18n.t.chrome.switchToLight
            : i18n.t.chrome.switchToDark}
          title={theme.mode === 'dark'
            ? i18n.t.chrome.switchToLight
            : i18n.t.chrome.switchToDark}
          onclick={() => theme.toggle()}
        >
          <Icon name={theme.mode === 'dark' ? 'sun' : 'moon'} size={15} />
        </button>
      </div>

      <!-- Separate Engine Telemetry (FFmpeg) & Quick Timezone Control -->
      <div class="telemetry-wrap">
        <button
          type="button"
          class="ffmpeg-row {status?.ffmpeg_version ? 'ok' : 'warn'} {sidebarCollapsed ? 'centered' : ''}"
          title={status?.ffmpeg_version ?? status?.ffmpeg_error ?? i18n.t.chrome.ffmpegCheck}
          aria-label={status?.ffmpeg_version ? i18n.t.chrome.ffmpegReady : i18n.t.chrome.ffmpegCheck}
          onclick={() => openSettings('advanced')}
        >
          <span
            class="ff-dot {status?.ffmpeg_version ? 'ok' : 'warn'}"
            aria-hidden="true"
          ></span>
          {#if !sidebarCollapsed}
            <span class="ff-label">
              {status?.ffmpeg_version ? i18n.t.chrome.ffmpegReady : i18n.t.chrome.ffmpegCheck}
            </span>
          {/if}
        </button>

        <div class="tz-wrap" bind:this={tzWrapEl}>
          {#if tzPopoverVisible}
            <div
              class="tz-popover"
              role="dialog"
              aria-label={i18n.t.dashboard.quickTzLabel}
              use:focusTrap={{
                active: tzPopoverVisible,
                onEscape: () => closeTzPopover(true),
                restoreFocus: false,
                initialFocus: tzCloseEl,
              }}
            >
              <div class="tz-popover-head">
                <span class="field-label">{i18n.t.dashboard.timezoneLabel}</span>
                <button
                  bind:this={tzCloseEl}
                  type="button"
                  class="icon-btn tz-close-btn"
                  aria-label={i18n.t.chrome.closeBtn}
                  onclick={() => closeTzPopover(true)}
                >
                  <Icon name="close" size={12} />
                </button>
              </div>
              <TimezoneQuickSelect
                timezone={status?.config.timezone ?? 'Asia/Jakarta'}
                saving={savingTimezone}
                compact={true}
                onChange={handleTimezoneChange}
              />
            </div>
          {/if}

          <button
            bind:this={tzTriggerEl}
            type="button"
            class="tz-row {sidebarCollapsed ? 'centered' : ''} {tzPopoverVisible ? 'open' : ''}"
            title={`${i18n.t.dashboard.timezoneLabel}: ${status?.config.timezone ?? 'Asia/Jakarta'} · ${i18n.t.dashboard.quickTzSidebarHint}`}
            aria-expanded={tzPopoverVisible}
            aria-label={`${i18n.t.dashboard.timezoneLabel}: ${status?.config.timezone ?? 'Asia/Jakarta'}. ${i18n.t.dashboard.quickTzSidebarHint}`}
            onclick={() => {
              if (sidebarCollapsed) {
                sidebarCollapsed = false;
                tzPopoverOpen = true;
              } else {
                tzPopoverOpen = !tzPopoverOpen;
              }
            }}
          >
            <span class="tz-foot-ico" aria-hidden="true">
              <Icon name="clock" size={13} />
            </span>
            {#if !sidebarCollapsed}
              <span class="mono tz-foot">
                {formatTimezoneCompact(status?.config.timezone ?? 'Asia/Jakarta')}
              </span>
            {/if}
          </button>
        </div>
      </div>
    </div>
  </aside>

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
            </span>
          </div>
          <div class="update-banner-actions">
            {#if activeTab !== 'about'}
              <button
                type="button"
                class="btn btn-sm"
                onclick={() => selectTab('about')}
              >
                {i18n.t.about.updatesBannerDetailsBtn}
              </button>
            {/if}
            <button
              type="button"
              class="btn btn-primary btn-sm"
              disabled={updateState.downloading}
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
          onChangeTimezone={handleTimezoneChange}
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

  .mobile-bar {
    display: none;
  }

  .drawer-backdrop {
    display: none;
  }

  .sidebar {
    background: var(--bg-rail);
    border-right: 1px solid var(--border);
    padding: 16px 12px;
    display: flex;
    flex-direction: column;
    gap: 18px;
    min-width: 0;
    z-index: 40;
  }

  .brand-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 2px 4px;
  }

  .shell.collapsed .brand-row {
    flex-direction: column;
    gap: 10px;
  }

  .brand {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }

  .brand-text {
    min-width: 0;
  }

  .brand-name {
    font-weight: 800;
    font-size: 15.5px;
    letter-spacing: -0.02em;
    line-height: 1.15;
  }

  .brand-sub {
    font-size: 11px;
    color: var(--text-muted);
  }

  .icon-btn {
    width: 34px;
    height: 34px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border);
    background: var(--bg-surface);
    color: var(--text-secondary);
    display: grid;
    place-items: center;
    flex-shrink: 0;
    transition: background-color 140ms ease, border-color 140ms ease, color 140ms ease;
  }

  .icon-btn:hover {
    background: var(--bg-hover);
    border-color: var(--border-strong);
    color: var(--text);
  }

  .mobile-close-btn {
    display: none;
  }

  .nav {
    display: flex;
    flex-direction: column;
    gap: 4px;
    flex: 1 1 auto;
    min-height: 0;
    overflow-y: auto;
  }

  .nav-group-label {
    font-family: var(--font-mono);
    font-size: 10.5px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-muted);
    padding: 4px 10px 6px;
  }

  .system-group {
    margin-top: 12px;
    padding-top: 12px;
    border-top: 1px solid var(--border);
  }

  .nav-divider {
    height: 1px;
    background: var(--border);
    margin: 8px 6px;
  }

  .nav-item {
    position: relative;
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 40px;
    padding: 8px 11px;
    border: 1px solid transparent;
    background: transparent;
    border-radius: var(--radius-md);
    color: var(--text-muted);
    font-weight: 600;
    font-size: 13px;
    text-align: left;
    transition: background-color 140ms ease, color 140ms ease, border-color 140ms ease;
  }

  .shell.collapsed .nav-item {
    justify-content: center;
    padding: 10px;
  }

  .nav-signal {
    display: none;
  }

  .nav-item:hover {
    background: var(--bg-hover);
    color: var(--text);
  }

  .nav-item.active {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--accent-ink);
    box-shadow: var(--shadow-card);
  }

  .nav-item.active:hover {
    background: var(--accent-hover);
    color: var(--accent-ink);
  }

  .nav-label {
    flex: 1;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .nav-count {
    font-size: 11px;
    font-weight: 600;
    padding: 2px 7px;
    border-radius: 999px;
    background: var(--bg-inset);
    border: 1px solid var(--border);
    color: var(--text-secondary);
  }

  .nav-item.active .nav-count {
    background: rgba(255, 255, 255, 0.22);
    border-color: transparent;
    color: var(--accent-ink);
  }

  .nav-update-dot {
    width: 8px;
    height: 8px;
    border-radius: 999px;
    background: var(--accent);
    flex-shrink: 0;
  }

  .nav-update-dot.collapsed-dot {
    position: absolute;
    top: 8px;
    right: 8px;
  }

  .side-foot {
    margin-top: auto;
    padding-top: 14px;
    border-top: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .utility-dock {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .utility-dock.stacked {
    flex-direction: column;
    align-items: center;
  }

  .lang-control {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .util-icon {
    color: var(--text-muted);
    display: inline-flex;
  }

  .lang-switch {
    display: inline-flex;
    padding: 2px;
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    border: 1px solid var(--border);
  }

  .lang-opt {
    min-width: 32px;
    min-height: 28px;
    padding: 2px 7px;
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    font-size: 11.5px;
    font-weight: 700;
    transition: background-color 140ms ease, color 140ms ease;
  }

  .lang-opt:hover {
    color: var(--text);
  }

  .lang-opt.active {
    background: var(--accent);
    color: var(--accent-ink);
  }

  .shell.collapsed .lang-switch {
    flex-direction: column;
    gap: 2px;
    padding: 3px;
  }

  .shell.collapsed .lang-opt {
    min-width: 34px;
    min-height: 24px;
    padding: 2px 4px;
    font-size: 11px;
  }

  .telemetry-wrap {
    display: flex;
    flex-direction: column;
    gap: 7px;
  }

  .tz-wrap {
    position: relative;
  }

  .tz-popover {
    position: absolute;
    left: 0;
    right: 0;
    bottom: calc(100% + 8px);
    padding: 10px;
    border-radius: var(--radius-md);
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    box-shadow: var(--shadow-popover);
    display: flex;
    flex-direction: column;
    gap: 8px;
    z-index: 40;
  }

  .tz-popover-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .tz-close-btn {
    width: 24px;
    height: 24px;
    min-width: 24px;
    min-height: 24px;
  }

  .ffmpeg-row {
    width: 100%;
    text-align: left;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 10px;
    border-radius: var(--radius-md);
    transition: border-color 140ms ease, background-color 140ms ease;
  }

  .ffmpeg-row.ok {
    background: var(--emerald-soft);
    border: 1px solid var(--emerald-border);
    color: var(--emerald-text);
  }

  .ffmpeg-row.ok:hover {
    border-color: var(--emerald);
  }

  .ffmpeg-row.warn {
    background: var(--amber-soft);
    border: 1px solid var(--amber-border);
    color: var(--amber-text);
  }

  .ffmpeg-row.warn:hover {
    border-color: var(--amber);
  }

  .ffmpeg-row.centered,
  .tz-row.centered {
    justify-content: center;
    padding: 9px 6px;
  }

  .ff-dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    flex-shrink: 0;
  }

  .ff-dot.ok {
    background: var(--emerald);
  }

  .ff-dot.warn {
    background: var(--amber);
  }

  .ff-label {
    font-size: 12px;
    font-weight: 700;
    color: inherit;
    line-height: 1.2;
  }

  .tz-row {
    width: 100%;
    text-align: left;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 10px;
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    border: 1px solid var(--border);
    color: var(--text-secondary);
    transition: border-color 140ms ease, background-color 140ms ease, color 140ms ease;
  }

  .tz-row:hover,
  .tz-row.open {
    border-color: var(--accent-border);
    background: var(--bg-hover);
    color: var(--text);
  }

  .tz-foot-ico {
    color: var(--text-muted);
    display: inline-flex;
    flex-shrink: 0;
  }

  .tz-row:hover .tz-foot-ico,
  .tz-row.open .tz-foot-ico {
    color: var(--accent-text);
  }

  .tz-foot {
    font-size: 11.5px;
    font-weight: 500;
    color: inherit;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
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

    .mobile-bar {
      position: sticky;
      top: 0;
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 10px;
      padding: 10px 14px;
      background: var(--bg-rail);
      border-bottom: 1px solid var(--border);
      z-index: 30;
    }

    .mobile-menu-btn {
      min-height: 40px;
    }

    .mobile-brand {
      display: inline-flex;
      align-items: center;
      gap: 8px;
    }

    .mobile-controls {
      display: inline-flex;
      align-items: center;
      gap: 8px;
    }

    .drawer-backdrop {
      display: block;
      position: fixed;
      inset: 0;
      background: rgba(0, 0, 0, 0.52);
      border: none;
      padding: 0;
      z-index: 45;
    }

    .sidebar {
      position: fixed;
      top: 0;
      bottom: 0;
      left: 0;
      width: 268px;
      max-width: 84vw;
      transform: translateX(-104%);
      visibility: hidden;
      transition: transform 200ms cubic-bezier(0.22, 1, 0.36, 1), visibility 200ms step-end;
      box-shadow: var(--shadow-popover);
      z-index: 50;
    }

    .sidebar.open {
      transform: translateX(0);
      visibility: visible;
      transition: transform 200ms cubic-bezier(0.22, 1, 0.36, 1), visibility 0ms step-start;
    }

    .collapse-btn {
      display: none;
    }

    .mobile-close-btn {
      display: grid;
    }

    .main {
      padding: 16px 14px 28px;
    }
  }
</style>
