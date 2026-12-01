<script lang="ts">
  /**
   * 图标录入控件：一个输入框收口三种方式——直接填网络地址、粘贴剪贴板里的图片、上传本地图片。
   * 粘贴/上传都会先传到后端 `/api/icons`，再把返回的相对地址写回 `value`，
   * 因此站点表单与设置项拿到的永远是可直接展示的字符串。
   */
  import { onMount } from 'svelte';
  import { ApiError, api } from '$lib/api';
  import { errorText } from '$lib/format';

  interface Props {
    value: string;
    /** 输入框 id，供外层 label 的 for 指向。 */
    inputId?: string;
    placeholder?: string;
    disabled?: boolean;
    onchange: (value: string) => void;
  }

  let {
    value,
    inputId = 'icon-field',
    placeholder = '网络地址，例如 https://example.com/logo.png',
    disabled = false,
    onchange
  }: Props = $props();

  /** 后端单张图标上限，前端先拦一次，避免白传。 */
  const MAX_BYTES = 512 * 1024;

  let busy = $state(false);
  let error = $state('');
  let dropActive = $state(false);
  let fileInput = $state<HTMLInputElement | null>(null);
  let pasteBox = $state<HTMLDivElement | null>(null);

  const preview = $derived(value && (value.startsWith('/') || /^https?:\/\//i.test(value)) ? value : '');

  function emit(next: string): void {
    error = '';
    onchange(next);
  }

  function extOf(type: string): string {
    switch (type) {
      case 'image/png':
        return 'png';
      case 'image/jpeg':
        return 'jpg';
      case 'image/gif':
        return 'gif';
      case 'image/webp':
        return 'webp';
      case 'image/x-icon':
      case 'image/vnd.microsoft.icon':
        return 'ico';
      case 'image/svg+xml':
        return 'svg';
      default:
        return 'png';
    }
  }

  async function upload(blob: Blob, name: string): Promise<void> {
    if (busy || disabled) return;
    if (blob.size > MAX_BYTES) {
      error = `图标不能超过 ${MAX_BYTES / 1024} KB（当前 ${Math.max(1, Math.round(blob.size / 1024))} KB）`;
      return;
    }
    busy = true;
    error = '';
    try {
      const result = await api.uploadIcon(blob, name);
      emit(result.url);
    } catch (err) {
      error = err instanceof ApiError ? err.message : errorText(err, '图标上传失败');
    } finally {
      busy = false;
    }
  }

  function pickFile(): void {
    if (busy || disabled) return;
    fileInput?.click();
  }

  function onFilePicked(event: Event): void {
    const input = event.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = '';
    if (file) void upload(file, file.name || `icon.${extOf(file.type)}`);
  }

  /** 粘贴：图片直接上传；若粘贴的是图片地址则填进输入框。 */
  async function handlePaste(event: ClipboardEvent): Promise<void> {
    if (disabled) return;
    const items = event.clipboardData?.items ?? [];
    for (const item of items) {
      if (item.kind === 'file' && item.type.startsWith('image/')) {
        const file = item.getAsFile();
        if (file) {
          event.preventDefault();
          await upload(file, `paste.${extOf(file.type)}`);
          return;
        }
      }
    }
    const text = event.clipboardData?.getData('text')?.trim() ?? '';
    if (text && (text.startsWith('/') || /^https?:\/\//i.test(text))) {
      event.preventDefault();
      emit(text);
    }
  }

  function armPaste(): void {
    error = '';
    pasteBox?.querySelector<HTMLInputElement>('input[type="text"], input:not([type])')?.focus();
  }

  /** 焦点在控件内时才接管 Ctrl+V，避免影响页面上其它输入框。 */
  function onWindowPaste(event: ClipboardEvent): void {
    const active = document.activeElement;
    if (!pasteBox || !active || !pasteBox.contains(active)) return;
    void handlePaste(event);
  }

  onMount(() => {
    window.addEventListener('paste', onWindowPaste);
    return () => window.removeEventListener('paste', onWindowPaste);
  });

  function onDrop(event: DragEvent): void {
    event.preventDefault();
    dropActive = false;
    const file = event.dataTransfer?.files?.[0];
    if (file && file.type.startsWith('image/')) {
      void upload(file, file.name || `icon.${extOf(file.type)}`);
    }
  }
</script>

<div
  class="iconfield"
  class:iconfield--drop={dropActive}
  bind:this={pasteBox}
  role="group"
  aria-label="图标设置"
  onpaste={(event) => void handlePaste(event)}
  ondragover={(event) => {
    event.preventDefault();
    dropActive = true;
  }}
  ondragleave={() => (dropActive = false)}
  ondrop={onDrop}
>
  <div class="iconfield__preview" aria-hidden="true">
    {#if preview}
      <img src={preview} alt="" onerror={() => (error = '该地址无法加载图片，请检查链接是否可访问')} />
    {:else}
      <span class="iconfield__empty">无</span>
    {/if}
  </div>

  <div class="iconfield__body">
    <input
      id={inputId}
      class="ad-input"
      {placeholder}
      value={value}
      {disabled}
      oninput={(event) => emit((event.currentTarget as HTMLInputElement).value)}
    />
    <div class="iconfield__actions">
      <button class="ad-btn ad-btn--sm" type="button" onclick={pickFile} disabled={disabled || busy}>
        {busy ? '上传中…' : '上传本地图片'}
      </button>
      <button class="ad-btn ad-btn--sm" type="button" onclick={armPaste} disabled={disabled || busy}>
        粘贴图片
      </button>
      {#if value}
        <button class="ad-btn ad-btn--sm ad-btn--ghost" type="button" onclick={() => emit('')} disabled={disabled}>
          清除
        </button>
      {/if}
      <input
        class="iconfield__file"
        type="file"
        accept="image/png,image/jpeg,image/gif,image/webp,image/x-icon,image/svg+xml"
        bind:this={fileInput}
        onchange={onFilePicked}
        tabindex="-1"
        aria-hidden="true"
      />
    </div>
    {#if error}
      <p class="iconfield__error" role="alert">{error}</p>
    {:else}
      <p class="iconfield__tip">三种方式任选：填网络地址、按 Ctrl+V 粘贴图片、选本地文件（也可把图片拖到这里）。支持 PNG / JPEG / GIF / WebP / ICO / SVG，单张不超过 512 KB。</p>
    {/if}
  </div>
</div>

<style>
  .iconfield {
    display: flex;
    gap: 12px;
    align-items: flex-start;
    padding: 8px;
    border: 1px dashed transparent;
    border-radius: 10px;
    outline: none;
  }

  .iconfield:focus-visible {
    border-color: var(--color-accent, #3b82f6);
  }

  .iconfield--drop {
    border-color: var(--color-accent, #3b82f6);
    background: color-mix(in srgb, var(--color-accent, #3b82f6) 8%, transparent);
  }

  .iconfield__preview {
    width: 44px;
    height: 44px;
    flex: none;
    display: grid;
    place-items: center;
    border-radius: 10px;
    background: var(--color-surface-2, rgba(127, 127, 127, 0.12));
    overflow: hidden;
  }

  .iconfield__preview img {
    width: 100%;
    height: 100%;
    object-fit: contain;
  }

  .iconfield__empty {
    font-size: 12px;
    opacity: 0.5;
  }

  .iconfield__body {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .iconfield__actions {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .iconfield__file {
    display: none;
  }

  .iconfield__tip {
    margin: 0;
    font-size: 12px;
    opacity: 0.6;
    line-height: 1.5;
  }

  .iconfield__error {
    margin: 0;
    font-size: 12px;
    color: var(--color-danger, #e5484d);
    line-height: 1.5;
  }
</style>
