<script lang="ts">
  /** 数据目录：浏览托管根目录、查看体积与站点根标记。 */
  import { onMount } from 'svelte';
  import { api } from '$lib/api';
  import type { StoragePaths } from '$lib/api';
  import type { StorageSummary } from '$lib/types';
  import { copyText } from '$lib/clipboard';
  import { errorText, fmtBytes } from '$lib/format';

  let summary = $state<StorageSummary | null>(null);
  let paths = $state<StoragePaths | null>(null);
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

  /** 数据库类型与版本：SQLite 库版本 + schema 版本，展示在「数据目录」下方。 */
  const dbInfo = $derived(
    paths?.database
      ? `${paths.database.engine} ${paths.database.sqlite_version} · schema v${paths.database.schema_version} · ${fmtBytes(paths.database.size_bytes)}`
      : '—'
  );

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
        <span class="ad-form__label">数据库类型</span>
        <div class="ad-form__hint" data-testid="storage-db-info">{dbInfo}</div>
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

</section>
