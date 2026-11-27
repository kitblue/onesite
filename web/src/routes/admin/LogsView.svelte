<script lang="ts">
  /** 运行日志：级别筛选、关键字高亮、分页浏览。 */
  import { onMount } from 'svelte';
  import { api } from '$lib/api';
  import type { LogItem, LogPage } from '$lib/types';
  import { errorText, fmtBytes, splitHighlight, type TextPart } from '$lib/format';

  let loading = $state(true);
  let error = $state('');
  let page = $state<LogPage | null>(null);

  let level = $state('all');
  let keyword = $state('');
  let perPage = $state(100);
  let currentPage = $state(1);
  const levels = [
    { value: 'all', label: '全部级别' },
    { value: 'error', label: 'ERROR' },
    { value: 'warn', label: 'WARN' },
    { value: 'info', label: 'INFO' },
    { value: 'debug', label: 'DEBUG' },
    { value: 'trace', label: 'TRACE' }
  ];

  const totalPages = $derived(Math.max(1, page?.total_pages ?? 1));

  async function load(): Promise<void> {
    loading = true;
    error = '';
    try {
      page = await api.listLogs({
        level,
        keyword: keyword.trim() || undefined,
        page: currentPage,
        per_page: perPage
      });
      currentPage = page.page;
    } catch (err) {
      error = errorText(err, '日志读取失败');
      page = null;
    } finally {
      loading = false;
    }
  }

  function reload(): void {
    currentPage = 1;
    void load();
  }

  let searchTimer: ReturnType<typeof setTimeout> | undefined;

  function onKeywordInput(): void {
    if (searchTimer) clearTimeout(searchTimer);
    searchTimer = setTimeout(() => reload(), 300);
  }

  function goto(next: number): void {
    if (next < 1 || next > totalPages || next === currentPage) return;
    currentPage = next;
    void load();
  }

  function partsOf(item: LogItem): TextPart[] {
    return splitHighlight(item.message, keyword);
  }

  function levelClass(value: string): string {
    const normalized = value.toLowerCase();
    if (normalized === 'error' || normalized === 'fatal') return 'ad-log__lvl ad-log__lvl--error';
    if (normalized === 'warn' || normalized === 'warning') return 'ad-log__lvl ad-log__lvl--warn';
    if (normalized === 'info') return 'ad-log__lvl ad-log__lvl--info';
    return 'ad-log__lvl';
  }

  onMount(() => {
    void load();
    return () => {
      if (searchTimer) clearTimeout(searchTimer);
    };
  });
</script>

<section class="ad-view">
  <h2 class="ad-sr-only">运行日志</h2>
  <div class="ad-toolbar">
    <select class="ad-select" style="width:auto" bind:value={level} onchange={reload}>
      {#each levels as item (item.value)}
        <option value={item.value}>{item.label}</option>
      {/each}
    </select>
    <input
      class="ad-input ad-input--search"
      type="search"
      placeholder="搜索日志内容"
      bind:value={keyword}
      oninput={onKeywordInput}
    />
    <select class="ad-select" style="width:auto" bind:value={perPage} onchange={reload}>
      <option value={50}>50 行/页</option>
      <option value={100}>100 行/页</option>
      <option value={200}>200 行/页</option>
    </select>
    <span class="ad-toolbar__spacer"></span>
    <span class="ad-card__hint">共 {page?.total ?? 0} 行</span>
    <button class="ad-btn ad-btn--sm" type="button" onclick={() => void load()} disabled={loading}>刷新</button>
  </div>

  {#if page?.counts}
    <div class="ad-chips">
      {#each Object.entries(page.counts) as [name, count] (name)}
        <span class="ad-chip">
          <span>{name.toUpperCase()}</span>
          <span class="ad-chip__count">{count}</span>
        </span>
      {/each}
    </div>
  {/if}

  {#if error}
    <div class="ad-flash ad-flash--err" role="alert">{error}</div>
  {/if}

  <div class="ad-card ad-card--flush">
    {#if loading}
      <div class="ad-empty">正在读取日志…</div>
    {:else if !page || page.items.length === 0}
      <div class="ad-empty">
        <div class="ad-empty__title">没有匹配的日志</div>
        <div>{keyword ? '换个关键字，或把级别切回「全部级别」。' : '日志文件当前没有内容。'}</div>
      </div>
    {:else}
      <div class="ad-log">
        {#each page.items as item (`${item.index}-${item.time}`)}
          <div class="ad-log__row">
            <span class="ad-log__time">{item.time}</span>
            <span class={levelClass(item.level)}>{item.level}</span>
            <span class="ad-log__msg">
              {#each partsOf(item) as part, index (index)}
                {#if part.hit}<mark class="ad-log__hit">{part.text}</mark>{:else}{part.text}{/if}
              {/each}
            </span>
          </div>
        {/each}
      </div>
      <div class="ad-pager">
        <span>第 {currentPage} / {totalPages} 页</span>
        <span class="ad-card__hint">{page.file ? `${page.file} · ${fmtBytes(page.size)}` : ''}</span>
        <button class="ad-btn ad-btn--sm" type="button" onclick={() => goto(currentPage - 1)} disabled={currentPage <= 1}>
          上一页
        </button>
        <button class="ad-btn ad-btn--sm" type="button" onclick={() => goto(currentPage + 1)} disabled={currentPage >= totalPages}>
          下一页
        </button>
      </div>
      {#if page.truncated}
        <div class="ad-pager">日志过大，仅解析了最近一部分内容。</div>
      {/if}
    {/if}
  </div>
</section>
