# KanalCast Design Direction

## Identity & Positioning
KanalCast is a desktop creator publishing and algorithm studio for video creators managing YouTube, Instagram Reels, TikTok, Facebook Page, and Threads from one lightweight workspace.

## Design Read
Reading this as: desktop creator publishing and algorithm studio for independent video creators, in a Broadcast Editorial Studio style, dial ENERGY 2 / RHYTHM 2 / MOTION 2.

Dial: ENERGY 2 / RHYTHM 2 / MOTION 2

## Visual Direction: Broadcast Editorial Studio
- **Character**: Calibrated broadcast control surface paired with calm editorial hierarchy. Neutral graphite surfaces keep video color judgment accurate (BT.709 preview), while a single Signal Mint accent directs primary publishing actions and Broadcast Amber marks pending schedules or benchmark cues.
- **Themes (Both First-Class)**:
  - **Dark Studio (default)**: Calibrated obsidian-graphite surfaces (`#0c0e12`, `#101319`, `#141820`, `#1b202b`) with hairline borders (`#283040`) and accessible interactive edges (`#60708a`, 3.54:1).
  - **Light Daylight (toggle)**: Warm paper slate (`#f4f5f7`, `#eceff3`, `#ffffff`, `#f8f9fb`) with deep studio teal (`#0f766e`, 5.47:1) and warm ochre (`#925406`, 6.01:1).
- **Color Budget**: Neutral graphite/alabaster base + 1 primary accent (Signal Mint `#2dd4bf` dark / Deep Teal `#0f766e` light) + 1 supporting status cue (Broadcast Amber `#f5b841` dark / `#925406` light) + semantic danger (`#f87171` dark / `#b91c1c` light).
- **Typography**:
  - UI & display: `Plus Jakarta Sans` (bundled locally via `@fontsource-variable/plus-jakarta-sans` for zero network latency and sharp readability in both Indonesian and English).
  - Technical telemetry, timecodes, paths, and CLI commands: `IBM Plex Mono` (`@fontsource/ibm-plex-mono`) with `tabular-nums`.
  - Labels use natural sentence case rather than wide-tracked all-caps.
- **Identity Motif**:
  - The KanalCast play-bar mark (play triangle paired with a vertical amber signal bar, matching `src-tauri/icons/icon.png`) anchors the brand header.
  - A crisp 3px vertical signal bar marks active navigation destinations and real connection states only, never used as decoration on static cards.
- **Radii & Elevation**:
  - Deliberate scale: `6px` small controls and chips, `8px` inputs and buttons, `12px` primary studio panels, `16px` featured workbench/hero cards.
  - Panels sit flat with layered surfaces and hairline borders; selective elevation shadow applies only to floating popovers, mobile drawers, and focused callouts.
- **Motion (DIAL 2)**:
  - Tactile 150-220ms cubic-bezier transitions for view changes, active tab indicators, drawer transitions, and timeline hover feedback.
  - All non-essential motion stops under `prefers-reduced-motion: reduce`. No endless loops or decorative pulses.
- **Internationalization (i18n)**:
  - First-class Indonesian (`id`, default) and English (`en`) language switcher in the navigation chrome and Settings, persisted to `localStorage` and `AppConfig.ui_language`, updating `<html lang>`, document title, number/date formatting, charts, heatmap labels, and localized backend diagnostics.
