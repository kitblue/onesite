<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { HTMLAttributes } from 'svelte/elements';

  interface Props extends HTMLAttributes<HTMLDivElement> {
    padded?: boolean;
    children: Snippet;
  }

  let { padded = true, class: klass = '', children, ...rest }: Props = $props();
</script>

<div {...rest} class={`os-card ${padded ? 'os-card--pad' : ''} ${klass}`.trim()}>
  {@render children()}
</div>
