<script lang="ts">
  import type { HTMLInputAttributes } from 'svelte/elements';

  interface Props extends Omit<HTMLInputAttributes, 'value'> {
    label?: string;
    hint?: string;
    error?: string;
    value?: string;
    id?: string;
  }

  let {
    label = '',
    hint = '',
    error = '',
    value = $bindable(''),
    id = `input-${Math.random().toString(36).slice(2, 9)}`,
    class: klass = '',
    ...rest
  }: Props = $props();
</script>

<div class="os-field">
  {#if label}
    <label class="os-field__label" for={id}>{label}</label>
  {/if}
  <input
    {...rest}
    {id}
    bind:value
    class={`os-input ${klass}`.trim()}
    aria-invalid={error ? 'true' : undefined}
    aria-describedby={error ? `${id}-error` : hint ? `${id}-hint` : undefined}
  />
  {#if error}
    <span class="os-field__error" id={`${id}-error`}>{error}</span>
  {:else if hint}
    <span class="os-field__hint" id={`${id}-hint`}>{hint}</span>
  {/if}
</div>
