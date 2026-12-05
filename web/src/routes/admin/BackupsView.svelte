<script lang="ts">
  /** 备份与恢复：列出数据库备份、创建、下载、导入与恢复（均需二次确认）。 */
  import { onMount } from 'svelte';
  import { api } from '$lib/api';
  import type { BackupItem, BackupList } from '$lib/types';
  import { errorText, fmtBytes, fmtTime } from '$lib/format';
  import { pushToast } from '$lib/stores/toast';

  interface Props {
    onchanged?: () => void;
  }

  let { onchanged }: Props = $props();

  let loading = $state(true);
  let busy = $state('');
  let error = $state('');
  let list = $state<BackupList | null>(null);

  let showCreate = $state(false);
  let note = $state('');

  let importFile = $state<File | null>(null);
  let importName = $state('');
  let showImport = $state(false);
  /** 备份导入上限（MB），0 = 不限制；读取设置失败时按默认 64 展示。 */
  let maxImportMb = $state(64);

  let restoreTarget = $state<BackupItem | null>(null);
  let restoreConfirm = $state('');

  async function load(): Promise<void> {
    loading = true;
    error = '';
    try {
      list = await api.listBackups();
    } catch (err) {
      error = errorText(err, '备份列表读取失败');
      list = null;
    } finally {
      loading = false;
    }
  }

  async function loadLimits(): Promise<void> {
    try {
      const payload = await api.getSettings();
      const raw = Number.parseInt(payload.flat['backup.max_import_mb'] ?? '', 10);
      if (Number.isFinite(raw) && raw >= 0) maxImportMb = raw;
    } catch {
      // 保持默认展示，不打断备份页主体功能
    }
  }

  async function create(): Promise<void> {
    busy = 'create';
    try {
      const result = await api.createBackup(note.trim() || undefined);
      showCreate = false;
      note = '';
      pushToast(`备份已创建：${result.backup.name}`, 'success');
      onchanged?.();
      await load();
    } catch (err) {
      pushToast(`创建备份失败：${errorText(err, '未知错误')}`, 'error');
    } finally {
      busy = '';
    }
  }

  function pickFile(event: Event): void {
    const input = event.currentTarget as HTMLInputElement;
    const file = input.files?.[0] ?? null;
    importFile = file;
    importName = file ? file.name.replace(/\.(db|sqlite3?|bak)$/i, '') : '';
    if (file) showImport = true;
    input.value = '';
  }

  async function submitImport(): Promise<void> {
    if (!importFile) return;
    if (maxImportMb > 0 && importFile.size > maxImportMb * 1024 * 1024) {
      pushToast(
        `备份文件超过 ${maxImportMb} MB 上限，可在「数据目录 → 备份与恢复 → 备份导入上限（MB）」调高`,
        'warning'
      );
      return;
    }
    busy = 'import';
    try {
      const result = await api.importBackup(importFile, importName.trim() || undefined);
      showImport = false;
      importFile = null;
      pushToast(`已导入备份：${result.backup.name}`, 'success');
      onchanged?.();
      await load();
    } catch (err) {
      pushToast(`导入失败：${errorText(err, '未知错误')}`, 'error');
    } finally {
      busy = '';
    }
  }

  async function submitRestore(): Promise<void> {
    const target = restoreTarget;
    if (!target) return;
    if (restoreConfirm.trim() !== target.name) {
      pushToast('备份名不匹配，请完整输入备份文件名以确认', 'warning');
      return;
    }
    busy = 'restore';
    try {
      const result = await api.restoreBackup(target.name);
      restoreTarget = null;
      restoreConfirm = '';
      pushToast(
        `已从 ${result.restored} 恢复（结构版本 ${result.schema_version}）`,
        'success'
      );
      onchanged?.();
      await load();
    } catch (err) {
      pushToast(`恢复失败：${errorText(err, '未知错误')}`, 'error');
    } finally {
      busy = '';
    }
  }

  function kindLabel(kind: BackupItem['kind']): string {
    switch (kind) {
      case 'manual':
        return '手动';
      case 'imported':
        return '导入';
      case 'safety':
        return '恢复前自动';
      case 'auto':
        return '自动';
      default:
        return '其他';
    }
  }

  onMount(() => {
    void load();
    void loadLimits();
    return () => undefined;
  });
</script>

