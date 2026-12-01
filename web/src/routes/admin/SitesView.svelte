<script lang="ts">
  /** 站点管理：检索、分类筛选、可见性切换、新增/编辑/删除。 */
  import { onMount } from 'svelte';
  import { api, ApiError, type SiteInput } from '$lib/api';
  import type { Category, Site, SiteInfo } from '$lib/types';
  import { techGroups } from '$lib/tech';
  import { errorText, fmtBytes, fmtTime } from '$lib/format';
  import IconPicker from '$lib/components/IconPicker.svelte';

  interface Props {
    onchanged?: () => void;
  }

  /** 站点名称识别来源的展示文案，与服务端 `naming::NameSource` 的取值一一对应。 */
  const IMPORT_NAME_SOURCES: Record<string, string> = {
    filename: '上传文件名',
    title: '网页标题',
    manifest: '应用清单',
    readme: 'README',
    package: 'package.json'
  };

  let { onchanged }: Props = $props();

  let loading = $state(true);
  let error = $state('');
  let flash = $state('');

  let keyword = $state('');
  let categoryFilter = $state<string>('all');
  let visibilityFilter = $state<string>('all');
  let page = $state(1);
  let perPage = $state(20);

  let items = $state<Site[]>([]);
  let total = $state(0);
  let totalPages = $state(1);
  let categories = $state<Category[]>([]);

  let editing = $state<Site | null>(null);
  let showForm = $state(false);
  let saving = $state(false);
  let formError = $state('');
  let pendingDelete = $state<Site | null>(null);
  let techBusy = $state(false);

  /* ------------------------------ 上传 zip 建站 ------------------------------ */
  let importOpen = $state(false);
  let importFile = $state<File | null>(null);
  let importTitle = $state('');
  let importDescription = $state('');
  let importCategoryId = $state<number | null>(null);
  let importVisible = $state(true);
  let importing = $state(false);
  let importPercent = $state(0);
  let importError = $state('');
  let importAbort: AbortController | null = null;
  /** 上传上限（字节），0 表示不限制；由设置项 hosting.max_upload_mb 决定。 */
  let uploadLimit = $state(0);
  /** 服务器目录直接建站：填的是已解压目录的绝对路径。 */
  let importPathInput = $state('');
  let importPathBusy = $state(false);
  let importMode = $state<'zip' | 'path'>('zip');
  /** 最近一次建站生成的访问地址，供一键复制与打开。 */
  let lastImportUrl = $state('');

  const uploadLimitText = $derived(uploadLimit > 0 ? `最大 ${fmtBytes(uploadLimit)}` : '不限大小');

  async function loadUploadLimit(): Promise<void> {
    try {
      const payload = await api.getSettings();
      const flat = (payload as unknown as { settings?: Record<string, string> }).settings ?? {};
      const raw = Number.parseInt((flat['hosting.max_upload_mb'] ?? '').toString(), 10);
      uploadLimit = Number.isFinite(raw) && raw > 0 ? raw * 1024 * 1024 : 0;
    } catch {
      uploadLimit = 0;
    }
  }

  /** 服务器目录导入：跳过上传，直接复制已解压目录建站（适合 H5 游戏等大体积站点）。 */
  async function submitImportPath(): Promise<void> {
    if (importPathBusy) return;
    const path = importPathInput.trim();
    if (!path) {
      importError = '请填写服务器上已解压站点的目录绝对路径';
      return;
    }
    importError = '';
    importPathBusy = true;
    try {
      const result = await api.importSitePath(path, {
        title: importTitle,
        description: importDescription,
        isVisible: importVisible
      });
      importOpen = false;
      importPathInput = '';
      lastImportUrl = result.site.url;
      flash =
        `已从目录建站「${result.site.title}」，复制 ${fmtBytes(result.bytes ?? 0)}，访问地址 ${result.site.url}`;
      onchanged?.();
      await load();
      await loadCategories();
    } catch (err) {
      importError = err instanceof ApiError ? err.message : errorText(err, '目录导入失败');
    } finally {
      importPathBusy = false;
    }
  }

  let form = $state<SiteInput>({
    title: '',
    url: '',
    description: '',
    icon_url: '',
    category_id: null,
    sort_order: 0,
    is_pinned: false,
    is_visible: true
  });

  async function loadCategories(): Promise<void> {
    try {
      const result = await api.listCategories();
      categories = result.items;
    } catch {
      categories = [];
    }
  }

  async function load(): Promise<void> {
    loading = true;
    error = '';
    try {
      const result = await api.listSites({
        page,
        per_page: perPage,
        keyword: keyword.trim() || undefined,
        category_id: categoryFilter === 'all' ? undefined : Number(categoryFilter),
        visible: visibilityFilter === 'all' ? undefined : visibilityFilter === 'visible'
      });
      items = result.items;
      total = result.total;
      totalPages = Math.max(1, result.total_pages);
      if (page > totalPages) {
        page = totalPages;
        await load();
      }
    } catch (err) {
      error = errorText(err, '站点列表加载失败');
      items = [];
    } finally {
      loading = false;
    }
  }

  function categoryName(id: number | null): string {
    if (id === null || id === undefined) return '未分类';
    return categories.find((item) => item.id === id)?.name ?? `分类 ${id}`;
  }

  /** 支持情况徽章配色：可用绿、部分可用黄、不可用红。 */
  function supportTone(info?: SiteInfo): string {
    if (!info) return 'accent';
    if (info.support === 'ok') return 'ok';
    if (info.support === 'partial') return 'warn';
    if (info.support === 'unsupported') return 'err';
    return 'accent';
  }

  /** 性质单元格的副标题：优先显示识别到的资源包类型，其次入口文件。 */
  function kindSub(info?: SiteInfo): string {
    if (!info) return '';
    if (info.pack_label) return info.pack_label;
    return info.entry ?? '';
  }

  function openCreate(): void {
    editing = null;
    formError = '';
    form = {
      title: '',
      url: '',
      description: '',
      icon_url: '',
      category_id: categories[0]?.id ?? null,
      sort_order: 0,
      is_pinned: false,
      is_visible: true
    };
    showForm = true;
  }

  function openEdit(site: Site): void {
    editing = site;
    formError = '';
    form = {
      title: site.title,
      url: site.url,
      description: site.description ?? '',
      icon_url: site.icon_url ?? '',
      category_id: site.category_id,
      sort_order: site.sort_order,
      is_pinned: site.is_pinned,
      is_visible: site.is_visible
    };
    showForm = true;
    // 列表数据里已带缓存的技术标签，这里再拉一次详情，目录有变化时后端会自动重扫。
    void loadTech(site.id, false);
  }

  /** 读取站点技术信息；force=true 时忽略后端缓存强制重扫目录。 */
  async function loadTech(id: number, force: boolean): Promise<void> {
    if (techBusy) return;
    techBusy = true;
    try {
      const detail = await api.detailSite(id, force);
      if (editing && editing.id === id) editing = detail;
      const index = items.findIndex((item) => item.id === id);
      if (index >= 0) items[index] = { ...items[index], tech: detail.tech };
    } catch {
      // 技术信息是附加内容，探测失败不影响站点编辑
    } finally {
      techBusy = false;
    }
  }

  async function submit(): Promise<void> {
    if (saving) return;
    const title = form.title.trim();
    const url = form.url.trim();
    if (!title || !url) {
      formError = '名称与地址为必填项';
      return;
    }
    saving = true;
    formError = '';
    const payload: SiteInput = {
      title,
      url,
      description: form.description?.trim() ?? '',
      icon_url: form.icon_url?.trim() ?? '',
      category_id: form.category_id ?? null,
      sort_order: Number(form.sort_order ?? 0),
      is_pinned: Boolean(form.is_pinned),
      is_visible: Boolean(form.is_visible)
    };
    try {
      if (editing) await api.updateSite(editing.id, payload);
      else await api.createSite(payload);
      showForm = false;
      lastImportUrl = '';
      flash = editing ? `已更新站点「${title}」` : `已新增站点「${title}」`;
      onchanged?.();
      await load();
    } catch (err) {
      formError = err instanceof ApiError ? err.message : errorText(err, '保存失败');
    } finally {
      saving = false;
    }
  }

  /** 上传失败文案：后端已给出中文原因，这里只按错误码补充处置建议。 */
  function importFailureText(err: unknown): string {
    if (!(err instanceof ApiError)) return errorText(err, '上传建站失败');
    switch (err.code) {
      case 'invalid_archive':
        return `${err.message}（请确认包内有首页文件，且未包含可执行文件或敏感配置）`;
      case 'upload_too_large':
        return `${err.message}（上限可在设置的「托管」分组调整）`;
      case 'unsupported_format':
        return '只支持上传 .zip 压缩包';
      case 'empty_file':
        return '所选压缩包是空文件，请重新选择';
      default:
        return err.message || '上传建站失败';
    }
  }

  function openImport(): void {
    importFile = null;
    importTitle = '';
    importDescription = '';
    importCategoryId = categories[0]?.id ?? null;
    importVisible = true;
    importPercent = 0;
    importError = '';
    importOpen = true;
  }

  function closeImport(): void {
    if (importing) return;
    importOpen = false;
  }

  function pickImportFile(event: Event): void {
    const input = event.currentTarget as HTMLInputElement;
    const file = input.files?.[0] ?? null;
    importError = '';
    importPercent = 0;
    if (!file) {
      importFile = null;
      return;
    }
    if (!file.name.toLowerCase().endsWith('.zip')) {
      importFile = null;
      input.value = '';
      importError = '只支持选择 .zip 压缩包';
      return;
    }
    if (file.size === 0) {
      importFile = null;
      input.value = '';
      importError = '所选压缩包是空文件，请重新选择';
      return;
    }
    if (uploadLimit > 0 && file.size > uploadLimit) {
      importFile = null;
      input.value = '';
      importError = `压缩包 ${fmtBytes(file.size)} 超过当前上限 ${fmtBytes(uploadLimit)}，可在设置的「托管」分组调高上限`;
      return;
    }
    importFile = file;
  }

  /** 复制站点访问地址，便于直接贴到导航或聊天里。 */
  async function copyLink(url: string): Promise<void> {
    try {
      await navigator.clipboard.writeText(url);
      flash = '站点链接已复制到剪贴板';
    } catch {
      flash = '剪贴板不可用，请手动复制链接';
    }
  }

  function cancelImport(): void {
    importAbort?.abort();
  }

  async function submitImport(): Promise<void> {
    if (importing) return;
    const file = importFile;
    if (!file) {
      importError = '请选择要上传的 zip 压缩包';
      return;
    }
    importError = '';
    importPercent = 0;
    importing = true;
    const controller = new AbortController();
    importAbort = controller;
    try {
      const result = await api.importSiteZip(
        file,
        {
          title: importTitle,
          description: importDescription,
          isVisible: importVisible
        },
        {
          onProgress: (percent) => {
            importPercent = percent;
          },
          signal: controller.signal
        }
      );

      let categoryWarning = '';
      if (importCategoryId !== null) {
        try {
          await api.assignSiteCategory(result.site, importCategoryId);
        } catch (err) {
          categoryWarning = `（分类未写入：${errorText(err, '更新分类失败')}）`;
        }
      }

      importPercent = 100;
      importOpen = false;
      lastImportUrl = result.site.url;
      const skipped = result.import.skipped_count;
      const sourceLabel = IMPORT_NAME_SOURCES[result.import.name_source ?? ''] ?? '';
      const importWarnings = result.import.warnings ?? [];
      flash =
        `已导入站点「${result.site.title}」${sourceLabel ? `（名称取自${sourceLabel}）` : ''}，${result.import.files} 个文件、` +
        fmtBytes(result.import.bytes) +
        (skipped > 0 ? `，跳过 ${skipped} 个不支持的文件` : '') +
        `，访问地址 ${result.site.url}` +
        (result.paths?.site_dir ? `，已写入 ${result.paths.site_dir}` : '') +
        categoryWarning +
        (importWarnings.length > 0 ? `。注意：${importWarnings.join('；')}` : '');
      onchanged?.();
      await load();
      await loadCategories();
    } catch (err) {
      importPercent = 0;
      importError =
        err instanceof ApiError && err.code === 'aborted' ? '已取消上传' : importFailureText(err);
    } finally {
      importing = false;
      importAbort = null;
    }
  }

  async function toggleVisible(site: Site): Promise<void> {
    try {
      await api.setSiteVisibility(site.id, !site.is_visible);
      items = items.map((item) =>
        item.id === site.id ? { ...item, is_visible: !item.is_visible } : item
      );
      flash = `站点「${site.title}」已${site.is_visible ? '隐藏' : '显示'}`;
      onchanged?.();
    } catch (err) {
      error = errorText(err, '切换可见性失败');
    }
  }

  async function confirmDelete(): Promise<void> {
    const target = pendingDelete;
    if (!target) return;
    pendingDelete = null;
    try {
      await api.deleteSite(target.id);
      flash = `已删除站点「${target.title}」`;
      onchanged?.();
      await load();
    } catch (err) {
      error = errorText(err, '删除站点失败');
    }
  }

  function changePage(next: number): void {
    if (next < 1 || next > totalPages || next === page) return;
    page = next;
    void load();
  }

  let searchTimer: ReturnType<typeof setTimeout> | undefined;

  function onSearchInput(): void {
    if (searchTimer) clearTimeout(searchTimer);
    searchTimer = setTimeout(() => {
      page = 1;
      void load();
    }, 260);
  }

  onMount(() => {
    void loadCategories();
    void load();
    void loadUploadLimit();
    return () => {
      if (searchTimer) clearTimeout(searchTimer);
    };
  });
