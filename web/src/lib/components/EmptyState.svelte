<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { IconName } from '$lib/icons';
  import Icon from './Icon.svelte';

  interface Props {
    icon?: IconName;
    title: string;
    description?: string;
    action?: Snippet;
  }

  let { icon = 'inbox', title, description = '', action }: Props = $props();
</script>

<div class="os-empty">
  <div class="os-empty__icon">
    <Icon name={icon} size={26} />
  </div>
  <p class="os-empty__title">{title}</p>
  {#if description}
    <p class="os-empty__desc">{description}</p>
  {/if}
  {#if action}
    {@render action()}
  {/if}
</div>
