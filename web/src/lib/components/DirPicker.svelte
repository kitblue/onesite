<script lang="ts">
  /** 服务器目录选择弹窗：数据目录、备份目录等路径设置共用，选中后回传绝对路径。 */
  import { onMount } from 'svelte';
  import { api } from '$lib/api';
  import type { StorageTree, StorageEntry } from '$lib/types';
  import { errorText } from '$lib/format';

  interface Props {
    /** 弹窗标题里的字段名，如「备份目录」。 */
    title: string;
    /** 打开时定位到的绝对路径，留空则停在第一个根目录。 */
    initialPath?: string;
    /** 选定目录：回传服务器绝对路径。 */
    onpicked: (abs: string) => void;
    onclose: () => void;
  }

  let { title, initialPath = '', onpicked, onclose }: Props = $props();

  let tree = $state<StorageTree | null>(null);
  let loading = $state(false);
  let error = $state('');

  async function loadTree(path: string, root: string): Promise<StorageTree | null> {
    loading = true;
    error = '';
    try {
      const next = await api.storageTree(path, root);
      tree = next;
      return next;
    } catch (err) {
      error = errorText(err, '目录读取失败');
      return null;
    } finally {
      loading = false;
    }
  }

  /** 打开即定位到当前路径所在位置，省得用户从根目录一层层翻。 */
  async function locate(): Promise<void> {
    const first = await loadTree('', '');
    if (!first) return;
    const abs = initialPath.replace(/\/+$/, '');
    if (!abs) return;
    const hit = (first.roots ?? []).find((root) => {
      const base = root.path.replace(/\/+$/, '');
      return abs === base || abs.startsWith(`${base}/`);
    });
    if (!hit) return;
    const rel = abs.slice(hit.path.replace(/\/+$/, '').length).replace(/^\/+/, '');
    if (rel) await loadTree(rel, hit.key);
  }

  onMount(() => {
    void locate();
    return () => undefined;
  });

  /** 当前浏览到的目录绝对路径。 */
  function currentAbs(): string {
    if (!tree) return '';
    const base = tree.root.replace(/\/+$/, '');
    const rel = tree.path;
    return rel ? `${base}/${rel}` : base;
  }

  function enter(entry: StorageEntry): void {
    if (entry.kind !== 'dir') return;
    void loadTree(entry.path, tree?.root_key ?? '');
  }

  function up(): void {
    if (!tree || tree.parent === null) return;
    void loadTree(tree.parent, tree.root_key ?? '');
  }

  function switchRoot(key: string): void {
    void loadTree('', key);
  }

  function choose(): void {
    const abs = currentAbs();
    if (!abs) return;
    onpicked(abs);
  }
</script>

<div style="position:fixed;inset:0;display:flex;align-items:center;justify-content:center;z-index:80">
  <button
    type="button"
    aria-label="关闭目录选择"
    style="position:absolute;inset:0;border:0;padding:0;background:var(--scrim);cursor:default"
    onclick={onclose}
  ></button>
  <div
    role="dialog"
    aria-modal="true"
    tabindex="-1"
    aria-label="选择服务器目录"
    style="position:relative;width:min(720px,92vw);max-height:82vh;display:flex;flex-direction:column;background:var(--bg-elevated);color:var(--text);border:1px solid var(--border);border-radius:12px;box-shadow:var(--shadow-xl);overflow:hidden"
  >
    <div style="padding:14px 16px;border-bottom:1px solid var(--border);font-weight:600">
      选择{title}
    </div>
    <div style="padding:10px 16px;border-bottom:1px solid var(--divider);display:flex;gap:8px;align-items:center;flex-wrap:wrap">
      <button class="ad-btn ad-btn--sm" type="button" onclick={up} disabled={!tree || tree.parent === null}
        >上一级</button
      >
      {#each tree?.roots ?? [] as root (root.key)}
        <button
          class={tree?.root_key === root.key ? 'ad-btn ad-btn--sm ad-btn--primary' : 'ad-btn ad-btn--sm'}
          type="button"
          title={root.path}
          onclick={() => switchRoot(root.key)}
        >
          {root.label}
        </button>
      {/each}
    </div>
    <div style="padding:8px 16px;font-family:ui-monospace,Consolas,monospace;font-size:12px;color:var(--text-muted);word-break:break-all">
      {currentAbs() || '—'}
    </div>
    <div style="padding:0 16px 8px;overflow:auto;flex:1;min-height:180px">
      {#if error}
        <div class="ad-flash ad-flash--err" role="alert">{error}</div>
      {:else if loading}
        <div class="ad-empty">正在读取目录…</div>
      {:else if (tree?.entries ?? []).filter((entry) => entry.kind === 'dir').length === 0}
        <div class="ad-empty">该目录下没有子目录，可直接选择当前目录</div>
      {:else}
        {#each (tree?.entries ?? []).filter((entry) => entry.kind === 'dir') as entry (entry.path)}
          <button
            type="button"
            style="display:flex;width:100%;gap:8px;align-items:center;padding:8px 10px;border:0;border-radius:8px;background:transparent;color:inherit;cursor:pointer;text-align:left"
            onclick={() => enter(entry)}
          >
            <span aria-hidden="true" style="color:var(--text-muted)">▸</span>
            <span style="flex:1;word-break:break-all">{entry.name}</span>
            <span style="color:var(--text-muted);font-size:12px">{entry.child_count} 项</span>
          </button>
        {/each}
      {/if}
    </div>
    <div style="padding:12px 16px;border-top:1px solid var(--border);display:flex;justify-content:flex-end;gap:8px">
      <button class="ad-btn ad-btn--sm" type="button" onclick={onclose}>取消</button>
      <button class="ad-btn ad-btn--sm ad-btn--primary" type="button" onclick={choose} disabled={loading || !tree}>
        选择此目录
      </button>
    </div>
  </div>
</div>
