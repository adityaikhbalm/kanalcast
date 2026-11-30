# KanalCast Design Direction

## Identity & Positioning
KanalCast is a desktop creator publishing and algorithm studio for video creators managing YouTube, Instagram Reels, TikTok, Facebook Page, and Threads from one lightweight workspace.

## Design Read
Reading this as: desktop creator publishing and algorithm studio for independent video creators, in a Broadcast Editorial Studio style, dial ENERGY 2 / RHYTHM 2 / MOTION 2.

Dial: ENERGY 2 / RHYTHM 2 / MOTION 2

## Visual Direction: Studio Control Surface (Graphite & Calm Cobalt)
- **Character**: Ergonomic post-production control surface inspired by color-calibrated video grading monitors. Neutral studio graphite surfaces keep BT.709 video previews color-accurate without blue-light fatigue or pure-black OLED smearing, anchored by a measured **Calm Cobalt** primary accent and **Broadcast Gold** status cues.
- **Themes (Both First-Class, WCAG AA Verified)**:
  - **Dark Studio (default)**: Calibrated studio graphite surfaces (`#101318` canvas, `#13171E` rail, `#171B23` surface, `#1F242F` elevated, `#12151C` inset) with crisp dividers (`#2D3443`) and accessible interactive edges (`#667185`, 3.50:1). Soft off-white primary text (`#E8ECF2`, 14.55:1) prevents retinal halation during long sessions.
  - **Light Daylight (toggle)**: Soft daylight studio slate (`#ECEFF4` canvas, `#E5E9F0` rail, `#F7F8FA` surface, `#FFFFFF` elevated, `#EEF1F6` inset) with accessible borders (`#6F7A8E`, 4.07:1) and deep studio cobalt (`#1B63B8`, 5.61:1) + warm ochre (`#8C5608`, 5.73:1).
- **Color Budget**: Neutral graphite/slate base + 1 primary accent (Calm Cobalt `#5CA4F6` dark / `#1B63B8` light) + 1 supporting broadcast cue (Broadcast Gold `#E8B14A` dark / `#8C5608` light) + semantic danger (`#F27777` dark / `#B91C1C` light).
- **Typography**:
  - UI & display: `Plus Jakarta Sans` (bundled locally via `@fontsource-variable/plus-jakarta-sans` for zero network latency and sharp readability in both Indonesian and English).
  - Technical telemetry, timecodes, paths, and CLI commands: `IBM Plex Mono` (`@fontsource/ibm-plex-mono`) with `tabular-nums`.
  - Labels use natural sentence case rather than wide-tracked all-caps.
- **Identity Motif (Modern Broadcast Mark)**:
  - The modernized KanalCast geometric mark pairs a chamfered **Calm Cobalt play prism** with **two concentric Broadcast Gold broadcast-signal arcs** inside a deep obsidian-graphite squircle (`#131720`), scaling cleanly from 16px Windows taskbar icons to 256px desktop launchers.
  - A crisp 3px vertical signal bar marks active navigation destinations and real connection states only, never used as decoration on static cards.
- **Radii & Elevation**:
  - Deliberate scale: `6px` small controls and chips, `8px` inputs and buttons, `12px` primary studio panels, `16px` featured workbench/hero cards.
  - Panels sit flat with layered surfaces and hairline borders; selective elevation shadow applies only to floating popovers, mobile drawers, and focused callouts.
- **Motion (DIAL 2)**:
  - Tactile 150-220ms cubic-bezier transitions for view changes, active tab indicators, drawer transitions, and timeline hover feedback.
  - All non-essential motion stops under `prefers-reduced-motion: reduce`. No endless loops or decorative pulses.
- **Internationalization (i18n)**:
  - First-class Indonesian (`id`, default) and English (`en`) language switcher in the navigation chrome and Settings, persisted to `localStorage` and `AppConfig.ui_language`, updating `<html lang>`, document title, number/date formatting, charts, heatmap labels, and localized backend diagnostics.
