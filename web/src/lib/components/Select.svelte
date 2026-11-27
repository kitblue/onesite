<script lang="ts">
  interface Option {
    value: string;
    label: string;
    disabled?: boolean;
  }

  interface Props {
    label?: string;
    hint?: string;
    options: Option[];
    value?: string;
    id?: string;
    disabled?: boolean;
    onchange?: (value: string) => void;
  }

  let {
    label = '',
    hint = '',
    options,
    value = $bindable(''),
    id = `select-${Math.random().toString(36).slice(2, 9)}`,
    disabled = false,
    onchange
  }: Props = $props();
</script>

<div class="os-field">
  {#if label}
    <label class="os-field__label" for={id}>{label}</label>
  {/if}
  <select
    {id}
    {disabled}
    bind:value
    class="os-select"
    aria-describedby={hint ? `${id}-hint` : undefined}
    onchange={() => onchange?.(value)}
  >
    {#each options as option (option.value)}
      <option value={option.value} disabled={option.disabled}>{option.label}</option>
    {/each}
  </select>
  {#if hint}
    <span class="os-field__hint" id={`${id}-hint`}>{hint}</span>
  {/if}
</div>
