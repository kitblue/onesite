<script lang="ts">
  import { toasts, dismissToast } from '$lib/stores/toast';
  import Icon from './Icon.svelte';
</script>

<div class="os-toast-stack" role="status" aria-live="polite" aria-atomic="false">
  {#each $toasts as toast (toast.id)}
    <div class={`os-toast os-toast--${toast.kind}`}>
      <Icon
        name={toast.kind === 'success'
          ? 'check'
          : toast.kind === 'error'
            ? 'alert'
            : toast.kind === 'warning'
              ? 'alert'
              : 'sparkles'}
        size={16}
      />
      <span style="flex:1">{toast.message}</span>
      <button
        type="button"
        class="os-btn os-btn--ghost os-btn--icon os-btn--sm"
        aria-label="关闭提示"
        onclick={() => dismissToast(toast.id)}
      >
        <Icon name="close" size={14} />
      </button>
    </div>
  {/each}
</div>
