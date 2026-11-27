<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { HTMLButtonAttributes } from 'svelte/elements';

  interface Props extends HTMLButtonAttributes {
    variant?: 'primary' | 'secondary' | 'ghost' | 'danger';
    size?: 'sm' | 'md' | 'lg';
    block?: boolean;
    iconOnly?: boolean;
    children: Snippet;
  }

  let {
    variant = 'secondary',
    size = 'md',
    block = false,
    iconOnly = false,
    class: klass = '',
    type = 'button',
    children,
    ...rest
  }: Props = $props();

  const classes = $derived(
    [
      'os-btn',
      `os-btn--${variant}`,
      size === 'sm' ? 'os-btn--sm' : size === 'lg' ? 'os-btn--lg' : '',
      block ? 'os-btn--block' : '',
      iconOnly ? 'os-btn--icon' : '',
      klass
    ]
      .filter(Boolean)
      .join(' ')
  );
</script>

<button {...rest} {type} class={classes}>
  {@render children()}
</button>