</script>

<section class="ad-view">
  <h2 class="ad-sr-only">站点列表</h2>
  <div class="ad-toolbar">
    <input
      class="ad-input ad-input--search"
      type="search"
      placeholder="搜索站点名称或地址"
      bind:value={keyword}
      oninput={onSearchInput}
    />
    <select class="ad-select" style="width:auto" bind:value={categoryFilter} onchange={() => { page = 1; void load(); }}>
      <option value="all">全部分类</option>
      {#each categories as category (category.id)}
        <option value={String(category.id)}>{category.name}（{category.site_count}）</option>
      {/each}
    </select>
    <select class="ad-select" style="width:auto" bind:value={visibilityFilter} onchange={() => { page = 1; void load(); }}>
      <option value="all">全部可见性</option>
      <option value="visible">仅显示</option>
      <option value="hidden">仅隐藏</option>
    </select>
    <span class="ad-toolbar__spacer"></span>
    <span class="ad-card__hint">共 {total} 个站点</span>
    <button class="ad-btn" type="button" onclick={openImport}>上传 zip 建站</button>
    <button class="ad-btn ad-btn--primary" type="button" onclick={openCreate}>新增站点</button>
  </div>

  {#if flash}
    <div class="ad-flash ad-flash--ok" role="status">
      <span>{flash}</span>
      {#if lastImportUrl}
        <span style="display:inline-flex;gap:8px;margin-left:8px">
          <a class="ad-btn ad-btn--ghost ad-btn--sm" href={lastImportUrl} target="_blank" rel="noreferrer">打开站点</a>
          <button
            class="ad-btn ad-btn--ghost ad-btn--sm"
            type="button"
            onclick={() => void copyLink(lastImportUrl)}
          >复制链接</button>
        </span>
      {/if}
    </div>
  {/if}
  {#if error}
    <div class="ad-flash ad-flash--err" role="alert">{error}</div>
  {/if}

  <div class="ad-card ad-card--flush">
    {#if loading}
      <div class="ad-empty">正在加载站点…</div>
    {:else if items.length === 0}
      <div class="ad-empty">
        <div class="ad-empty__title">没有符合条件的站点</div>
        <div>调整筛选条件，或点击「新增站点」添加第一条记录。</div>
      </div>
    {:else}
      <div class="ad-table-wrap">
        <table class="ad-table">
          <thead>
            <tr>
              <th>站点</th>
              <th>性质</th>
              <th>运行</th>
              <th>支持</th>
              <th>分类</th>
              <th>排序</th>
              <th>点击</th>
              <th>可见</th>
              <th>更新时间</th>
              <th style="text-align:right">操作</th>
            </tr>
          </thead>
          <tbody>
            {#each items as site (site.id)}
              <tr>
                <td>
                  <div class="ad-cell-title">{site.title}</div>
                  <div class="ad-cell-sub">{site.url}</div>
                </td>
                <td>
                  <div class="ad-cell-title">{site.site_info?.kind_label ?? '—'}</div>
                  {#if kindSub(site.site_info)}
                    <div class="ad-cell-sub">{kindSub(site.site_info)}</div>
                  {/if}
                </td>
                <td>{site.site_info?.runtime_label ?? '—'}</td>
                <td>
                  {#if site.site_info}
                    <span
                      class="ad-badge ad-badge--{supportTone(site.site_info)}"
                      title={site.site_info.detail || site.site_info.support_label}
                    >
                      {site.site_info.support_label}
                    </span>
                    {#if site.site_info.detail}
                      <div class="ad-cell-sub ad-cell-sub--clamp">{site.site_info.detail}</div>
                    {/if}
                  {:else}
                    —
                  {/if}
                </td>
                <td>{categoryName(site.category_id)}</td>
                <td class="ad-table__num">{site.sort_order}</td>
                <td class="ad-table__num">{site.click_count}</td>
                <td>
                  <button
                    class="ad-switch"
                    type="button"
                    role="switch"
                    aria-checked={site.is_visible}
                    aria-label={`切换 ${site.title} 的可见性`}
                    onclick={() => void toggleVisible(site)}
                  ></button>
                </td>
                <td class="ad-table__num">{fmtTime(site.updated_at)}</td>
                <td>
                  <div class="ad-table__actions">
                    <button class="ad-btn ad-btn--sm" type="button" onclick={() => openEdit(site)}>编辑</button>
                    <button class="ad-btn ad-btn--sm ad-btn--danger" type="button" onclick={() => (pendingDelete = site)}>
                      删除
                    </button>
                  </div>
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
      <div class="ad-pager">
        <span>第 {page} / {totalPages} 页</span>
        <select class="ad-select" style="width:auto" bind:value={perPage} onchange={() => { page = 1; void load(); }}>
          <option value={10}>10 条/页</option>
          <option value={20}>20 条/页</option>
          <option value={50}>50 条/页</option>
        </select>
        <button class="ad-btn ad-btn--sm" type="button" onclick={() => changePage(page - 1)} disabled={page <= 1}>
          上一页
        </button>
        <button class="ad-btn ad-btn--sm" type="button" onclick={() => changePage(page + 1)} disabled={page >= totalPages}>
          下一页
        </button>
      </div>
    {/if}
  </div>
</section>

{#if showForm}
  <div class="ad-scrim" role="presentation" onclick={() => (showForm = false)}></div>
  <form
    class="ad-dialog"
    onsubmit={(event) => {
      event.preventDefault();
      void submit();
    }}
  >
    <div class="ad-dialog__title">{editing ? '编辑站点' : '新增站点'}</div>
    {#if formError}
      <div class="ad-flash ad-flash--err" role="alert">{formError}</div>
    {/if}
    <div class="ad-form">
      <div class="ad-form__row">
        <label class="ad-form__label" for="site-title">站点名称</label>
        <input id="site-title" class="ad-input" bind:value={form.title} required />
      </div>
      <div class="ad-form__row">
        <label class="ad-form__label" for="site-url">站点地址</label>
        <input id="site-url" class="ad-input" bind:value={form.url} placeholder="https://" required />
      </div>
      <div class="ad-form__row ad-form__row--wide">
        <label class="ad-form__label" for="site-desc">描述</label>
        <input id="site-desc" class="ad-input" bind:value={form.description} />
      </div>
      <div class="ad-form__row">
        <label class="ad-form__label" for="site-cat">所属分类</label>
        <select id="site-cat" class="ad-select" bind:value={form.category_id}>
          <option value={null}>未分类</option>
          {#each categories as category (category.id)}
            <option value={category.id}>{category.name}</option>
          {/each}
        </select>
      </div>
      <div class="ad-form__row">
        <label class="ad-form__label" for="site-sort">排序值（越小越靠前）</label>
        <input id="site-sort" class="ad-input" type="number" bind:value={form.sort_order} />
      </div>
      <div class="ad-form__row">
        <label class="ad-form__label" for="site-icon">图标（可选）</label>
        <IconPicker
          inputId="site-icon"
          value={form.icon_url ?? ''}
          onchange={(next) => (form.icon_url = next)}
        />
      </div>
      <div class="ad-form__row">
        <span class="ad-form__label">置顶</span>
        <button
          class="ad-switch"
          type="button"
          role="switch"
          aria-checked={form.is_pinned}
          aria-label="切换置顶"
          onclick={() => (form.is_pinned = !form.is_pinned)}
        ></button>
      </div>
      <div class="ad-form__row">
        <span class="ad-form__label">在门户显示</span>
        <button
          class="ad-switch"
          type="button"
          role="switch"
          aria-checked={form.is_visible}
          aria-label="切换显示"
          onclick={() => (form.is_visible = !form.is_visible)}
        ></button>
      </div>
    </div>
    {#if editing}
      <div class="ad-tech">
        <div class="ad-tech__head">
          <span class="ad-form__label">技术信息</span>
          <button
            class="ad-btn ad-btn--ghost ad-btn--sm"
            type="button"
            disabled={techBusy}
            onclick={() => editing && loadTech(editing.id, true)}
          >
            {techBusy ? '探测中…' : '重新探测'}
          </button>
        </div>
        {#if techGroups(editing).length}
          <div class="ad-tech__groups">
            {#each techGroups(editing) as group}
              <div class="ad-tech__group">
                <span class="ad-tech__label">{group.label}</span>
                <span class="ad-tech__tags">
                  {#each group.items as tag}
                    <span class="ad-tech__tag" title={tag.evidence}>{tag.label}</span>
                  {/each}
                </span>
              </div>
            {/each}
          </div>
          <p class="ad-tech__hint">依据后端对托管目录的扫描结果得出，鼠标悬停标签可看判定依据。</p>
        {:else}
          <p class="ad-tech__hint">
            未探测到技术信息。只有托管在本服务上的 zip 站点有本地文件可分析，外链站点不会有结果。
          </p>
        {/if}
      </div>
    {/if}
    <div class="ad-dialog__foot">
      <button class="ad-btn" type="button" onclick={() => (showForm = false)}>取消</button>
      <button class="ad-btn ad-btn--primary" type="submit" disabled={saving}>{saving ? '保存中…' : '保存'}</button>
    </div>
  </form>
{/if}

{#if importOpen}
  <div class="ad-scrim" role="presentation" onclick={closeImport}></div>
  <form
    class="ad-dialog"
    onsubmit={(event) => {
      event.preventDefault();
      if (importMode === 'path') {
        void submitImportPath();
      } else {
        void submitImport();
      }
    }}
  >
    <div class="ad-dialog__title">导入站点</div>
    {#if importError}
      <div class="ad-flash ad-flash--err" role="alert">{importError}</div>
    {/if}
    <div class="ad-toolbar" style="gap:8px;margin-bottom:8px">
      <button
        class="ad-btn ad-btn--sm"
        class:ad-btn--primary={importMode === 'zip'}
        type="button"
        onclick={() => (importMode = 'zip')}
        disabled={importing || importPathBusy}
      >上传 zip 包</button>
      <button
        class="ad-btn ad-btn--sm"
        class:ad-btn--primary={importMode === 'path'}
        type="button"
        onclick={() => (importMode = 'path')}
        disabled={importing || importPathBusy}
      >服务器目录</button>
    </div>
    <div class="ad-form">
      {#if importMode === 'zip'}
        <div class="ad-form__row ad-form__row--wide">
          <label class="ad-form__label" for="import-file">
            压缩包（.zip，{uploadLimitText}）
          </label>
          <input
            id="import-file"
            class="ad-input"
            type="file"
            accept=".zip,application/zip,application/x-zip-compressed"
            onchange={pickImportFile}
            disabled={importing}
          />
          {#if importFile}
            <span class="ad-form__hint">
              已选择 {importFile.name}（{fmtBytes(importFile.size)}）
            </span>
          {:else}
            <span class="ad-form__hint">
              包内需含首页文件（默认 index.html），可执行文件与被引用的绝对路径会自动跳过或改写。
            </span>
          {/if}
        </div>
      {:else}
        <div class="ad-form__row ad-form__row--wide">
          <label class="ad-form__label" for="import-path">服务器目录绝对路径</label>
          <input
            id="import-path"
            class="ad-input"
            bind:value={importPathInput}
            placeholder={'例如 ${VOL}/1000/web/juqing 或 ${APPSHARE}/OneSite/sites/demo'}
            disabled={importPathBusy}
          />
          <span class="ad-form__hint">
            适用于已解压好的静态站与 H5 游戏，免上传直读服务器目录；目录内需含 index.html。
          </span>
        </div>
      {/if}
      <div class="ad-form__row">
        <label class="ad-form__label" for="import-title">站点名称（可选）</label>
        <input
          id="import-title"
          class="ad-input"
          bind:value={importTitle}
          placeholder="留空按压缩包名生成"
          disabled={importing || importPathBusy}
        />
      </div>
      <div class="ad-form__row ad-form__row--wide">
        <label class="ad-form__label" for="import-desc">描述（可选）</label>
        <input id="import-desc" class="ad-input" bind:value={importDescription} disabled={importing || importPathBusy} />
      </div>
      <div class="ad-form__row">
        <label class="ad-form__label" for="import-cat">所属分类</label>
        <select id="import-cat" class="ad-select" bind:value={importCategoryId} disabled={importing || importPathBusy}>
          <option value={null}>未分类</option>
          {#each categories as category (category.id)}
            <option value={category.id}>{category.name}</option>
          {/each}
        </select>
      </div>
      <div class="ad-form__row">
        <span class="ad-form__label">在门户显示</span>
        <button
          class="ad-switch"
          type="button"
          role="switch"
          aria-checked={importVisible}
          aria-label="切换导入站点在门户的显示"
          onclick={() => (importVisible = !importVisible)}
          disabled={importing || importPathBusy}
        ></button>
      </div>
      {#if importing}
        <div class="ad-form__row ad-form__row--wide">
          <div
            class="ad-progress"
            role="progressbar"
            aria-label="上传进度"
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={importPercent}
          >
            <div class="ad-progress__bar" style={`width: ${importPercent}%`}></div>
          </div>
          <span class="ad-form__hint">
            {importPercent >= 100 ? '上传完成，正在解压并写入站点…' : `正在上传 ${importPercent}%`}
          </span>
        </div>
      {/if}
    </div>
    <div class="ad-dialog__foot">
      {#if importing}
        <button class="ad-btn" type="button" onclick={cancelImport}>取消上传</button>
      {:else}
        <button class="ad-btn" type="button" onclick={closeImport}>取消</button>
        {#if importMode === 'zip'}
          <button class="ad-btn ad-btn--primary" type="submit" disabled={!importFile}>开始导入</button>
        {:else}
          <button
            class="ad-btn ad-btn--primary"
            type="button"
            onclick={() => void submitImportPath()}
            disabled={importPathBusy || !importPathInput.trim()}
          >{importPathBusy ? '正在复制…' : '开始导入'}</button>
        {/if}
      {/if}
    </div>
  </form>
{/if}

{#if pendingDelete}
  <div class="ad-scrim" role="presentation" onclick={() => (pendingDelete = null)}></div>
  <div class="ad-dialog" role="dialog" aria-modal="true">
    <div class="ad-dialog__title">删除站点</div>
    <p class="ad-card__hint">
      即将删除「{pendingDelete.title}」，该操作会移除站点记录与其点击统计，且无法撤销。
    </p>
    <div class="ad-dialog__foot">
      <button class="ad-btn" type="button" onclick={() => (pendingDelete = null)}>取消</button>
      <button class="ad-btn ad-btn--danger" type="button" onclick={() => void confirmDelete()}>确认删除</button>
    </div>
  </div>
{/if}
