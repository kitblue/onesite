<script lang="ts">
  import type { IconName } from '$lib/icons';

  interface Props {
    name: IconName;
    size?: number;
    /** 传入后图标进入无障碍树（role=img + title），否则对读屏器隐藏 */
    label?: string;
    cssClass?: string;
  }

  let { name, size = 20, label = '', cssClass = '' }: Props = $props();
</script>

<svg
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill="none"
  stroke="currentColor"
  stroke-width="1.75"
  stroke-linecap="round"
  stroke-linejoin="round"
  class={cssClass}
  role={label ? 'img' : undefined}
  aria-hidden={label ? undefined : 'true'}
  focusable="false"
>
  {#if label}<title>{label}</title>{/if}
  <use href={`#i-${name}`} />
</svg>

<style>
  svg {
    flex: none;
    display: block;
  }
</style>
