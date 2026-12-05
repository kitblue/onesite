<script lang="ts">
  /** 分类管理：新增、重命名、排序调整、删除（带站点数量提示）。 */
  import { onMount } from 'svelte';
  import { api } from '$lib/api';
  import type { Category } from '$lib/types';
  import { errorText, fmtTime } from '$lib/format';
  import CategoryIcon from '$lib/components/CategoryIcon.svelte';
  import CategoryIconPicker from '$lib/components/CategoryIconPicker.svelte';

  interface Props {
    onchanged?: () => void;
  }

  let { onchanged }: Props = $props();

  let loading = $state(true);
  let error = $state('');
  let flash = $state('');

  let items = $state<Category[]>([]);
  let newName = $state('');
  let newIcon = $state('');
  let creating = $state(false);
  let formError = $state('');

  let editingId = $state<number | null>(null);
  let editName = $state('');
  let editIcon = $state('');
  let pendingDelete = $state<Category | null>(null);

  const totalSites = $derived(items.reduce((sum, item) => sum + item.site_count, 0));

  async function load(): Promise<void> {
    loading = true;
    error = '';
    try {
      const result = await api.listCategories();
      items = [...result.items].sort((a, b) => a.sort_order - b.sort_order || a.id - b.id);
    } catch (err) {
      error = errorText(err, '分类加载失败');
      items = [];
    } finally {
      loading = false;
    }
  }

  async function create(): Promise<void> {
    const name = newName.trim();
    if (!name) {
      formError = '分类名称不能为空';
      return;
    }
    creating = true;
    formError = '';
    try {
      await api.createCategory({ name, icon: newIcon.trim(), sort_order: items.length });
      newName = '';
      newIcon = '';
      flash = `已新增分类「${name}」`;
      onchanged?.();
      await load();
    } catch (err) {
      formError = errorText(err, '新增分类失败');
    } finally {
      creating = false;
    }
  }

  function startEdit(category: Category): void {
    editingId = category.id;
    editName = category.name;
    editIcon = category.icon;
  }

  async function saveEdit(category: Category): Promise<void> {
    const name = editName.trim();
    if (!name) return;
    try {
      await api.updateCategory(category.id, { name, icon: editIcon.trim() });
      editingId = null;
      flash = `已更新分类「${name}」`;
      onchanged?.();
      await load();
    } catch (err) {
      error = errorText(err, '更新分类失败');
    }
  }

  async function move(category: Category, delta: number): Promise<void> {
    const index = items.findIndex((item) => item.id === category.id);
    const target = index + delta;
    if (index < 0 || target < 0 || target >= items.length) return;
    const ordered = [...items];
    const [moved] = ordered.splice(index, 1);
    ordered.splice(target, 0, moved);
    items = ordered;
    try {
      await api.reorderCategories(ordered.map((item) => item.id));
      flash = `已调整「${category.name}」的排序`;
      onchanged?.();
      await load();
    } catch (err) {
      error = errorText(err, '排序保存失败');
      await load();
    }
  }

  async function confirmDelete(): Promise<void> {
    const target = pendingDelete;
    if (!target) return;
    pendingDelete = null;
    try {
      await api.deleteCategory(target.id);
      flash = `已删除分类「${target.name}」`;
      onchanged?.();
      await load();
    } catch (err) {
      error = errorText(err, '删除分类失败');
    }
  }

  onMount(() => {
    void load();
    return () => undefined;
  });
</script>

