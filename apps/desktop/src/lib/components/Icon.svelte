<script lang="ts">
  export type IconName =
    | 'pulse'
    | 'frame'
    | 'calendar'
    | 'sliders'
    | 'globe'
    | 'sun'
    | 'moon'
    | 'refresh'
    | 'folder'
    | 'film'
    | 'scissors'
    | 'check'
    | 'copy'
    | 'alert'
    | 'external'
    | 'sidebar'
    | 'menu'
    | 'close'
    | 'clock'
    | 'key'
    | 'send'
    | 'shield'
    | 'eye'
    | 'eye-off'
    | 'trend'
    | 'target'
    | 'bookmark'
    | 'list'
    | 'grid'
    | 'play'
    | 'save'
    | 'info'
    | 'edit'
    | 'plus'
    | 'chevron-up'
    | 'chevron-down';

  interface Props {
    name: IconName;
    size?: number;
  }

  let { name, size = 16 }: Props = $props();
</script>

<svg
  width={size}
  height={size}
  viewBox="0 0 20 20"
  fill="none"
  stroke="currentColor"
  stroke-width="1.75"
  stroke-linecap="square"
  stroke-linejoin="miter"
  aria-hidden="true"
  class="studio-icon"
>
  {#if name === 'pulse'}
    <path d="M2 12.5H5.5L8 5L11.5 15L14 9.5H18" />
  {:else if name === 'frame'}
    <rect x="2.5" y="4" width="15" height="12" rx="1.5" />
    <path d="M8.5 4V16M11.5 4V16" opacity="0.55" />
  {:else if name === 'calendar'}
    <rect x="3" y="4.5" width="14" height="12.5" rx="1.5" />
    <path d="M3 8.5H17M6.5 2.5V5M13.5 2.5V5M7 12H10.5" />
  {:else if name === 'sliders'}
    <path d="M3 5.5H17M3 10H17M3 14.5H17" />
    <rect x="5.5" y="3.8" width="2.8" height="3.4" fill="currentColor" stroke="none" />
    <rect x="11.5" y="8.3" width="2.8" height="3.4" fill="currentColor" stroke="none" />
    <rect x="7.5" y="12.8" width="2.8" height="3.4" fill="currentColor" stroke="none" />
  {:else if name === 'globe'}
    <circle cx="10" cy="10" r="7.2" />
    <ellipse cx="10" cy="10" rx="3.4" ry="7.2" />
    <path d="M3.2 7.5H16.8M3.2 12.5H16.8" />
  {:else if name === 'sun'}
    <circle cx="10" cy="10" r="3.2" />
    <path d="M10 2.2V4.2M10 15.8V17.8M2.2 10H4.2M15.8 10H17.8M4.5 4.5L5.9 5.9M14.1 14.1L15.5 15.5M15.5 4.5L14.1 5.9M5.9 14.1L4.5 15.5" />
  {:else if name === 'moon'}
    <path d="M15.6 12.6A6.5 6.5 0 0 1 7.4 4.4A6.7 6.7 0 1 0 15.6 12.6Z" />
  {:else if name === 'refresh'}
    <path d="M16.2 10A6.2 6.2 0 1 1 14.3 5.5" />
    <path d="M14.5 2.8V6H11.3" />
  {:else if name === 'folder'}
    <path d="M2.5 5.5H7.8L9.3 7.2H17.5V15.5H2.5V5.5Z" />
  {:else if name === 'film'}
    <rect x="2.5" y="4" width="15" height="12" rx="1.2" />
    <path d="M6 4V16M14 4V16M2.5 8H6M2.5 12H6M14 8H17.5M14 12H17.5" />
  {:else if name === 'scissors'}
    <circle cx="5.5" cy="6" r="2.2" />
    <circle cx="5.5" cy="14" r="2.2" />
    <path d="M7.4 7.3L16.5 14M7.4 12.7L16.5 6" />
  {:else if name === 'check'}
    <path d="M3.8 10.5L8 14.5L16.4 5.5" />
  {:else if name === 'copy'}
    <rect x="7" y="6.5" width="9.5" height="10.5" rx="1" />
    <path d="M13 6.5V3.5H3.5V13.5H7" />
  {:else if name === 'alert'}
    <path d="M10 3.2L17.4 16H2.6L10 3.2Z" />
    <path d="M10 8V11.8M10 14.2V14.5" />
  {:else if name === 'external'}
    <path d="M11.5 3.5H16.5V8.5M16 4L9.2 10.8" />
    <path d="M14.5 11.5V16.5H3.5V5.5H8.5" />
  {:else if name === 'sidebar'}
    <rect x="2.5" y="3.5" width="15" height="13" rx="1.5" />
    <path d="M7.5 3.5V16.5" />
  {:else if name === 'menu'}
    <path d="M3 5.5H17M3 10H17M3 14.5H17" />
  {:else if name === 'close'}
    <path d="M4.5 4.5L15.5 15.5M15.5 4.5L4.5 15.5" />
  {:else if name === 'clock'}
    <circle cx="10" cy="10" r="7" />
    <path d="M10 6.2V10.2L12.8 12" />
  {:else if name === 'key'}
    <circle cx="7" cy="10" r="3.4" />
    <path d="M10.4 10H17.5M14.5 10V13M17 10V12.2" />
  {:else if name === 'send'}
    <path d="M3 9.8L17 3.8L13.5 16.5L9.8 11.6L3 9.8Z" />
  {:else if name === 'shield'}
    <path d="M10 2.5L16.5 5.2V10.2C16.5 13.8 13.8 16.4 10 17.6C6.2 16.4 3.5 13.8 3.5 10.2V5.2L10 2.5Z" />
    <path d="M7.4 10.2L9.2 12L12.8 8.3" />
  {:else if name === 'eye'}
    <path d="M2.2 10C4.1 6.6 6.8 5 10 5C13.2 5 15.9 6.6 17.8 10C15.9 13.4 13.2 15 10 15C6.8 15 4.1 13.4 2.2 10Z" />
    <circle cx="10" cy="10" r="2.4" />
  {:else if name === 'eye-off'}
    <path d="M3 3L17 17" />
    <path d="M7.8 5.3C8.5 5.1 9.2 5 10 5C13.2 5 15.9 6.6 17.8 10C17 11.4 16 12.5 14.8 13.4" />
    <path d="M12.1 14.7C11.4 14.9 10.7 15 10 15C6.8 15 4.1 13.4 2.2 10C3.1 8.4 4.2 7.2 5.6 6.3" />
  {:else if name === 'trend'}
    <path d="M2.5 14.5L7.5 9.5L11 12.5L17.5 5.5" />
    <path d="M13 5.5H17.5V10" />
  {:else if name === 'target'}
    <circle cx="10" cy="10" r="6.8" />
    <circle cx="10" cy="10" r="3.2" />
    <path d="M10 1.8V4.2M10 15.8V18.2M1.8 10H4.2M15.8 10H18.2" />
  {:else if name === 'bookmark'}
    <path d="M5 3.5H15V16.8L10 13.2L5 16.8V3.5Z" />
  {:else if name === 'list'}
    <path d="M6.5 5.5H17M6.5 10H17M6.5 14.5H17" />
    <circle cx="3.5" cy="5.5" r="0.9" fill="currentColor" stroke="none" />
    <circle cx="3.5" cy="10" r="0.9" fill="currentColor" stroke="none" />
    <circle cx="3.5" cy="14.5" r="0.9" fill="currentColor" stroke="none" />
  {:else if name === 'grid'}
    <rect x="3" y="3" width="5.5" height="5.5" rx="1" />
    <rect x="11.5" y="3" width="5.5" height="5.5" rx="1" />
    <rect x="3" y="11.5" width="5.5" height="5.5" rx="1" />
    <rect x="11.5" y="11.5" width="5.5" height="5.5" rx="1" />
  {:else if name === 'play'}
    <path d="M5.5 3.8L16 10L5.5 16.2V3.8Z" fill="currentColor" stroke="none" />
  {:else if name === 'save'}
    <path d="M3.5 3.5H13.8L16.5 6.2V16.5H3.5V3.5Z" />
    <path d="M6.5 3.5V7.5H12.5V3.5M6.5 16.5V11.5H13.5V16.5" />
  {:else if name === 'info'}
    <circle cx="10" cy="10" r="7.2" />
    <path d="M10 9.4V14" />
    <circle cx="10" cy="6.6" r="0.9" fill="currentColor" stroke="none" />
  {:else if name === 'edit'}
    <path d="M13.5 3.5L16.5 6.5L7 16H4V13L13.5 3.5Z" />
    <path d="M11.5 5.5L14.5 8.5" />
  {:else if name === 'plus'}
    <path d="M10 3.5V16.5M3.5 10H16.5" />
  {:else if name === 'chevron-up'}
    <path d="M5 12.5L10 7.5L15 12.5" />
  {:else if name === 'chevron-down'}
    <path d="M5 7.5L10 12.5L15 7.5" />
  {/if}
</svg>

<style>
  .studio-icon {
    display: inline-block;
    flex-shrink: 0;
  }
</style>
