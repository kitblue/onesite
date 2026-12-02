<script lang="ts">
  /** 数据目录：浏览托管根目录、查看体积与站点根标记。 */
  import { onMount } from 'svelte';
  import { api } from '$lib/api';
  import type { StoragePaths } from '$lib/api';
  import type { StorageSummary, StorageTree } from '$lib/types';
  import { copyText } from '$lib/clipboard';
  import { errorText, fmtBytes, fmtTime } from '$lib/format';

  let loading = $state(true);
  let error = $state('');
  let tree = $state<StorageTree | null>(null);
  let summary = $state<StorageSummary | null>(null);
  let paths = $state<StoragePaths | null>(null);
  let currentPath = $state('');
  let dataRootInput = $state('');
  let backupInput = $state('');
  let saving = $state(false);
  let flash = $state('');
  let saveError = $state('');

  /** 目录真实路径行：标签 + 绝对路径。 */
  const pathRows = $derived.by(() => {
    if (!paths) return [] as { label: string; value: string }[];
    return [
      { label: '数据根目录', value: paths.data_root },
      { label: '站点托管目录', value: paths.sites_dir },
      { label: '上传包暂存', value: paths.zips_dir },
      { label: '备份目录', value: paths.backup_dir },
      { label: '配置文件（数据库）', value: paths.db_file }
    ];
  });

  /** 保存数据目录与备份目录（两者统一在本页设置）。 */
  async function saveDirs(): Promise<void> {
    saving = true;
    saveError = '';
    flash = '';
    try {
      // 输入框默认展示真实路径，保存时若与当前默认落点一致则回传空值，继续跟随变量。
      const dataValue = dataRootInput.trim();
      const backupValue = backupInput.trim();
      await api.putSettings({
        'hosting.data_root': dataValue === (paths?.data_root ?? '') ? '' : dataValue,
        'backup.dir': backupValue === (paths?.backup_dir ?? '') ? '' : backupValue
      });
      flash = '目录设置已保存';
      await loadPaths();
      await loadSummary();
      await load('');
    } catch (err) {
      saveError = errorText(err, '目录设置保存失败');
    } finally {
      saving = false;
    }
  }

  function resetDirs(): void {
    dataRootInput = paths?.data_root ?? '';
    backupInput = paths?.backup_dir ?? '';
    saveError = '';
    flash = '';
  }

  /** 复制路径并给出反馈：局域网 http 下 Clipboard API 不可用，交给 copyText 兜底。 */
  async function copyPath(value: string): Promise<void> {
    if (!value) return;
    saveError = '';
    if (await copyText(value)) {
      flash = '路径已复制';
    } else {
      flash = '';
      saveError = '复制失败，请手动选中路径复制';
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
      dataRootInput = paths.data_root_value?.trim() || paths.data_root;
      backupInput = paths.backup_value?.trim() || paths.backup_dir;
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

  <div class="ad-card">
    <div class="ad-card__head">
      <h3 class="ad-card__title">目录设置</h3>
    </div>
    <div class="ad-form ad-form--settings">
      <div class="ad-form__row ad-form__row--wide">
        <label class="ad-form__label" for="storage-data-root">
          数据目录
          {#if paths?.data_root_is_default}<span class="ad-badge ad-badge--accent">默认</span>{/if}
        </label>
        <input
          id="storage-data-root"
          class="ad-input"
          bind:value={dataRootInput}
          placeholder={paths?.data_root ?? ''}
          spellcheck="false"
        />
      </div>
      <div class="ad-form__row ad-form__row--wide">
        <label class="ad-form__label" for="storage-backup-dir">
          备份目录
          {#if paths?.backup_is_default}<span class="ad-badge ad-badge--accent">默认</span>{/if}
        </label>
        <input
          id="storage-backup-dir"
          class="ad-input"
          bind:value={backupInput}
          placeholder={paths?.backup_dir ?? ''}
          spellcheck="false"
        />
      </div>
    </div>
    <div class="ad-toolbar">
      <button class="ad-btn ad-btn--primary ad-btn--sm" type="button" onclick={() => void saveDirs()} disabled={saving}>
        {saving ? '保存中…' : '保存目录设置'}
      </button>
      <button class="ad-btn ad-btn--ghost ad-btn--sm" type="button" onclick={resetDirs} disabled={saving}>恢复默认</button>
      <span class="ad-toolbar__spacer"></span>
      {#if flash}<span class="ad-badge ad-badge--ok">{flash}</span>{/if}
    </div>
    {#if saveError}
      <div class="ad-flash ad-flash--err" role="alert">{saveError}</div>
    {/if}
  </div>

  <div class="ad-card ad-card--flush">
    <div class="ad-card__head">
      <h3 class="ad-card__title">真实存放位置</h3>
      <span class="ad-card__hint">数据库固定放在共享目录的 <code>db/</code> 下（<code>@appshare/OneSite/db/onesite.db</code>），不随上面的数据根目录变化；升级后首次启动会自动把旧库搬迁过去，原文件保留在旧位置备用。</span>
    </div>
    <div class="ad-table-wrap">
      <table class="ad-table">
        <thead>
          <tr>
            <th>用途</th>
            <th>绝对路径</th>
          </tr>
        </thead>
        <tbody>
          {#if pathRows.length === 0}
            <tr>
              <td colspan="2" class="ad-empty">路径信息不可用（仅托管在本机的服务可读取）。</td>
            </tr>
          {:else}
            {#each pathRows as row (row.label)}
              <tr>
                <td>{row.label}</td>
                <td style="word-break:break-all">
                  <code>{row.value}</code>
                  <button class="ad-btn ad-btn--ghost ad-btn--sm" type="button" onclick={() => void copyPath(row.value)}>复制</button>
                </td>
              </tr>
            {/each}
          {/if}
        </tbody>
      </table>
    </div>
  </div>

  <div class="ad-card ad-card--flush">
    <div class="ad-card__head">
      <h3 class="ad-card__title">飞牛授权目录</h3>
      <span class="ad-badge ad-badge--accent">{paths?.authorized_dirs?.length ?? 0} 个</span>
    </div>
    {#if (paths?.authorized_dirs?.length ?? 0) === 0}
      <div class="ad-empty">
        <div class="ad-empty__title">平台没有下发授权目录</div>
        <div>
          到飞牛「应用中心 → OneSite → 应用设置 → 授权目录」授权并重启应用后，这里会列出路径，
          同一批路径也会作为只读根出现在「站点 → 导入 → 服务器目录」的根目录下拉里。
        </div>
      </div>
    {:else}
      <div class="ad-table-wrap">
        <table class="ad-table">
          <thead>
            <tr>
              <th>授权路径</th>
              <th>状态</th>
              <th></th>
            </tr>
          </thead>
          <tbody>
            {#each paths?.authorized_dirs ?? [] as dir (dir.path)}
              <tr>
                <td style="word-break:break-all"><code>{dir.path}</code></td>
                <td>
                  {#if dir.exists}
                    <span class="ad-badge ad-badge--ok">可访问</span>
                  {:else}
                    <span class="ad-badge">未挂载</span>
                  {/if}
                </td>
                <td>
                  <button class="ad-btn ad-btn--ghost ad-btn--sm" type="button" onclick={() => void copyPath(dir.path)}>
                    复制
                  </button>
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}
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