<section class="ad-view">
  <h2 class="ad-sr-only">分类管理</h2>
  <div class="ad-card">
    <div class="ad-card__head">
      <span class="ad-card__title">新增分类</span>
      <span class="ad-card__hint">共 {items.length} 个分类 · 合计 {totalSites} 个站点</span>
    </div>
    {#if formError}
      <div class="ad-flash ad-flash--err" role="alert" style="margin-bottom: var(--space-3)">{formError}</div>
    {/if}
    <form
      class="ad-toolbar"
      onsubmit={(event) => {
        event.preventDefault();
        void create();
      }}
    >
      <input class="ad-input" style="max-width:220px" placeholder="分类名称" bind:value={newName} />
      <CategoryIconPicker value={newIcon} onchange={(next) => (newIcon = next)} />
      <button class="ad-btn ad-btn--primary" type="submit" disabled={creating}>{creating ? '新增中…' : '新增'}</button>
      <span class="ad-toolbar__spacer"></span>
      <button class="ad-btn ad-btn--sm" type="button" onclick={() => void load()} disabled={loading}>刷新</button>
    </form>
  </div>

  {#if flash}
    <div class="ad-flash ad-flash--ok" role="status">{flash}</div>
  {/if}
  {#if error}
    <div class="ad-flash ad-flash--err" role="alert">{error}</div>
  {/if}

  <div class="ad-card ad-card--flush">
    {#if loading}
      <div class="ad-empty">正在加载分类…</div>
    {:else if items.length === 0}
      <div class="ad-empty">
        <div class="ad-empty__title">还没有分类</div>
        <div>使用上方表单创建第一个分类，随后即可在站点中归类。</div>
      </div>
    {:else}
      <div class="ad-table-wrap">
        <table class="ad-table ad-table--cats">
          <thead>
            <tr>
              <th>排序</th>
              <th>分类名称</th>
              <th>图标</th>
              <th>站点数</th>
              <th>创建时间</th>
              <th style="text-align:right">操作</th>
            </tr>
          </thead>
          <tbody>
            {#each items as category, index (category.id)}
              <tr>
                <td class="ad-table__num">{category.sort_order}</td>
                <td>
                  {#if editingId === category.id}
                    <input class="ad-input" style="max-width:180px" bind:value={editName} />
                  {:else}
                    <div class="ad-cell-title">{category.name}</div>
                  {/if}
                </td>
                <td>
                  {#if editingId === category.id}
                    <CategoryIconPicker value={editIcon} onchange={(next) => (editIcon = next)} />
                  {:else}
                    <span
                      title={category.icon || '未设置图标'}
                      style="display:inline-flex;align-items:center;justify-content:center;width:28px;height:28px;border-radius:6px;border:1px solid rgba(127,127,127,.28)"
                    >
                      <CategoryIcon icon={category.icon} size={18} label={category.name} />
                    </span>
                  {/if}
                </td>
                <td class="ad-table__num">
                  <span class="ad-badge ad-badge--accent">{category.site_count}</span>
                </td>
                <td class="ad-table__num">{fmtTime(category.created_at)}</td>
                <td>
                  <div class="ad-table__actions">
                    {#if editingId === category.id}
                      <button class="ad-btn ad-btn--sm ad-btn--primary" type="button" onclick={() => void saveEdit(category)}>
                        保存
                      </button>
                      <button class="ad-btn ad-btn--sm" type="button" onclick={() => (editingId = null)}>取消</button>
                    {:else}
                      <button class="ad-btn ad-btn--sm" type="button" onclick={() => startEdit(category)}>重命名</button>
                      <button class="ad-btn ad-btn--sm" type="button" onclick={() => void move(category, -1)} disabled={index === 0}>
                        上移
                      </button>
                      <button
                        class="ad-btn ad-btn--sm"
                        type="button"
                        onclick={() => void move(category, 1)}
                        disabled={index === items.length - 1}
                      >
                        下移
                      </button>
                      <button class="ad-btn ad-btn--sm ad-btn--danger" type="button" onclick={() => (pendingDelete = category)}>
                        删除
                      </button>
                    {/if}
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

{#if pendingDelete}
  <div class="ad-scrim" role="presentation" onclick={() => (pendingDelete = null)}></div>
  <div class="ad-dialog" role="dialog" aria-modal="true">
    <div class="ad-dialog__title">删除分类</div>
    <p class="ad-card__hint">
      分类「{pendingDelete.name}」下有 {pendingDelete.site_count} 个站点。删除后这些站点会变为未分类，操作不可撤销。
    </p>
    <div class="ad-dialog__foot">
      <button class="ad-btn" type="button" onclick={() => (pendingDelete = null)}>取消</button>
      <button class="ad-btn ad-btn--danger" type="button" onclick={() => void confirmDelete()}>确认删除</button>
    </div>
  </div>
{/if}
