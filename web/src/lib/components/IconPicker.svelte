<script lang="ts">
  /**
   * 图标录入控件：一个控件收口四种来源——站点自带图标（自动识别）、网络地址、粘贴剪贴板图片、上传本地图片。
   * 上传与粘贴先传到后端 `/api/icons`；站点候选由后端从站点目录识别、选用时复制进 `icons/`，
   * 因此站点表单与设置项拿到的永远是可直接展示的字符串。
   */
  import { onMount } from 'svelte';
  import { ApiError, api } from '$lib/api';
  import type { SiteIconCandidate } from '$lib/api';
  import { errorText } from '$lib/format';
  import { normalizeIcon } from '$lib/image';

  interface Props {
    value: string;
    /** 输入框 id，供外层 label 的 for 指向。 */
    inputId?: string;
    placeholder?: string;
    disabled?: boolean;
    /** 传入站点 id 后可一键识别该站点自带的图标；外链站点没有托管目录，不传即可。 */
    siteId?: number | null;
    onchange: (value: string) => void;
  }

  let {
    value,
    inputId = 'icon-field',
    placeholder = '网络地址，例如 https://example.com/logo.png',
    disabled = false,
    siteId = null,
    onchange
  }: Props = $props();

  /** 后端单张图标上限（读取设置，缺省 512 KB），前端先拦一次，避免白传。 */
  let maxKb = $state(512);
  const maxBytes = $derived(maxKb * 1024);

  let busy = $state(false);
  let scanning = $state(false);
  let error = $state('');
  let hint = $state('');
  let dropActive = $state(false);
  let candidates = $state<SiteIconCandidate[]>([]);
  let chosenUrl = $state('');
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
    // 先缩放再校验体积：用户传来的大图通常能直接压进限制内，不必逼他手动改图
    const file = blob instanceof File ? blob : new File([blob], name, { type: blob.type });
    const scaled = await normalizeIcon(file);
    if (scaled.size > maxBytes) {
      error = `图标不能超过 ${maxKb} KB（当前 ${Math.max(1, Math.round(scaled.size / 1024))} KB）`;
      return;
    }
    busy = true;
    error = '';
    try {
      const result = await api.uploadIcon(scaled, scaled.name || name);
      chosenUrl = '';
      emit(result.url);
      hint = '已上传并设为图标';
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

  /** 自动识别站点自带的图标：manifest icons → <link rel="icon"> → favicon 等常见文件。 */
  async function scanSiteIcons(): Promise<void> {
    if (!siteId || scanning || disabled) return;
    scanning = true;
    error = '';
    hint = '';
    try {
      const payload = await api.listSiteIconCandidates(siteId);
      candidates = payload.candidates;
      hint = candidates.length
        ? `在站点目录里找到 ${candidates.length} 个图标，点一下直接使用。`
        : '站点目录里没有找到图标（manifest 与 favicon 都为空），可以上传或粘贴一张。';
    } catch (err) {
      candidates = [];
      error = err instanceof ApiError ? err.message : errorText(err, '识别站点图标失败');
    } finally {
      scanning = false;
    }
  }

  async function applyCandidate(candidate: SiteIconCandidate): Promise<void> {
    if (!siteId || busy || disabled) return;
    busy = true;
    error = '';
    try {
      const result = await api.applySiteIconCandidate(siteId, candidate.index);
      chosenUrl = result.url;
      emit(result.url);
      hint = `已选用：${result.label}`;
    } catch (err) {
      error = err instanceof ApiError ? err.message : errorText(err, '选用图标失败');
    } finally {
      busy = false;
    }
  }

  onMount(() => {
    window.addEventListener('paste', onWindowPaste);
    void api
      .getSettings()
      .then((payload) => {
        const raw = Number.parseInt(payload.flat['appearance.icon_max_kb'] ?? '', 10);
        if (Number.isFinite(raw) && raw > 0) maxKb = Math.min(raw, 16384);
      })
      .catch(() => undefined);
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
  <div class="iconfield__head">
    <div class="iconfield__preview" aria-hidden="true">
      {#if preview}
        <img src={preview} alt="" onerror={() => (error = '该地址无法加载图片，请检查链接是否可访问')} />
      {:else}
        <span class="iconfield__empty">无</span>
      {/if}
    </div>
    <div class="iconfield__meta">
      <span class="iconfield__state" class:iconfield__state--on={preview}>
        {preview ? '已设置图标' : '未设置图标'}
      </span>
      <span class="iconfield__scale">上图为门户卡片上的实际显示效果</span>
    </div>
  </div>

  <input
    id={inputId}
    class="ad-input"
    {placeholder}
    value={value}
    {disabled}
    oninput={(event) => emit((event.currentTarget as HTMLInputElement).value)}
  />

  <div class="iconfield__actions">
    {#if siteId}
      <button
        class="ad-btn ad-btn--sm ad-btn--primary"
        type="button"
        onclick={() => void scanSiteIcons()}
        disabled={disabled || busy || scanning}
      >
        {scanning ? '识别中…' : '识别站点图标'}
      </button>
    {/if}
    <button class="ad-btn ad-btn--sm" type="button" onclick={pickFile} disabled={disabled || busy}>
      {busy ? '处理中…' : '上传本地图片'}
    </button>
    <button class="ad-btn ad-btn--sm" type="button" onclick={armPaste} disabled={disabled || busy}>
      粘贴图片
    </button>
    {#if value}
      <button
        class="ad-btn ad-btn--sm ad-btn--ghost"
        type="button"
        onclick={() => {
          candidates = [];
          chosenUrl = '';
          hint = '';
          emit('');
        }}
        disabled={disabled}
      >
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

  {#if candidates.length > 0}
    <div class="iconfield__candidates" role="listbox" aria-label="站点自带图标">
      {#each candidates as candidate (candidate.index)}
        <button
          class="iconfield__cand"
          class:iconfield__cand--active={!!value && value === chosenUrl}
          type="button"
          role="option"
          aria-selected={!!value && value === chosenUrl}
          title={candidate.label}
          onclick={() => void applyCandidate(candidate)}
          disabled={disabled || busy}
        >
          <img src={candidate.url} alt="" loading="lazy" />
        </button>
      {/each}
    </div>
  {/if}

  {#if error}
    <p class="iconfield__error" role="alert">{error}</p>
  {:else if hint}
    <p class="iconfield__hint">{hint}</p>
  {:else}
    <p class="iconfield__tip">
      四种方式任选：识别站点自带图标、填网络地址、按 Ctrl+V 粘贴图片、选本地文件（也可把图片拖到这里）。
      支持 PNG / JPEG / GIF / WebP / ICO / SVG，单张不超过 {maxKb} KB。
    </p>
  {/if}
</div>

<style>
  .iconfield {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px;
    border: 1px dashed transparent;
    border-radius: 12px;
    background: var(--color-surface-2, rgba(127, 127, 127, 0.06));
    outline: none;
  }

  .iconfield:focus-within,
  .iconfield:focus-visible {
    border-color: color-mix(in srgb, var(--color-accent, #3b82f6) 45%, transparent);
  }

  .iconfield--drop {
    border-color: var(--color-accent, #3b82f6);
    background: color-mix(in srgb, var(--color-accent, #3b82f6) 8%, transparent);
  }

  .iconfield__head {
    display: flex;
    align-items: center;
    gap: 12px;
  }

  .iconfield__preview {
    width: 64px;
    height: 64px;
    flex: none;
    display: grid;
    place-items: center;
    border-radius: 16px;
    background: var(--color-surface, rgba(127, 127, 127, 0.14));
    box-shadow: inset 0 0 0 1px rgba(127, 127, 127, 0.18);
    overflow: hidden;
  }

  .iconfield__preview img {
    width: 100%;
    height: 100%;
    object-fit: contain;
  }

  .iconfield__empty {
    font-size: 12px;
    opacity: 0.45;
  }

  .iconfield__meta {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }

  .iconfield__state {
    font-size: 12px;
    font-weight: 600;
    opacity: 0.65;
  }

  .iconfield__state--on {
    color: var(--color-success, #2f9e44);
    opacity: 1;
  }

  .iconfield__scale {
    font-size: 12px;
    opacity: 0.5;
  }

  .iconfield__actions {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .iconfield__file {
    display: none;
  }

  .iconfield__candidates {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .iconfield__cand {
    width: 48px;
    height: 48px;
    padding: 4px;
    display: grid;
    place-items: center;
    border: 1px solid rgba(127, 127, 127, 0.25);
    border-radius: 12px;
    background: var(--color-surface, rgba(127, 127, 127, 0.1));
    cursor: pointer;
    transition: border-color 0.15s ease, transform 0.15s ease;
  }

  .iconfield__cand:hover:not(:disabled) {
    border-color: var(--color-accent, #3b82f6);
    transform: translateY(-1px);
  }

  .iconfield__cand--active {
    border-color: var(--color-accent, #3b82f6);
    box-shadow: 0 0 0 2px color-mix(in srgb, var(--color-accent, #3b82f6) 35%, transparent);
  }

  .iconfield__cand img {
    width: 100%;
    height: 100%;
    object-fit: contain;
  }

  .iconfield__tip,
  .iconfield__hint,
  .iconfield__error {
    margin: 0;
    font-size: 12px;
    line-height: 1.5;
  }

  .iconfield__tip {
    opacity: 0.6;
  }

  .iconfield__hint {
    color: var(--color-accent, #3b82f6);
    opacity: 0.9;
  }

  .iconfield__error {
    color: var(--color-danger, #e5484d);
  }
</style>
