<script lang="ts">
  /** 多行文本输入，与 Input 保持同一套字段样式。 */
  interface Props {
    label?: string;
    hint?: string;
    error?: string;
    value?: string;
    rows?: number;
    placeholder?: string;
    id?: string;
    required?: boolean;
    disabled?: boolean;
    oninput?: (value: string) => void;
  }

  let {
    label = '',
    hint = '',
    error = '',
    value = $bindable(''),
    rows = 3,
    placeholder = '',
    id = `textarea-${Math.random().toString(36).slice(2, 9)}`,
    required = false,
    disabled = false,
    oninput
  }: Props = $props();
</script>

<div class="os-field">
  {#if label}
    <label class="os-field__label" for={id}>{label}</label>
  {/if}
  <textarea
    {id}
    class="os-textarea"
    bind:value
    {rows}
    {placeholder}
    {required}
    {disabled}
    aria-invalid={error ? 'true' : undefined}
    aria-describedby={error ? `${id}-error` : hint ? `${id}-hint` : undefined}
    oninput={() => oninput?.(value)}
  ></textarea>
  {#if error}
    <span class="os-field__error" id={`${id}-error`}>{error}</span>
  {:else if hint}
    <span class="os-field__hint" id={`${id}-hint`}>{hint}</span>
  {/if}
</div>
