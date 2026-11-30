<script module lang="ts">
  let brandMarkSeq = 0;
</script>

<script lang="ts">
  interface Props {
    size?: number;
  }

  let { size = 34 }: Props = $props();
  const uid = ++brandMarkSeq;
  const bgGradId = `kc-bg-${uid}`;
  const playGradId = `kc-play-${uid}`;
</script>

<svg
  width={size}
  height={size}
  viewBox="0 0 40 40"
  fill="none"
  xmlns="http://www.w3.org/2000/svg"
  aria-hidden="true"
  class="brand-svg"
>
  <defs>
    <linearGradient id={bgGradId} x1="4" y1="2" x2="36" y2="38" gradientUnits="userSpaceOnUse">
      <stop offset="0%" stop-color="#1B2230" />
      <stop offset="100%" stop-color="#10141D" />
    </linearGradient>
    <linearGradient id={playGradId} x1="10" y1="10" x2="25" y2="30" gradientUnits="userSpaceOnUse">
      <stop offset="0%" stop-color="#76B4FA" />
      <stop offset="100%" stop-color="#438DE8" />
    </linearGradient>
  </defs>

  <!-- Studio Obsidian-Graphite Squircle Frame -->
  <rect
    x="1.5"
    y="1.5"
    width="37"
    height="37"
    rx="10"
    fill={`url(#${bgGradId})`}
    stroke="#384966"
    stroke-width="1.5"
  />

  <!-- Chamfered Modern Play Prism (Calm Cobalt, optically centered with broadcast arcs) -->
  <path
    d="M8.8 12.6C8.8 11.25 10.28 10.42 11.43 11.12L22.35 18.52C23.43 19.21 23.43 20.79 22.35 21.48L11.43 28.88C10.28 29.58 8.8 28.75 8.8 27.4V12.6Z"
    fill={`url(#${playGradId})`}
  />

  <!-- Precision Dual Broadcast Signal Arcs (Broadcast Gold) -->
  <path
    d="M25.1 15.1C26.65 16.4 27.55 18.12 27.55 20C27.55 21.88 26.65 23.6 25.1 24.9"
    stroke="#E8B14A"
    stroke-width="2.4"
    stroke-linecap="round"
  />
  <path
    d="M28.2 12.1C30.55 14.15 31.9 16.95 31.9 20C31.9 23.05 30.55 25.85 28.2 27.9"
    stroke="#E8B14A"
    stroke-opacity="0.72"
    stroke-width="2.3"
    stroke-linecap="round"
  />
</svg>

<style>
  .brand-svg {
    display: block;
    flex-shrink: 0;
  }
</style>
