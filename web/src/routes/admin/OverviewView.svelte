<script lang="ts">
  /** 概览：关键指标 + 分类分布 + 存储/备份/日志摘要 + 最近操作。 */
  import { onMount } from 'svelte';
  import { api } from '$lib/api';
  import type { AuditItem, Category } from '$lib/types';
  import { fmtBytes, fmtTime } from '$lib/format';
  import type { AdminTab } from './tabs';

  interface Props {
    onnavigate?: (tab: AdminTab) => void;
  }

  let { onnavigate }: Props = $props();

  let loading = $state(true);
  let error = $state('');
  let siteTotal = $state(0);
  let siteVisible = $state(0);
  let sitePinned = $state(0);
  let siteSample = $state(0);
  let categories = $state<Category[]>([]);
  let userTotal = $state(0);
  let storageBytes = $state(0);
  let storageDirs = $state(0);
  let storageFiles = $state(0);
  let backupTotal = $state(0);
  let backupLatest = $state('');
  let logTotal = $state(0);
  let logErrors = $state(0);
  let audit = $state<AuditItem[]>([]);

  const categoryTotal = $derived(categories.length);

  async function load(): Promise<void> {
    loading = true;
    error = '';
    const [sitesRes, catRes, userRes, storageRes, backupRes, logRes, auditRes] = await Promise.allSettled([
      api.listSites({ page: 1, per_page: 100 }),
      api.listCategories(),
      api.listUsers(),
      api.storageSummary(),
      api.listBackups(),
      api.listLogs({ level: 'all', per_page: 1 }),
      api.listAudit({ page: 1, per_page: 8 })
    ]);

    const failures: string[] = [];

    if (sitesRes.status === 'fulfilled') {
      siteTotal = sitesRes.value.total;
      siteSample = sitesRes.value.items.length;
      siteVisible = sitesRes.value.items.filter((item) => item.is_visible).length;
      sitePinned = sitesRes.value.items.filter((item) => item.is_pinned).length;
    } else {
      failures.push('站点');
    }

    if (catRes.status === 'fulfilled') {
      categories = [...catRes.value.items].sort((a, b) => b.site_count - a.site_count);
    } else {
      failures.push('分类');
    }

    if (userRes.status === 'fulfilled') userTotal = userRes.value.total;
    else failures.push('用户');

    if (storageRes.status === 'fulfilled') {
      storageBytes = storageRes.value.bytes;
      storageDirs = storageRes.value.dirs;
      storageFiles = storageRes.value.files;
    }

    if (backupRes.status === 'fulfilled') {
      backupTotal = backupRes.value.total;
      const items = [...backupRes.value.items].sort((a, b) => b.created_at - a.created_at);
      backupLatest = items[0]?.name ?? '';
    }

    if (logRes.status === 'fulfilled') {
      logTotal = logRes.value.total;
      logErrors = Number(logRes.value.counts?.error ?? 0);
    }

    if (auditRes.status === 'fulfilled') audit = auditRes.value.items;
    else failures.push('审计');

    error = failures.length ? `以下数据加载失败：${failures.join('、')}` : '';
    loading = false;
  }

  onMount(() => {
    void load();
    return () => undefined;
  });

  /** 审计操作者展示名：优先真实用户名，用户被删除时明确标注，系统动作为「系统」。 */
  function actorLabel(item: AuditItem): string {
    if (item.actor_name) return item.actor_name;
    return item.actor_id === null ? '系统' : '已删除用户';
  }

  const siteClicks = $derived(
    categories.reduce((sum, item) => sum + item.site_count, 0)
  );
</script>

