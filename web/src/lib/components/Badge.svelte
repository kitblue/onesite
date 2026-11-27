<script lang="ts">
  import type { Snippet } from 'svelte';

  interface Props {
    tone?: 'neutral' | 'accent' | 'success' | 'warning' | 'danger';
    children: Snippet;
  }

  let { tone = 'neutral', children }: Props = $props();
</script>

<span class={`os-badge ${tone === 'neutral' ? '' : `os-badge--${tone}`}`.trim()}>
  {@render children()}
</span>
