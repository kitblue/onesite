<script lang="ts">
  /** 分类图标：内置图标键画矢量图标，`custom-<id>` 画候选图标库里的图片。 */
  import Icon from '$lib/components/Icon.svelte';
  import { builtinIconName, customIconUrl } from '$lib/icons';

  interface Props {
    icon?: string;
    size?: number;
    label?: string;
    /** 未设置或认不出图标键时的兜底内置图标。 */
    fallback?: 'folder' | 'grid' | 'star';
  }

  let { icon = '', size = 18, label = '', fallback = 'folder' }: Props = $props();

  const builtin = $derived(builtinIconName(icon));
  const url = $derived(customIconUrl(icon));
</script>

{#if builtin}
  <Icon name={builtin} {size} {label} />
{:else if url}
  <img
    src={url}
    alt={label}
    width={size}
    height={size}
    style="object-fit:contain;border-radius:4px;flex:none;display:block"
  />
{:else}
  <Icon name={fallback} {size} {label} />
{/if}
