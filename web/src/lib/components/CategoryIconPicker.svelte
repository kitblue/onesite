<script lang="ts">
  /**
   * 分类图标选择：候选面板里既有内置图标，也有存在数据库里的自有图标。
   * 选中结果是图标键——内置图标名，或候选图标的 `custom-<id>`。
   */
  import CategoryIcon from '$lib/components/CategoryIcon.svelte';
  import { api, type IconLibraryItem } from '$lib/api';
  import { errorText } from '$lib/format';
  import { normalizeIcon } from '$lib/image';
  import { pushToast } from '$lib/stores/toast';
  import { ICON_KEYS } from '$lib/icons';

  interface Props {
    inputId?: string;
    value?: string;
    onchange?: (next: string) => void;
  }

  let { inputId = 'category-icon', value = '', onchange }: Props = $props();

  let open = $state(false);
  let loading = $state(false);
  let uploading = $state(false);
  let error = $state('');
  let items = $state<IconLibraryItem[]>([]);
  let fileInput = $state<HTMLInputElement | null>(null);

  async function loadLibrary(): Promise<void> {
    loading = true;
    error = '';
    try {
      const payload = await api.listIconLibrary();
      items = payload.items;
    } catch (err) {
      error = errorText(err, '候选图标读取失败');
    } finally {
      loading = false;
    }
  }

  /** 关闭面板：关闭按钮、遮罩点击、Esc 与「收起」按钮共用同一条路径。 */
  function close(): void {
    open = false;
    error = '';
  }

  /** Esc 关闭：面板打开时才拦截，避免影响页面其它快捷键。 */
  function onKeydown(event: KeyboardEvent): void {
    if (event.key === 'Escape' && open) {
      event.stopPropagation();
      close();
    }
  }

  function toggle(): void {
    open = !open;
    if (open && items.length === 0 && !loading) void loadLibrary();
  }

  function choose(key: string): void {
    onchange?.(key);
    open = false;
  }

  function clear(): void {
    onchange?.('');
    open = false;
  }

  async function upload(files: FileList | null): Promise<void> {
    if (!files || files.length === 0) return;
    uploading = true;
    let last = '';
    for (const file of Array.from(files)) {
      try {
        // 上传前统一缩放：大图压到 256px 内、小图放大到 64px 以上，避免显示过大或过小
        const scaled = await normalizeIcon(file);
        const created = await api.uploadIconLibrary(scaled, scaled.name || 'icon.png');
        last = created.name;
      } catch (err) {
        pushToast(`上传失败：${errorText(err, '未知错误')}`, 'error');
      }
    }
    uploading = false;
    if (fileInput) fileInput.value = '';
    await loadLibrary();
    if (last) {
      onchange?.(last);
      pushToast('已上传并选定候选图标', 'success');
      open = false;
    }
  }

  async function removeItem(item: IconLibraryItem, event: MouseEvent): Promise<void> {
    event.stopPropagation();
    try {
      await api.deleteIconLibrary(item.id);
      items = items.filter((entry) => entry.id !== item.id);
      if (value === item.name) onchange?.('');
      pushToast('候选图标已删除', 'info');
    } catch (err) {
      pushToast(`删除失败：${errorText(err, '未知错误')}`, 'error');
    }
  }
</script>

<svelte:window onkeydown={onKeydown} />

