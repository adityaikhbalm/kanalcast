<script lang="ts">
  interface Props {
    size?: number;
  }

  let { size = 34 }: Props = $props();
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
  <rect
    x="2"
    y="2"
    width="36"
    height="36"
    rx="9"
    fill="var(--brand-surface)"
    stroke="var(--accent)"
    stroke-width="2.5"
  />
  <path d="M12.5 11.5L26 20L12.5 28.5V11.5Z" fill="var(--accent)" />
  <rect x="28.5" y="11.5" width="3.5" height="17" rx="1" fill="var(--amber)" />
</svg>

<style>
  .brand-svg {
    display: block;
    flex-shrink: 0;
  }
</style>
