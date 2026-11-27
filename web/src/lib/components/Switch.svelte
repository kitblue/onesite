<script lang="ts">
  /** 布尔开关：原生 checkbox + 自定义轨道，保留键盘与读屏语义。 */
  interface Props {
    checked?: boolean;
    label?: string;
    hint?: string;
    disabled?: boolean;
    id?: string;
    onchange?: (checked: boolean) => void;
  }

  let {
    checked = $bindable(false),
    label = '',
    hint = '',
    disabled = false,
    id = `switch-${Math.random().toString(36).slice(2, 9)}`,
    onchange
  }: Props = $props();
</script>

<label class="os-switch" class:os-switch--disabled={disabled} for={id}>
  <input
    {id}
    class="os-switch__input"
    type="checkbox"
    role="switch"
    bind:checked
    {disabled}
    onchange={() => onchange?.(checked)}
  />
  <span class="os-switch__track" aria-hidden="true"><span class="os-switch__thumb"></span></span>
  {#if label || hint}
    <span class="os-switch__text">
      {#if label}<span class="os-switch__label">{label}</span>{/if}
      {#if hint}<span class="os-switch__hint">{hint}</span>{/if}
    </span>
  {/if}
</label>