<div class="catpick">
  <span class="catpick__preview" aria-hidden="true">
    <CategoryIcon icon={value} size={20} />
  </span>
  <input id={inputId} class="catpick__value" readonly value={value} placeholder="未设置" />
  <button class="ad-btn ad-btn--sm" type="button" onclick={toggle}>
    {open ? '收起' : '选择图标'}
  </button>
  {#if value}
    <button class="ad-btn ad-btn--sm" type="button" onclick={clear}>清除</button>
  {/if}
</div>

{#if open}
  <!-- 遮罩：点一下空白处即关闭，避免面板开着挡住下面表单 -->
  <div class="catpick__backdrop" role="presentation" onclick={close}></div>
  <div class="catpick__panel" role="dialog" aria-label="选择分类图标">
    <div class="catpick__head">
      <span>内置图标</span>
      <button
        class="catpick__close"
        type="button"
        aria-label="关闭"
        title="关闭"
        onclick={close}
      >
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true">
          <path d="M6 6l12 12M18 6L6 18" />
        </svg>
      </button>
      <span class="catpick__spacer"></span>
      <button class="ad-btn ad-btn--sm" type="button" onclick={() => void loadLibrary()} disabled={loading}>
        {loading ? '读取中…' : '刷新'}
      </button>
      <button
        class="ad-btn ad-btn--sm ad-btn--primary"
        type="button"
        onclick={() => fileInput?.click()}
        disabled={uploading}
      >
        {uploading ? '上传中…' : '上传候选图标'}
      </button>
      <input
        bind:this={fileInput}
        class="catpick__file"
        type="file"
        accept="image/png,image/jpeg,image/gif,image/webp,image/x-icon,image/svg+xml"
        multiple
        onchange={(event) => void upload((event.currentTarget as HTMLInputElement).files)}
      />
    </div>

    <div class="catpick__grid" role="listbox" aria-label="内置图标">
      {#each ICON_KEYS as key (key)}
        <button
          class="catpick__cell"
          class:is-active={value === key}
          type="button"
          title={key}
          aria-pressed={value === key}
          onclick={() => choose(key)}
        >
          <CategoryIcon icon={key} size={20} />
        </button>
      {/each}
    </div>

    <div class="catpick__head">
      <span>我的图标</span>
      <span class="catpick__spacer"></span>
      <span class="catpick__hint">上传后存进数据库，不占数据目录</span>
    </div>
    {#if error}
      <div class="catpick__err" role="alert">{error}</div>
    {:else if loading}
      <div class="catpick__hint">正在读取…</div>
    {:else if items.length === 0}
      <div class="catpick__hint">还没有自有图标，点「上传候选图标」添加</div>
    {:else}
      <div class="catpick__grid" role="listbox" aria-label="我的图标">
        {#each items as item (item.id)}
          <div class="catpick__item">
            <button
              class="catpick__cell"
              class:is-active={value === item.name}
              type="button"
              title={`${item.name}（${Math.max(1, Math.round(item.size / 1024))} KB）`}
              aria-pressed={value === item.name}
              onclick={() => choose(item.name)}
            >
              <CategoryIcon icon={item.name} size={20} />
            </button>
            <button
              class="catpick__del"
              type="button"
              title="删除该候选图标"
              aria-label={`删除 ${item.name}`}
              onclick={(event) => void removeItem(item, event)}>×</button
            >
          </div>
        {/each}
      </div>
    {/if}
  </div>
{/if}

<style>
  .catpick {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .catpick__preview {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 28px;
    height: 28px;
    border-radius: 6px;
    border: 1px solid rgba(127, 127, 127, 0.32);
    flex: none;
  }
  .catpick__value {
    width: 96px;
    padding: 4px 6px;
    font-size: 12px;
    border-radius: 6px;
    border: 1px solid rgba(127, 127, 127, 0.28);
    background: transparent;
    color: inherit;
  }
  .catpick__panel {
    position: relative;
    z-index: 41;
    margin-top: 8px;
    padding: 10px;
    border: 1px solid rgba(127, 127, 127, 0.24);
    border-radius: 10px;
    background: rgba(127, 127, 127, 0.06);
    max-width: 460px;
  }
  .catpick__head {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    margin: 2px 0 6px;
  }
  .catpick__spacer {
    flex: 1;
  }
  .catpick__hint {
    font-size: 12px;
    opacity: 0.7;
  }
  .catpick__err {
    font-size: 12px;
    color: #ef4444;
    margin-bottom: 6px;
  }
  .catpick__grid {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    max-height: 168px;
    overflow: auto;
    padding: 2px;
  }
  .catpick__item {
    position: relative;
  }
  .catpick__cell {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 34px;
    height: 34px;
    border-radius: 8px;
    border: 1px solid rgba(127, 127, 127, 0.26);
    background: transparent;
    color: inherit;
    cursor: pointer;
    padding: 0;
  }
  .catpick__cell.is-active {
    border-color: currentColor;
    box-shadow: 0 0 0 2px rgba(59, 130, 246, 0.35);
  }
  .catpick__del {
    position: absolute;
    top: -6px;
    right: -6px;
    width: 16px;
    height: 16px;
    line-height: 14px;
    padding: 0;
    font-size: 12px;
    border-radius: 50%;
    border: 1px solid rgba(127, 127, 127, 0.3);
    background: var(--bg-card, #fff);
    color: inherit;
    cursor: pointer;
  }
  .catpick__file {
    display: none;
  }
  /* 面板遮罩：位于面板之下、页面之上，点击关闭 */
  .catpick__backdrop {
    position: fixed;
    inset: 0;
    z-index: 40;
    background: rgba(15, 23, 42, 0.18);
  }

  /* 关闭按钮固定在面板右上角（order 兜住 DOM 位置） */
  .catpick__close {
    order: 99;
    display: inline-grid;
    place-items: center;
    width: 26px;
    height: 26px;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: 50%;
    background: var(--surface);
    color: var(--text-secondary);
    cursor: pointer;
    transition: color 0.15s ease, border-color 0.15s ease, background 0.15s ease;
  }

  .catpick__close:hover {
    border-color: var(--accent);
    background: var(--surface-hover, var(--surface));
    color: var(--accent);
  }

  .catpick__close:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
</style>