<section class="ad-view">
  <div class="ad-toolbar">
    <h2 class="ad-toolbar__title">关键指标</h2>
    <span class="ad-card__hint">数据来自站点、分类、用户、存储、备份与日志接口</span>
    <span class="ad-toolbar__spacer"></span>
    <button class="ad-btn ad-btn--sm" type="button" onclick={() => void load()} disabled={loading}>
      {loading ? '刷新中…' : '刷新'}
    </button>
  </div>

  {#if error}
    <div class="ad-flash ad-flash--err" role="alert">{error}</div>
  {/if}

  <div class="ad-stat-grid">
    <div class="ad-card ad-stat">
      <span class="ad-stat__label">站点总数</span>
      <span class="ad-stat__value">{siteTotal}</span>
      <span class="ad-stat__hint">
        {siteSample < siteTotal ? `样本 ${siteSample} 条中 · ` : ''}可见 {siteVisible} · 置顶 {sitePinned}
      </span>
    </div>
    <div class="ad-card ad-stat">
      <span class="ad-stat__label">分类数</span>
      <span class="ad-stat__value">{categoryTotal}</span>
      <span class="ad-stat__hint">分类下站点合计 {siteClicks}</span>
    </div>
    <div class="ad-card ad-stat">
      <span class="ad-stat__label">管理员账号</span>
      <span class="ad-stat__value">{userTotal}</span>
      <span class="ad-stat__hint">仅内置管理员 admin</span>
    </div>
    <div class="ad-card ad-stat">
      <span class="ad-stat__label">托管占用</span>
      <span class="ad-stat__value">{fmtBytes(storageBytes)}</span>
      <span class="ad-stat__hint">{storageDirs} 个目录 · {storageFiles} 个文件</span>
    </div>
    <div class="ad-card ad-stat">
      <span class="ad-stat__label">备份份数</span>
      <span class="ad-stat__value">{backupTotal}</span>
      <span class="ad-stat__hint">{backupLatest ? `最新 ${backupLatest}` : '尚未创建备份'}</span>
    </div>
    <div class="ad-card ad-stat">
      <span class="ad-stat__label">日志错误</span>
      <span class="ad-stat__value">{logErrors}</span>
      <span class="ad-stat__hint">共 {logTotal} 行日志</span>
    </div>
  </div>

  <div class="ad-grid2">
    <div class="ad-card">
      <div class="ad-card__head">
        <span class="ad-card__title">分类分布</span>
        <button class="ad-btn ad-btn--ghost ad-btn--sm" type="button" onclick={() => onnavigate?.('categories')}>
          管理分类
        </button>
      </div>
      {#if categories.length === 0}
        <div class="ad-empty">
          <div class="ad-empty__title">暂无分类</div>
          <div>创建分类后即可在此查看各分类的站点数量。</div>
        </div>
      {:else}
        <div class="ad-chips">
          {#each categories as category (category.id)}
            <span class="ad-chip">
              <span>{category.name}</span>
              <span class="ad-chip__count">{category.site_count}</span>
            </span>
          {/each}
        </div>
      {/if}
    </div>

    <div class="ad-card">
      <div class="ad-card__head">
        <span class="ad-card__title">快捷操作</span>
      </div>
      <div class="ad-chips">
        <button class="ad-btn ad-btn--sm" type="button" onclick={() => onnavigate?.('sites')}>新增站点</button>
        <button class="ad-btn ad-btn--sm" type="button" onclick={() => onnavigate?.('users')}>修改管理员密码</button>
        <button class="ad-btn ad-btn--sm" type="button" onclick={() => onnavigate?.('backups')}>创建备份</button>
        <button class="ad-btn ad-btn--sm" type="button" onclick={() => onnavigate?.('logs')}>查看日志</button>
        <button class="ad-btn ad-btn--sm" type="button" onclick={() => onnavigate?.('settings')}>修改设置</button>
      </div>
    </div>
  </div>

  <div class="ad-card ad-card--flush">
    <div class="ad-card__head" style="padding: var(--space-4) var(--space-5) 0">
      <span class="ad-card__title">最近操作</span>
      <span class="ad-card__hint">按时间倒序，最多 8 条</span>
    </div>
    {#if audit.length === 0}
      <div class="ad-empty">
        <div class="ad-empty__title">暂无操作记录</div>
        <div>登录、增删站点或修改设置后，审计记录会显示在这里。</div>
      </div>
    {:else}
      <div class="ad-table-wrap">
        <table class="ad-table ad-table--logs">
          <thead>
            <tr>
              <th>时间</th>
              <th>用户</th>
              <th>动作</th>
              <th>对象</th>
              <th>详情</th>
            </tr>
          </thead>
          <tbody>
            {#each audit as item (item.id)}
              <tr>
                <td class="ad-table__num">{fmtTime(item.created_at)}</td>
                <td>{actorLabel(item)}</td>
                <td><span class="ad-badge ad-badge--accent">{item.action}</span></td>
                <td><div class="ad-cell-sub" title={item.target || ''}>{item.target || '—'}</div></td>
                <td><div class="ad-cell-sub" title={item.detail || ''}>{item.detail || '—'}</div></td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}
  </div>
</section>
