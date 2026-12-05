<script lang="ts">
  /** 数据目录：浏览托管根目录、查看体积与站点根标记；备份与恢复设置也统一在这里管理。 */
  import { onMount } from 'svelte';
  import { api } from '$lib/api';
  import type { StoragePaths } from '$lib/api';
  import type { StorageSummary } from '$lib/types';
  import { copyText } from '$lib/clipboard';
  import { errorText, fmtBytes } from '$lib/format';
  import DirPicker from '$lib/components/DirPicker.svelte';

  let summary = $state<StorageSummary | null>(null);
  let paths = $state<StoragePaths | null>(null);
  let dataRootInput = $state('');
  /** 备份目录：空串表示继续跟随打包默认表达式。 */
  let backupValue = $state('');
  /** 备份导入上限（MB），0 表示不限制。 */
  let importLimitInput = $state('64');
  let savingDirs = $state(false);
  let savingBackup = $state(false);
  let flash = $state('');
  let saveError = $state('');
  let backupFlash = $state('');
  let backupError = $state('');
  let pickBackup = $state(false);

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

  /** 备份目录当前生效的绝对路径：自定义值优先，否则用服务端解析结果。 */
  const backupShown = $derived.by(() => {
    const raw = backupValue.trim();
    if (raw && !raw.startsWith('${')) return raw;
    return paths?.backup_dir ?? '';
  });

  /** 备份目录下方的说明：默认目录、原始表达式或待保存提示。 */
  const backupNote = $derived.by(() => {
    const raw = backupValue.trim();
    if (!raw) {
      const expr = paths?.backup_expression ?? '';
      return expr ? `当前使用默认目录（${expr}）` : '当前使用默认目录';
    }
    if (raw.startsWith('${')) return `原始表达式：${raw}`;
    if (raw === (paths?.backup_value ?? '').trim()) return '自定义目录，已生效';
    return '已选目录，点「保存备份设置」后生效';
  });

  /** 保存数据目录；与默认落点一致时回传空值，继续跟随默认表达式。 */
  async function saveDirs(): Promise<void> {
    savingDirs = true;
    saveError = '';
    flash = '';
    try {
      const dataValue = dataRootInput.trim();
      await api.putSettings({
        'hosting.data_root': dataValue === (paths?.data_root ?? '') ? '' : dataValue
      });
      flash = '数据目录已保存';
      await loadPaths();
      await loadSummary();
    } catch (err) {
      saveError = errorText(err, '目录设置保存失败');
    } finally {
      savingDirs = false;
    }
  }

  function resetDirs(): void {
    dataRootInput = paths?.data_root_value?.trim() || paths?.data_root || '';
    saveError = '';
    flash = '';
  }

  /** 保存备份目录与导入上限：备份目录留空表示跟随默认表达式。 */
  async function saveBackup(): Promise<void> {
    backupError = '';
    backupFlash = '';
    const limitRaw = importLimitInput.trim();
    if (limitRaw !== '' && !/^\d+$/.test(limitRaw)) {
      backupError = '备份导入上限只能填 0 或正整数（MB）';
      return;
    }
    savingBackup = true;
    try {
      await api.putSettings({
        'backup.dir': backupValue.trim(),
        'backup.max_import_mb': limitRaw === '' ? '64' : limitRaw
      });
      backupFlash = '备份设置已保存';
      await loadPaths();
      await loadBackupSettings();
    } catch (err) {
      backupError = errorText(err, '备份设置保存失败');
    } finally {
      savingBackup = false;
    }
  }

  function resetBackup(): void {
    backupValue = '';
    importLimitInput = '64';
    backupError = '';
    backupFlash = '';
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
    } catch {
      paths = null;
    }
  }

  /** 备份相关设置项：备份目录的原始值与导入上限都存在设置表里。 */
  async function loadBackupSettings(): Promise<void> {
    try {
      const payload = await api.getSettings();
      backupValue = (payload.flat['backup.dir'] ?? '').trim();
      const limit = (payload.flat['backup.max_import_mb'] ?? '').trim();
      importLimitInput = limit === '' ? '64' : limit;
    } catch {
      // 设置读取失败时保持默认展示，不打断目录信息。
      backupValue = paths?.backup_value?.trim() ?? '';
    }
  }

  onMount(() => {
    void loadSummary();
    void loadPaths();
    void loadBackupSettings();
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
    </div>
    <div class="ad-toolbar">
      <button class="ad-btn ad-btn--primary ad-btn--sm" type="button" onclick={() => void saveDirs()} disabled={savingDirs}>
        {savingDirs ? '保存中…' : '保存目录设置'}
      </button>
      <button class="ad-btn ad-btn--ghost ad-btn--sm" type="button" onclick={resetDirs} disabled={savingDirs}>恢复默认</button>
      <span class="ad-toolbar__spacer"></span>
      {#if flash}<span class="ad-badge ad-badge--ok">{flash}</span>{/if}
    </div>
    {#if saveError}
      <div class="ad-flash ad-flash--err" role="alert">{saveError}</div>
    {/if}
  </div>

  <div class="ad-card">
    <div class="ad-card__head">
      <h3 class="ad-card__title">备份与恢复</h3>
      <span class="ad-card__hint">数据库快照的存放位置与导入大小上限；创建、下载与恢复入口在「备份」页。</span>
    </div>
    <div class="ad-form ad-form--settings">
      <div class="ad-form__row ad-form__row--wide">
        <label class="ad-form__label" for="storage-backup-dir">
          备份目录
          {#if paths?.backup_is_default}<span class="ad-badge ad-badge--accent">默认</span>{/if}
        </label>
        <div style="display:flex;gap:8px;align-items:center;width:100%">
          <input
            id="storage-backup-dir"
            class="ad-input"
            bind:value={backupValue}
            placeholder={paths?.backup_dir ?? '默认备份目录'}
            title={backupShown}
            spellcheck="false"
          />
          <div style="display:flex;gap:6px;flex:none">
            <button class="ad-btn ad-btn--sm" type="button" onclick={() => (pickBackup = true)}>浏览…</button>
            {#if backupValue.trim() !== ''}
              <button class="ad-btn ad-btn--sm" type="button" onclick={() => (backupValue = '')}>恢复默认</button>
            {/if}
          </div>
        </div>
        <div class="ad-form__hint" style="margin-top:6px">
          {backupNote}；也可直接填绝对路径或 <code>${'{'}APPSHARE{'}'}</code> 这类表达式，留空表示跟随默认
        </div>
      </div>
      <div class="ad-form__row ad-form__row--wide">
        <label class="ad-form__label" for="storage-import-limit">备份导入上限（MB）</label>
        <input
          id="storage-import-limit"
          class="ad-input"
          bind:value={importLimitInput}
          inputmode="numeric"
          placeholder="64"
          spellcheck="false"
        />
        <div class="ad-form__hint" style="margin-top:6px">导入备份文件的大小上限，填 0 表示不限制</div>
      </div>
    </div>
    <div class="ad-toolbar">
      <button class="ad-btn ad-btn--primary ad-btn--sm" type="button" onclick={() => void saveBackup()} disabled={savingBackup}>
        {savingBackup ? '保存中…' : '保存备份设置'}
      </button>
      <button class="ad-btn ad-btn--ghost ad-btn--sm" type="button" onclick={resetBackup} disabled={savingBackup}>
        恢复默认
      </button>
      <span class="ad-toolbar__spacer"></span>
      {#if backupFlash}<span class="ad-badge ad-badge--ok">{backupFlash}</span>{/if}
    </div>
    {#if backupError}
      <div class="ad-flash ad-flash--err" role="alert">{backupError}</div>
    {/if}
  </div>

  <div class="ad-card ad-card--flush">
    <div class="ad-card__head">
      <h3 class="ad-card__title">真实存放位置</h3>
      <span class="ad-card__hint">数据库固定放在共享目录的 <code>db/</code> 下（<code>@appshare/OneSite/db/onesite.db</code>），不随上面的数据根目录变化；升级后首次启动会自动把旧库搬迁过去，原文件保留在旧位置备用。</span>
    </div>
    <div class="ad-table-wrap">
      <table class="ad-table ad-table--storage">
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
        <table class="ad-table ad-table--grants">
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

{#if pickBackup}
  <DirPicker
    title="备份目录"
    initialPath={backupShown}
    onpicked={(abs) => {
      backupValue = abs;
      pickBackup = false;
    }}
    onclose={() => (pickBackup = false)}
  />
{/if}
