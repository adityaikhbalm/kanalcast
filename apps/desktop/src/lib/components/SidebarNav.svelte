<script lang="ts">
  import { APP_VERSION } from '../api';
  import BrandMark from './BrandMark.svelte';
  import Icon, { type IconName } from './Icon.svelte';
  import TimezoneQuickSelect from './TimezoneQuickSelect.svelte';
  import { focusTrap } from '../focusTrap';
  import { i18n, type Locale } from '../i18n/index.svelte';
  import { formatTimezoneCompact } from '../timezones';
  import { theme } from '../theme.svelte';
  import type { SystemStatus } from '../types';

  export type NavTab = 'dashboard' | 'trends' | 'studio' | 'calendar' | 'settings' | 'about';
  export type NavSettingsTab = 'accounts' | 'ai' | 'brand' | 'advanced';

  interface Props {
    activeTab: NavTab;
    sidebarCollapsed: boolean;
    status: SystemStatus | null;
    jobsCount: number;
    availableUpdateVersion: string | null;
    savingTimezone: boolean;
    onSelectTab: (tab: NavTab) => void;
    onSetSidebarCollapsed: (collapsed: boolean) => void;
    onOpenSettings: (subTab: NavSettingsTab) => void;
    onLanguageChange: (next: Locale) => Promise<void>;
    onTimezoneChange: (nextTz: string) => Promise<boolean>;
  }

  let {
    activeTab,
    sidebarCollapsed,
    status,
    jobsCount,
    availableUpdateVersion,
    savingTimezone,
    onSelectTab,
    onSetSidebarCollapsed,
    onOpenSettings,
    onLanguageChange,
    onTimezoneChange,
  }: Props = $props();

  let mobileMenuOpen = $state(false);
  let mobileCloseEl: HTMLButtonElement | null = $state(null);
  let tzPopoverOpen = $state(false);
  let tzPopoverVisible = $derived(tzPopoverOpen && !sidebarCollapsed);
  let tzWrapEl: HTMLDivElement | null = $state(null);
  let tzTriggerEl: HTMLButtonElement | null = $state(null);
  let tzCloseEl: HTMLButtonElement | null = $state(null);

  const workspaceNav: { id: NavTab; icon: IconName; label: () => string }[] = [
    { id: 'dashboard', icon: 'pulse', label: () => i18n.t.nav.dashboard },
    { id: 'trends', icon: 'trend', label: () => i18n.t.nav.trends },
    { id: 'studio', icon: 'frame', label: () => i18n.t.nav.studio },
    { id: 'calendar', icon: 'calendar', label: () => i18n.t.nav.calendar },
  ];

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

  function openMobileMenu() {
    onSetSidebarCollapsed(false);
    mobileMenuOpen = true;
  }

  function closeMobileMenu() {
    mobileMenuOpen = false;
  }

  function pickTab(tab: NavTab) {
    onSelectTab(tab);
    if (mobileMenuOpen) {
      mobileMenuOpen = false;
    }
  }

  async function handleTzSelect(nextTz: string) {
    const saved = await onTimezoneChange(nextTz);
    if (saved) {
      closeTzPopover(true);
    }
  }
</script>

<svelte:window onpointerdown={handleWindowPointerDown} />

<!-- Mobile / Narrow Top Chrome -->
<header class="mobile-bar">
  <button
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
        onclick={() => void onLanguageChange('id')}
      >
        ID
      </button>
      <button
        type="button"
        class="lang-opt {i18n.locale === 'en' ? 'active' : ''}"
        aria-pressed={i18n.locale === 'en'}
        onclick={() => void onLanguageChange('en')}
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
  class="sidebar {sidebarCollapsed ? 'collapsed' : ''} {mobileMenuOpen ? 'open' : ''}"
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
        const next = !sidebarCollapsed;
        onSetSidebarCollapsed(next);
        if (next) tzPopoverOpen = false;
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

    {#each workspaceNav as item (item.id)}
      {@const isActive = activeTab === item.id}
      <button
        type="button"
        class="nav-item {isActive ? 'active' : ''}"
        aria-current={isActive ? 'page' : undefined}
        title={sidebarCollapsed ? item.label() : undefined}
        aria-label={item.label()}
        onclick={() => pickTab(item.id)}
      >
        <span class="nav-signal" aria-hidden="true"></span>
        <Icon name={item.icon} size={17} />
        {#if !sidebarCollapsed}
          <span class="nav-label">{item.label()}</span>
          {#if item.id === 'calendar'}
            <span class="nav-count mono">{jobsCount}</span>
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
      onclick={() => pickTab('settings')}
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
      onclick={() => pickTab('about')}
    >
      <span class="nav-signal" aria-hidden="true"></span>
      <Icon name="info" size={17} />
      {#if !sidebarCollapsed}
        <span class="nav-label">{i18n.t.nav.about}</span>
        {#if availableUpdateVersion}
          <span class="nav-update-dot" aria-label={i18n.t.about.updateDotAria}></span>
        {/if}
      {:else if availableUpdateVersion}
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
            onclick={() => void onLanguageChange('id')}
          >
            ID
          </button>
          <button
            type="button"
            class="lang-opt {i18n.locale === 'en' ? 'active' : ''}"
            aria-pressed={i18n.locale === 'en'}
            onclick={() => void onLanguageChange('en')}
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
        onclick={() => {
          onOpenSettings('advanced');
          if (mobileMenuOpen) mobileMenuOpen = false;
        }}
      >
        <span class="ff-dot {status?.ffmpeg_version ? 'ok' : 'warn'}" aria-hidden="true"></span>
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
              onChange={handleTzSelect}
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
              onSetSidebarCollapsed(false);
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

<style>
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

  .sidebar.collapsed .brand-row {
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

  .sidebar.collapsed .nav-item {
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

  .sidebar.collapsed .lang-switch {
    flex-direction: column;
    gap: 2px;
    padding: 3px;
  }

  .sidebar.collapsed .lang-opt {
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

  @media (max-width: 900px) {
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
  }
</style>
