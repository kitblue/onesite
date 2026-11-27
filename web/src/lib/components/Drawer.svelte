<script lang="ts">
  import type { Snippet } from 'svelte';
  import Icon from './Icon.svelte';

  interface Props {
    open?: boolean;
    title: string;
    side?: 'right' | 'left';
    children: Snippet;
    footer?: Snippet;
    onclose?: () => void;
  }

  let { open = false, title, side = 'right', children, footer, onclose }: Props = $props();

  let panel = $state<HTMLDivElement | null>(null);
  let lastFocused: HTMLElement | null = null;
  const titleId = `drawer-${Math.random().toString(36).slice(2, 9)}`;

  $effect(() => {
    if (open) {
      lastFocused = document.activeElement as HTMLElement | null;
      queueMicrotask(() => panel?.focus());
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
  <div class="os-drawer__scrim" role="presentation" onclick={close}>
    <div
      class={`os-drawer ${side === 'left' ? 'os-drawer--left' : ''}`.trim()}
      role="dialog"
      aria-modal="true"
      aria-labelledby={titleId}
      tabindex="-1"
      bind:this={panel}
      onkeydown={handleKeydown}
    >
      <div class="os-drawer__header">
        <h2 class="os-drawer__title" id={titleId}>{title}</h2>
        <button
          type="button"
          class="os-btn os-btn--ghost os-btn--icon os-btn--sm"
          aria-label="关闭抽屉"
          onclick={close}
        >
          <Icon name="close" size={18} />
        </button>
      </div>
      <div class="os-drawer__body">
        {@render children()}
      </div>
      {#if footer}
        <div class="os-drawer__footer">
          {@render footer()}
        </div>
      {/if}
    </div>
  </div>
{/if}
