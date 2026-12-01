<script lang="ts">
  /** 数据目录：浏览托管根目录、查看体积与站点根标记。 */
  import { onMount } from 'svelte';
  import { api } from '$lib/api';
  import type { StoragePaths } from '$lib/api';
  import type { StorageSummary, StorageTree } from '$lib/types';
  import { errorText, fmtBytes, fmtTime } from '$lib/format';

  let loading = $state(true);
  let error = $state('');
  let tree = $state<StorageTree | null>(null);
  let summary = $state<StorageSummary | null>(null);
  let paths = $state<StoragePaths | null>(null);
  let currentPath = $state('');

  /** 目录真实路径行：标签 + 绝对路径 + 说明。 */
  const pathRows = $derived.by(() => {
    if (!paths) return [] as { label: string; value: string; hint: string }[];
    return [
      {
        label: '数据根目录',
        value: paths.data_root,
        hint:
          paths.data_root_source === 'settings'
            ? '取自「设置 - 站点托管 - 站点数据目录」'
            : '未自定义，沿用打包默认目录（@appshare 下）'
      },
      { label: '站点托管目录', value: paths.sites_dir, hint: '每个站点的解压结果，按 slug 分子目录' },
      { label: '上传包暂存', value: paths.zips_dir, hint: '导入的 zip 原包暂存处' }
    ];
  });

  async function copyPath(value: string): Promise<void> {
    try {
      await navigator.clipboard.writeText(value);
    } catch {
      /* 剪贴板不可用时忽略 */
    }
  }

  const crumbs = $derived.by(() => {
    const root = tree?.root ?? '';
    const rel = currentPath.replace(root, '').replace(/^[\\/]+/, '');
    const parts = rel ? rel.split(/[\\/]+/).filter(Boolean) : [];
    const list: { label: string; path: string }[] = [{ label: '根目录', path: '' }];
    let acc = '';
    for (const part of parts) {
      acc = acc ? `${acc}/${part}` : part;
      list.push({ label: part, path: acc });
    }
    return list;
  });

  async function load(path = currentPath): Promise<void> {
    loading = true;
    error = '';
    try {
      tree = await api.storageTree(path);
      currentPath = tree.path;
    } catch (err) {
      error = errorText(err, '目录读取失败');
    } finally {
      loading = false;
    }
  }

  async function loadSummary(): Promise<void> {
    try {
      summary = await api.storageSummary();
    } catch {
      summary = null;
    }
  }

  async function loadPaths(): Promise<void> {
    try {
      paths = await api.storagePaths();
    } catch {
      paths = null;
    }
  }

  onMount(() => {
    void load('');
    void loadSummary();
    void loadPaths();
    return () => undefined;
  });
</script>

<section class="ad-view">
  <h2 class="ad-sr-only">数据目录</h2>
  <div class="ad-stat-grid">
    <div class="ad-card ad-stat">
      <span class="ad-stat__label">托管总占用</span>
      <span class="ad-stat__value">{fmtBytes(summary?.bytes ?? 0)}</span>
      <span class="ad-stat__hint">{summary?.dirs ?? 0} 个目录 · {summary?.files ?? 0} 个文件</span>
    </div>
    <div class="ad-card ad-stat">
      <span class="ad-stat__label">站点根目录</span>
      <span class="ad-stat__value">{summary?.site_roots ?? 0}</span>
      <span class="ad-stat__hint">含 index.html 的目录数</span>
    </div>
    <div class="ad-card ad-stat">
      <span class="ad-stat__label">根路径</span>
      <span class="ad-stat__value" style="font-size: var(--text-sm);word-break:break-all">{summary?.root ?? '—'}</span>
      <span class="ad-stat__hint">{summary?.truncated ? '扫描已截断，统计为部分结果' : '统计完整'}</span>
    </div>
  </div>

  <div class="ad-card ad-card--flush">
    <div class="ad-card__head">
      <h3 class="ad-card__title">真实存放位置</h3>
      <span class="ad-card__hint">飞牛「我的应用数据」只映射了共享目录，站点与导入包都在私有数据目录</span>
    </div>
    <div class="ad-table-wrap">
      <table class="ad-table">
        <thead>
          <tr>
            <th>用途</th>
            <th>绝对路径</th>
            <th>说明</th>
          </tr>
        </thead>
        <tbody>
          {#if pathRows.length === 0}
            <tr>
              <td colspan="3" class="ad-empty">路径信息不可用（仅托管在本机的服务可读取）。</td>
            </tr>
          {:else}
            {#each pathRows as row (row.label)}
              <tr>
                <td>{row.label}</td>
                <td style="word-break:break-all">
                  <code>{row.value}</code>
                  <button class="ad-btn ad-btn--ghost ad-btn--sm" type="button" onclick={() => void copyPath(row.value)}>复制</button>
                </td>
                <td class="ad-muted">{row.hint}</td>
              </tr>
            {/each}
          {/if}
        </tbody>
      </table>
    </div>
  </div>

  <div class="ad-toolbar">
    <nav class="ad-crumbs" aria-label="目录路径">
      {#each crumbs as crumb, index (crumb.path)}
        {#if index > 0}<span class="ad-crumbs__sep">/</span>{/if}
        <button class="ad-btn ad-btn--ghost ad-btn--sm" type="button" onclick={() => void load(crumb.path)}>
          {crumb.label}
        </button>
      {/each}
    </nav>
    <span class="ad-toolbar__spacer"></span>
    <button class="ad-btn ad-btn--sm" type="button" onclick={() => void load(currentPath)} disabled={loading}>刷新</button>
    <button class="ad-btn ad-btn--sm" type="button" onclick={() => void load('')}>回到根目录</button>
  </div>

  {#if error}
    <div class="ad-flash ad-flash--err" role="alert">{error}</div>
  {/if}

  <div class="ad-card ad-card--flush">
    {#if loading}
      <div class="ad-empty">正在读取目录…</div>
    {:else if !tree || tree.entries.length === 0}
      <div class="ad-empty">
        <div class="ad-empty__title">目录为空</div>
        <div>该目录下没有可展示的文件或子目录。</div>
      </div>
    {:else}
      <div class="ad-table-wrap">
        <table class="ad-table">
          <thead>
            <tr>
              <th>名称</th>
              <th>类型</th>
              <th>体积</th>
              <th>修改时间</th>
            </tr>
          </thead>
          <tbody>
            {#if tree.parent !== null && tree.parent !== undefined && currentPath !== ''}
              <tr>
                <td colspan="4">
                  <button class="ad-btn ad-btn--ghost ad-btn--sm" type="button" onclick={() => void load(tree?.parent ?? '')}>
                    ↑ 返回上一级
                  </button>
                </td>
              </tr>
            {/if}
            {#each tree.entries as entry (entry.path)}
              <tr>
                <td>
                  {#if entry.kind === 'dir'}
                    <button class="ad-linkbtn" type="button" onclick={() => void load(entry.path)}>{entry.name}/</button>
                  {:else}
                    <span>{entry.name}</span>
                  {/if}
                  {#if entry.is_site_root}
                    <span class="ad-badge ad-badge--accent">站点根</span>
                  {/if}
                </td>
                <td>{entry.kind === 'dir' ? '目录' : '文件'}</td>
                <td class="ad-table__num">{entry.kind === 'dir' ? `${entry.child_count} 项` : fmtBytes(entry.size)}</td>
                <td class="ad-table__num">{fmtTime(entry.modified)}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
      {#if tree.truncated}
        <div class="ad-pager">条目过多，仅展示前一部分内容。</div>
      {/if}
    {/if}
  </div>
</section>
