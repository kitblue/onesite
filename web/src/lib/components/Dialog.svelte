<script lang="ts">
  import type { Snippet } from 'svelte';
  import Icon from './Icon.svelte';

  interface Props {
    open?: boolean;
    title: string;
    children: Snippet;
    footer?: Snippet;
    onclose?: () => void;
  }

  let { open = false, title, children, footer, onclose }: Props = $props();

  let dialogEl = $state<HTMLDivElement | null>(null);
  let lastFocused: HTMLElement | null = null;
  const titleId = `dialog-${Math.random().toString(36).slice(2, 9)}`;

  // 打开时把焦点移入对话框，关闭时归还给触发元素，保证键盘/读屏连续
  $effect(() => {
    if (open) {
      lastFocused = document.activeElement as HTMLElement | null;
      queueMicrotask(() => dialogEl?.focus());
    } else {
      lastFocused?.focus?.();
      lastFocused = null;
    }
  });

  function close(): void {
    onclose?.();
  }

  function handleKeydown(event: KeyboardEvent): void {
    if (event.key === 'Escape') {
      event.stopPropagation();
      close();
    }
  }
</script>

{#if open}
  <!-- svelte-ignore a11y_no_static_element_interactions a11y_click_events_have_key_events -->
  <div class="os-dialog__scrim" role="presentation" onclick={(e) => e.target === e.currentTarget && close()}>
    <div
      class="os-dialog"
      role="dialog"
      aria-modal="true"
      aria-labelledby={titleId}
      tabindex="-1"
      bind:this={dialogEl}
      onkeydown={handleKeydown}
    >
      <div class="os-dialog__header">
        <h2 class="os-dialog__title" id={titleId}>{title}</h2>
        <button
          type="button"
          class="os-btn os-btn--ghost os-btn--icon os-btn--sm"
          aria-label="关闭对话框"
          onclick={close}
        >
          <Icon name="close" size={18} />
        </button>
      </div>
      <div class="os-dialog__body">
        {@render children()}
      </div>
      {#if footer}
        <div class="os-dialog__footer">
          {@render footer()}
        </div>
      {/if}
    </div>
  </div>
{/if}