<section class="ad-view">
  <div class="ad-toolbar">
    <h2 class="ad-toolbar__title">数据库备份</h2>
    <span class="ad-card__hint">
      {list ? `共 ${list.total} 份 · 目录 ${list.dir}` : '备份目录未知'}
    </span>
    <span class="ad-toolbar__spacer"></span>
    <button class="ad-btn ad-btn--sm" type="button" onclick={() => void load()} disabled={loading}>刷新</button>
    <label class="ad-btn ad-btn--sm">
      导入备份
      <input type="file" accept=".db,.sqlite,.sqlite3,.bak" hidden onchange={pickFile} />
    </label>
    <button class="ad-btn ad-btn--primary" type="button" onclick={() => (showCreate = true)}>创建备份</button>
  </div>

  {#if error}
    <div class="ad-flash ad-flash--err" role="alert">{error}</div>
  {/if}

  <div class="ad-card ad-card--flush">
    {#if loading}
      <div class="ad-empty">正在读取备份列表…</div>
    {:else if !list || list.items.length === 0}
      <div class="ad-empty">
        <div class="ad-empty__title">还没有备份</div>
        <div>点击「创建备份」生成第一份数据库快照，也可导入已有的备份文件。</div>
      </div>
    {:else}
      <div class="ad-table-wrap">
        <table class="ad-table ad-table--backups">
          <thead>
            <tr>
              <th>备份文件</th>
              <th>类型</th>
              <th>体积</th>
              <th>创建时间</th>
              <th style="text-align:right">操作</th>
            </tr>
          </thead>
          <tbody>
            {#each list.items as item (item.name)}
              <tr>
                <td class="ad-cell-title">{item.name}</td>
                <td><span class="ad-badge">{kindLabel(item.kind)}</span></td>
                <td class="ad-table__num">{fmtBytes(item.size)}</td>
                <td class="ad-table__num">{fmtTime(item.created_at)}</td>
                <td>
                  <div class="ad-table__actions">
                    <a class="ad-btn ad-btn--sm" href={api.backupDownloadUrl(item.name)} download={item.name}>下载</a>
                    <button
                      class="ad-btn ad-btn--sm ad-btn--danger"
                      type="button"
                      onclick={() => {
                        restoreTarget = item;
                        restoreConfirm = '';
                      }}
                    >
                      恢复
                    </button>
                  </div>
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}
  </div>
</section>

{#if showCreate}
  <div class="ad-scrim" role="presentation" onclick={() => (showCreate = false)}></div>
  <form
    class="ad-dialog"
    onsubmit={(event) => {
      event.preventDefault();
      void create();
    }}
  >
    <div class="ad-dialog__title">创建备份</div>
    <div class="ad-form">
      <div class="ad-form__row ad-form__row--wide">
        <label class="ad-form__label" for="backup-note">备注（可选）</label>
        <input id="backup-note" class="ad-input" bind:value={note} placeholder="例如 升级前快照" />
      </div>
    </div>
    <div class="ad-dialog__foot">
      <button class="ad-btn" type="button" onclick={() => (showCreate = false)}>取消</button>
      <button class="ad-btn ad-btn--primary" type="submit" disabled={busy === 'create'}>
        {busy === 'create' ? '创建中…' : '创建'}
      </button>
    </div>
  </form>
{/if}

{#if showImport && importFile}
  <div class="ad-scrim" role="presentation" onclick={() => (showImport = false)}></div>
  <form
    class="ad-dialog"
    onsubmit={(event) => {
      event.preventDefault();
      void submitImport();
    }}
  >
    <div class="ad-dialog__title">导入备份文件</div>
    <p class="ad-card__hint">
      将导入 {importFile.name}（{fmtBytes(importFile.size)}）。导入只新增一份备份记录，不会覆盖现有数据库。当前导入上限：{maxImportMb > 0 ? `${maxImportMb} MB` : '不限制'}。
    </p>
    <div class="ad-form">
      <div class="ad-form__row ad-form__row--wide">
        <label class="ad-form__label" for="import-name">保存名称</label>
        <input id="import-name" class="ad-input" bind:value={importName} />
      </div>
    </div>
    <div class="ad-dialog__foot">
      <button class="ad-btn" type="button" onclick={() => (showImport = false)}>取消</button>
      <button class="ad-btn ad-btn--primary" type="submit" disabled={busy === 'import'}>
        {busy === 'import' ? '导入中…' : '确认导入'}
      </button>
    </div>
  </form>
{/if}

{#if restoreTarget}
  <div class="ad-scrim" role="presentation" onclick={() => (restoreTarget = null)}></div>
  <form
    class="ad-dialog"
    onsubmit={(event) => {
      event.preventDefault();
      void submitRestore();
    }}
  >
    <div class="ad-dialog__title">从备份恢复数据库</div>
    <p class="ad-card__hint">
      恢复会以 {restoreTarget.name} 覆盖当前数据库内容，系统会在恢复前自动生成一份安全备份。请输入备份文件名以确认操作。
    </p>
    <div class="ad-form">
      <div class="ad-form__row ad-form__row--wide">
        <label class="ad-form__label" for="restore-confirm">确认备份名</label>
        <input id="restore-confirm" class="ad-input" bind:value={restoreConfirm} placeholder={restoreTarget.name} />
      </div>
    </div>
    <div class="ad-dialog__foot">
      <button class="ad-btn" type="button" onclick={() => (restoreTarget = null)}>取消</button>
      <button
        class="ad-btn ad-btn--danger"
        type="submit"
        disabled={busy === 'restore' || restoreConfirm.trim() !== restoreTarget.name}
      >
        {busy === 'restore' ? '恢复中…' : '确认恢复'}
      </button>
    </div>
  </form>
{/if}
