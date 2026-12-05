<script lang="ts">
  /** 站点管理：检索、分类筛选、可见性切换、打包导入、覆盖更新。 */
  import { onMount } from 'svelte';
  import { api, ApiError, type SiteInput } from '$lib/api';
  import type { Category, Site, SiteInfo, StorageTree, StorageEntry } from '$lib/types';
  import { techGroups } from '$lib/tech';
  import { errorText, fmtBytes, fmtTime } from '$lib/format';
  import IconPicker from '$lib/components/IconPicker.svelte';
  import Icon from '$lib/components/Icon.svelte';
  import { absoluteUrl, sitePath } from '$lib/siteLink';
  import type { AdminTab } from './tabs';

  interface Props {
    onchanged?: () => void;
    onnavigate?: (tab: AdminTab) => void;
  }

  /** 站点名称识别来源的展示文案，与服务端 `naming::NameSource` 的取值一一对应。 */
  const IMPORT_NAME_SOURCES: Record<string, string> = {
    filename: '上传文件名',
    title: '网页标题',
    manifest: '应用清单',
    readme: 'README',
    package: 'package.json'
  };

  let { onchanged, onnavigate }: Props = $props();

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
  /** 正在重识别元信息的站点 id；null 表示空闲。 */
  let recognizingId = $state<number | null>(null);

  /* ------------------------------ 网址自动识别 ------------------------------ */
  /** 按网址回填名称 / 描述 / 图标的进行状态与提示。 */
  let probing = $state(false);
  let probeNote = $state('');
  /** 输入停顿后再识别，避免边打字边发请求。 */
  let probeTimer: ReturnType<typeof setTimeout> | null = null;
  /** 记录自动填进去的值，用户改过就不再覆盖。 */
  let autoTitle = '';
  let autoDescription = '';
  let autoIcon = '';

  /* ------------------------------ 上传 zip 建站 ------------------------------ */
  let importOpen = $state(false);
  let importFile = $state<File | null>(null);
  /** 原生文件输入保持隐藏，由「选择本地 zip」按钮触发，与服务器目录选择的按钮风格一致。 */
  let importFileEl = $state<HTMLInputElement | null>(null);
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
  /** zip 上传 / 服务器目录（含服务器上的 zip）。 */
  let importMode = $state<'zip' | 'path'>('zip');
  /** 最近一次建站生成的访问地址，供一键复制与打开。 */
  let lastImportUrl = $state('');

  /* ---------------------- 覆盖现有站点 / 全量站点下拉 ---------------------- */
  /** 选中的覆盖目标；null 表示不覆盖，按原行为新建站点。 */
  let importTargetSiteId = $state<number | null>(null);
  /** 「覆盖现有站点」下拉的候选：打开导入弹窗时拉一次全量站点。 */
  let allSites = $state<Site[]>([]);

  /* ---------------------- 服务器目录浏览 / zip 选择 ---------------------- */
  /** 当前导入路径是否来自浏览面板选中的 .zip（决定提示文案，服务端按扩展名自动分流）。 */
  let importPathIsZip = $state(false);
  let browserOpen = $state(false);
  let browserTree = $state<StorageTree | null>(null);
  /** 当前浏览的根目录 key：data / appshare / appshare_root / authorized{n}。 */
  let browserRoot = $state('data');
  let browserLoading = $state(false);
  let browserError = $state('');

  const uploadLimitText = $derived(uploadLimit > 0 ? `最大 ${fmtBytes(uploadLimit)}` : '不限大小');

  /* ------------------------- 信息架构派生指标 ------------------------- */
  /** 状态条 4 项指标全部从已加载的站点数据派生，随筛选/分页联动。 */
  const statusStats = $derived.by(() => {
    const list = items;
    return {
      total: list.length,
      visible: list.filter((site) => site.is_visible).length,
      pinned: list.filter((site) => site.is_pinned).length,
      risk: list.filter(
        (site) =>
          site.site_info?.support === 'partial' || site.site_info?.support === 'unsupported'
      ).length
    };
  });

  /** 「不支持/部分支持」圆点：无风险绿、仅部分支持黄、含不支持红。 */
  const riskTone = $derived.by(() => {
    if (statusStats.risk === 0) return 'ok';
    return items.some((site) => site.site_info?.support === 'unsupported') ? 'err' : 'warn';
  });

  /** 站点列表 section 的当前筛选说明。 */
  const filterHint = $derived.by(() => {
    const parts: string[] = [];
    if (keyword.trim()) parts.push(`关键词「${keyword.trim()}」`);
    if (categoryFilter !== 'all') parts.push(`分类「${categoryName(Number(categoryFilter))}」`);
    if (visibilityFilter === 'visible') parts.push('仅显示');
    else if (visibilityFilter === 'hidden') parts.push('仅隐藏');
    return parts.length
      ? `当前筛选：${parts.join(' · ')}`
      : '当前展示全部站点，可按名称、分类与可见性筛选';
  });

  /** 覆盖目标下拉：优先用全量站点，拉取失败时回退到当前页数据。 */
  const targetSites = $derived(allSites.length > 0 ? allSites : items);

  /** 浏览面板只展示目录与 .zip 文件，其它文件隐藏。 */
  const browserEntries = $derived(
    (browserTree?.entries ?? []).filter(
      (entry) => entry.kind === 'dir' || entry.name.toLowerCase().endsWith('.zip')
    )
  );

  async function loadUploadLimit(): Promise<void> {
    try {
      const payload = await api.getSettings();
      const raw = Number.parseInt((payload.flat['hosting.max_upload_mb'] ?? '').toString(), 10);
      uploadLimit = Number.isFinite(raw) && raw > 0 ? raw * 1024 * 1024 : 0;
    } catch {
      uploadLimit = 0;
    }
  }

  /**
   * 统一的导入表单字段。用「函数返回值」而非内联对象字面量传参，避免多余属性
   * （categoryId）在 SiteImportInput 未声明时触发 TS 的多余属性检查；子代理实现的
   * targetSiteId 会随对象一起透传给四个导入接口。
   */
  function importInput() {
    return {
      title: importTitle,
      description: importDescription,
      isVisible: importVisible,
      ...(importCategoryId !== null ? { categoryId: importCategoryId } : {}),
      ...(importTargetSiteId !== null ? { targetSiteId: importTargetSiteId } : {})
    };
  }

  /** 覆盖下拉的候选站点，与分页/筛选无关，打开导入弹窗时拉取一次。 */
  async function loadAllSites(): Promise<void> {
    try {
      const result = await api.listSites({ page: 1, per_page: 1000 });
      allSites = result.items;
    } catch {
      allSites = [];
    }
  }

  /**
   * 服务器路径导入：目录直接复制，zip 由服务端解压；服务端按扩展名自动分流，
   * 前端只负责给出对应提示。
   */
  async function submitImportPath(): Promise<void> {
    if (importPathBusy) return;
    const path = importPathInput.trim();
    if (!path) {
      importError = '请填写服务器上的站点目录路径，或点「浏览服务器」选择目录 / zip';
      return;
    }
    importError = '';
    importPathBusy = true;
    const viaZip = importPathIsZip;
    try {
      const result = await api.importSitePath(path, importInput());

      let categoryWarning = '';
      if (importCategoryId !== null) {
        try {
          await api.assignSiteCategory(result.site, importCategoryId);
        } catch (err) {
          categoryWarning = `（分类未写入：${errorText(err, '更新分类失败')}）`;
        }
      }

      importOpen = false;
      importPathInput = '';
      importPathIsZip = false;
      lastImportUrl = sitePath(result.site);
      const bytes = result.bytes ?? result.import?.bytes ?? 0;
      const label = viaZip ? '已从服务器 zip 建站' : '已从目录建站';
      flash =
        `${label}「${result.site.title}」，复制 ${fmtBytes(bytes)}，访问地址 ${sitePath(result.site)}` +
        categoryWarning;
      onchanged?.();
      await load();
      await loadCategories();
    } catch (err) {
      importError =
        err instanceof ApiError ? err.message : errorText(err, viaZip ? 'zip 导入失败' : '目录导入失败');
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
    cancelProbeTimer();
    probing = false;
    probeNote = '';
    autoTitle = '';
    autoDescription = '';
    autoIcon = '';
    showForm = true;
  }

  function openEdit(site: Site): void {
    editing = site;
    formError = '';
    form = {
      title: site.title,
      url: sitePath(site),
      description: site.description ?? '',
      icon_url: site.icon_url ?? '',
      category_id: site.category_id,
      sort_order: site.sort_order,
      is_pinned: site.is_pinned,
      is_visible: site.is_visible
    };
    cancelProbeTimer();
    probing = false;
    probeNote = '';
    autoTitle = '';
    autoDescription = '';
    autoIcon = '';
    showForm = true;
    // 列表数据里已带缓存的技术标签，这里再拉一次详情，目录有变化时后端会自动重扫。
    void loadTech(site.id, false);
  }

  /** 网址输入后延迟触发识别。 */
  function onUrlInput(): void {
    if (editing) return;
    if (probeTimer) clearTimeout(probeTimer);
    probeNote = '';
    probeTimer = setTimeout(() => {
      probeTimer = null;
      void detectFromUrl();
    }, 700);
  }

  /** 立即识别网址：只填空位，不覆盖用户已手填的内容。 */
  async function detectFromUrl(): Promise<void> {
    if (editing) return;
    const url = form.url.trim();
    if (!/^https?:\/\//i.test(url)) {
      probeNote = '';
      return;
    }
    probing = true;
    probeNote = '';
    try {
      const preview = await api.probeSiteUrl(url);
      const filled: string[] = [];
      const title = preview.title.trim();
      if (title && (!form.title.trim() || form.title === autoTitle)) {
        form.title = title;
        autoTitle = title;
        filled.push('名称');
      }
      const description = preview.description.trim();
      const currentDescription = form.description ?? '';
      if (
        description &&
        (!currentDescription.trim() || currentDescription === autoDescription)
      ) {
        form.description = description;
        autoDescription = description;
        filled.push('描述');
      }
      const icon = preview.icon_url.trim();
      if (icon && (!form.icon_url || form.icon_url === autoIcon)) {
        form.icon_url = icon;
        autoIcon = icon;
        filled.push('图标');
      }
      probeNote = filled.length
        ? `已自动填入${filled.join(' / ')}，可继续调整。`
        : '没有从该网址读到新的信息，请手动填写。';
    } catch (err) {
      probeNote =
        err instanceof ApiError ? err.message : errorText(err, '识别网址失败，请手动填写。');
    } finally {
      probing = false;
    }
  }

  /** 停掉待触发的识别（关闭弹窗时调用）。 */
  function cancelProbeTimer(): void {
    if (probeTimer) {
      clearTimeout(probeTimer);
      probeTimer = null;
    }
  }

  /** 关闭新增/编辑弹窗：保存中不允许关闭，避免请求与界面状态错位。 */
  function closeForm(): void {
    if (saving) return;
    cancelProbeTimer();
    probing = false;
    showForm = false;
  }

  /** Esc 关闭当前最上层弹窗：目录浏览 > 新增/编辑 > 导入 > 删除确认。
   *  各关闭函数自带进行中保护（保存中、导入中不允许关闭），图标选择器等子控件自行处理内部弹层。 */
  function onFormKeydown(event: KeyboardEvent): void {
    if (event.key !== 'Escape') return;
    if (browserOpen) {
      event.preventDefault();
      closeBrowser();
      return;
    }
    if (showForm) {
      event.preventDefault();
      closeForm();
      return;
    }
    if (importOpen) {
      event.preventDefault();
      closeImport();
      return;
    }
    if (pendingDelete) {
      event.preventDefault();
      pendingDelete = null;
    }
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
    // 托管站点的地址由 slug 决定，编辑时永远按站内路径提交，避免手改破坏链接。
    const url = editing?.slug ? `/s/${editing.slug}/` : form.url.trim();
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
        return `${err.message}（可在「设置 → 站点托管 → zip 上传上限（MB）」调高）`;
      case 'unsupported_format':
        return '只支持上传 .zip 压缩包';
      case 'empty_file':
        return '所选压缩包是空文件，请重新选择';
      default:
        return err.message || '上传建站失败';
    }
  }

  /** 切换覆盖目标时同步分类默认值：覆盖默认沿用目标分类，新建默认落到首个分类。 */
  function syncCategoryWithTarget(): void {
    importCategoryId = importTargetSiteId === null ? (categories[0]?.id ?? null) : null;
  }

  function openImport(): void {
    importFile = null;
    importTitle = '';
    importDescription = '';
    importCategoryId = categories[0]?.id ?? null;
    importVisible = true;
    importPercent = 0;
    importError = '';
    importTargetSiteId = null;
    importPathIsZip = false;
    importOpen = true;
    void loadAllSites();
    void loadUploadLimit();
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
      importError = `压缩包 ${fmtBytes(file.size)} 超过当前上限 ${fmtBytes(uploadLimit)}，可在「设置 → 站点托管 → zip 上传上限（MB）」调高`;
      return;
    }
    importFile = file;
  }

  /** 复制站点访问地址：托管站点自动补全当前 origin，便于直接贴到导航或聊天里。 */
  async function copyLink(url: string): Promise<void> {
    try {
      await navigator.clipboard.writeText(absoluteUrl(url));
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
        importInput(),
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
      lastImportUrl = sitePath(result.site);
      const skipped = result.import.skipped_count;
      const sourceLabel = IMPORT_NAME_SOURCES[result.import.name_source ?? ''] ?? '';
      const importWarnings = result.import.warnings ?? [];
      flash =
        `已导入站点「${result.site.title}」${sourceLabel ? `（名称取自${sourceLabel}）` : ''}，${result.import.files} 个文件、` +
        fmtBytes(result.import.bytes) +
        (skipped > 0 ? `，跳过 ${skipped} 个不支持的文件` : '') +
        `，访问地址 ${sitePath(result.site)}` +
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

  /* ------------------------- 服务器目录浏览面板 ------------------------- */
  /** 把绝对路径拆成可点击的面包屑层级，兼容 POSIX 与 Windows 分隔符。 */
  function buildCrumbs(path: string): { label: string; path: string }[] {
    if (!path) return [];
    const sep = path.includes('\\') ? '\\' : '/';
    const drive = /^[A-Za-z]:/.exec(path)?.[0] ?? '';
    const rest = drive ? path.slice(drive.length) : path;
    const parts = rest.split(/[\\/]+/).filter(Boolean);
    let acc = drive ? drive + sep : path.startsWith('/') ? '/' : '';
    const crumbs: { label: string; path: string }[] = [];
    for (const part of parts) {
      acc = acc === '' || acc.endsWith(sep) ? acc + part : acc + sep + part;
      crumbs.push({ label: part, path: acc });
    }
    return crumbs;
  }

  async function loadBrowser(path: string, root?: string): Promise<StorageTree | null> {
    if (root !== undefined) browserRoot = root;
    browserLoading = true;
    browserError = '';
    try {
      browserTree = await api.storageTree(path, browserRoot);
      return browserTree;
    } catch (err) {
      browserError =
        err instanceof ApiError ? err.message : errorText(err, '服务器目录读取失败');
      return null;
    } finally {
      browserLoading = false;
    }
  }

  /** 切换浏览的根目录：站点目录、应用共享目录、飞牛「授权目录」。 */
  function switchBrowserRoot(rootKey: string): void {
    void loadBrowser('', rootKey);
  }

  function openBrowser(): void {
    browserOpen = true;
    browserTree = null;
    browserRoot = 'data';
    browserError = '';
    void (async () => {
      const tree = await loadBrowser('');
      // 站点目录尚未初始化时自动落到第一个可用根（例如飞牛授权目录），
      // 否则用户会停在「根目录不可用」上看不到任何入口。
      if (tree?.missing) {
        const fallback = tree.roots?.find((root) => root.key !== tree.root_key && root.exists);
        if (fallback) await loadBrowser('', fallback.key);
      }
    })();
  }

  function closeBrowser(): void {
    browserOpen = false;
    browserError = '';
  }

  /** 选中 zip：回填绝对路径到导入框，并标记为「服务器 zip 导入」。 */
  function selectBrowserZip(entry: StorageEntry): void {
    importPathInput = entry.abs_path ?? entry.path;
    importPathIsZip = true;
    importError = '';
    browserOpen = false;
  }

  /** 选中目录：按服务器目录导入回填路径。 */
  function selectBrowserDir(entry: StorageEntry): void {
    importPathInput = entry.abs_path ?? entry.path;
    importPathIsZip = false;
    importError = '';
    browserOpen = false;
  }

  /** 放弃已选 zip，回到「直接填目录」导入。 */
  /** 清除已选本地 zip，并重置文件输入，避免同名文件无法再次触发 change。 */
  function clearImportFile(): void {
    importFile = null;
    importError = '';
    if (importFileEl) importFileEl.value = '';
  }

  function clearServerZip(): void {
    importPathInput = '';
    importPathIsZip = false;
    importError = '';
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
      const result = await api.deleteSite(target.id);
      // 后端会顺手清掉站点目录与归档 zip，把真实清理结果如实回显，避免“以为文件还在/已经不在了”。
      const removed: string[] = [];
      if (result?.files?.site_dir_removed) removed.push('站点文件');
      if (result?.files?.zip_removed) removed.push('归档 zip');
      onchanged?.();
      // 先刷新再落提示：load() 会清空 error，顺序反了提示就没了。
      await load();
      flash = removed.length
        ? `已删除站点「${target.title}」及${removed.join('、')}`
        : `已删除站点「${target.title}」（无本地文件需清理）`;
      if (result?.files?.errors?.length) {
        error = `部分文件未能删除：${result.files.errors.join('；')}`;
      }
    } catch (err) {
      error = errorText(err, '删除站点失败');
    }
  }

  function changePage(next: number): void {
    if (next < 1 || next > totalPages || next === page) return;
    page = next;
    void load();
  }

  /** 重新识别单个站点的标题/简介/分类：不覆盖已设置的分类，只补空缺。 */
  async function recognizeSite(site: Site): Promise<void> {
    if (recognizingId !== null) return;
    recognizingId = site.id;
    flash = '';
    error = '';
    try {
      const result = await api.recognizeSite(site.id, false);
      const suggestion = result.suggestion;
      const labels: Record<string, string> = { title: '标题', description: '简介', category: '分类' };
      const changed = result.applied.map((key) => labels[key] ?? key);
      const tail = suggestion.category_name
        ? `建议分类「${suggestion.category_name}」`
        : '未匹配到分类';
      items = items.map((item) => (item.id === site.id ? result.site : item));
      flash = changed.length
        ? `已重新识别「${site.title}」：更新${changed.join('、')}`
        : `「${site.title}」信息已是最新，${tail}`;
      onchanged?.();
    } catch (err) {
      error = errorText(err, '重新识别站点信息失败');
    } finally {
      recognizingId = null;
    }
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

<!-- 新增/编辑弹窗的 Esc 关闭：仅在弹窗打开时生效，由 onFormKeydown 内部判定 -->
<svelte:window onkeydown={onFormKeydown} />

<section class="ad-view">
  <header class="ad-pagehead">
    <div class="ad-pagehead__eyebrow">内容 / 站点</div>
    <h1 class="ad-pagehead__title">站点管理</h1>
    <p class="ad-pagehead__desc">
      统一托管静态站点、H5 应用与各类 Web 建站资源包，支持检索、分类、可见性、覆盖更新与服务器目录导入。
    </p>
    <div class="ad-pagehead__actions">
      <button class="ad-btn" type="button" onclick={openImport}>导入站点</button>
      <button class="ad-btn ad-btn--primary" type="button" onclick={openCreate}>新增站点</button>
    </div>
  </header>

  <div class="ad-statusbar">
    <div class="ad-statusbar__item">
      <span class="ad-statusbar__dot ad-statusbar__dot--ok"></span>
      <span>站点总数 <strong>{statusStats.total}</strong></span>
    </div>
    <div class="ad-statusbar__item">
      <span class="ad-statusbar__dot ad-statusbar__dot--ok"></span>
      <span>门户可见 <strong>{statusStats.visible}</strong></span>
    </div>
    <div class="ad-statusbar__item">
      <span class="ad-statusbar__dot ad-statusbar__dot--ok"></span>
      <span>已置顶 <strong>{statusStats.pinned}</strong></span>
    </div>
    <div class="ad-statusbar__item">
      <span class="ad-statusbar__dot ad-statusbar__dot--{riskTone}"></span>
      <span>不支持/部分支持 <strong>{statusStats.risk}</strong></span>
    </div>
  </div>

  <section class="ad-section">
    <div class="ad-section__head">
      <div>
        <h2 class="ad-section__title">站点列表</h2>
        <p class="ad-section__hint">{filterHint}</p>
      </div>
      <span class="ad-card__hint">共 {total} 个站点</span>
    </div>
    <div class="ad-section__body">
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
            <table class="ad-table ad-table--sites">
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
                      <div class="ad-cell-sub" title={sitePath(site)}>{sitePath(site)}</div>
                    </td>
                    <td>
                      <div class="ad-cell-title">{site.site_info?.kind_label ?? '—'}</div>
                      {#if kindSub(site.site_info)}
                        <div class="ad-cell-sub" title={kindSub(site.site_info)}>{kindSub(site.site_info)}</div>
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
                          <div class="ad-cell-sub" title={site.site_info.detail}>{site.site_info.detail}</div>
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
                        <button
                          class="ad-btn ad-btn--sm"
                          type="button"
                          title="按托管目录里的 title / README / package.json 重新识别本行站点的标题、简介与分类（不覆盖已有分类）"
                          disabled={recognizingId === site.id}
                          onclick={() => void recognizeSite(site)}
                        >
                          {recognizingId === site.id ? '识别中…' : '重新识别'}
                        </button>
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
    </div>
  </section>
</section>

{#if showForm}
  <div class="ad-scrim" role="presentation" onclick={closeForm}></div>
  <!-- 角色放在外层：<form> 是交互元素，不能自己承担 dialog 语义 -->
  <div class="ad-dialog-host" role="dialog" aria-modal="true" aria-labelledby="site-form-title">
    <form
      class="ad-dialog"
      onsubmit={(event) => {
        event.preventDefault();
        void submit();
      }}
    >
    <div class="ad-dialog__head">
      <div class="ad-dialog__heading">
        <div class="ad-dialog__title" id="site-form-title">{editing ? '编辑站点' : '新增站点'}</div>
        <p class="ad-dialog__sub">
          {editing
            ? '修改站点信息后保存即可生效，地址与图标可随时调整。'
            : '填写站点名称与地址即可收录，其余项可稍后补充。'}
        </p>
      </div>
      <button
        class="ad-icon-btn"
        type="button"
        aria-label={editing ? '关闭编辑站点窗口' : '关闭新增站点窗口'}
        title="关闭（Esc）"
        onclick={closeForm}
        disabled={saving}
      >
        <Icon name="close" size={16} />
      </button>
    </div>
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
        <input
          id="site-url"
          class="ad-input"
          bind:value={form.url}
          oninput={onUrlInput}
          onblur={() => {
            cancelProbeTimer();
            if (form.url.trim() && !probing) void detectFromUrl();
          }}
          placeholder="https://"
          required
          disabled={Boolean(editing?.slug)}
        />
        {#if editing?.slug}
          <span class="ad-form__hint">
            托管站点地址固定为 {sitePath(editing)}，换域名或走反向代理后自动跟随，无需手改。
          </span>
        {:else}
          <span class="ad-form__hint">
            {#if probing}
              正在读取该网址的名称、描述与图标…
            {:else if probeNote}
              {probeNote}
            {:else}
              填写网址后自动读取网站名称、描述与图标，取不到的项手动填写即可。
            {/if}
          </span>
        {/if}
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
          siteId={editing?.id ?? null}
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
      <button class="ad-btn" type="button" onclick={closeForm} disabled={saving}>取消</button>
      <button class="ad-btn ad-btn--primary" type="submit" disabled={saving}>{saving ? '保存中…' : '保存'}</button>
    </div>
  </form>
  </div>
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
    <div class="ad-dialog__head">
      <div class="ad-dialog__heading">
        <div class="ad-dialog__title">导入站点</div>
        <p class="ad-dialog__sub">上传压缩包，或直接读取服务器上已解压的站点目录。</p>
      </div>
      <button
        class="ad-icon-btn"
        type="button"
        aria-label="关闭导入弹窗"
        onclick={closeImport}
        disabled={importing}
      >
        <Icon name="close" size={16} />
      </button>
    </div>
    <div class="ad-segment" role="tablist" aria-label="导入方式">
      <button
        class="ad-segment__btn"
        role="tab"
        type="button"
        aria-selected={importMode === 'zip'}
        onclick={() => (importMode = 'zip')}
        disabled={importing || importPathBusy}
      >
        <Icon name="upload" size={14} /> 上传 zip 包
      </button>
      <button
        class="ad-segment__btn"
        role="tab"
        type="button"
        aria-selected={importMode === 'path'}
        onclick={() => (importMode = 'path')}
        disabled={importing || importPathBusy}
      >
        <Icon name="folder" size={14} /> 服务器目录
      </button>
    </div>
    {#if importError}
      <div class="ad-flash ad-flash--err" role="alert">{importError}</div>
    {/if}
    <div class="ad-form">
      {#if importMode === 'zip'}
        <div class="ad-form__row ad-form__row--wide">
          <label class="ad-form__label" for="import-file">
            压缩包（.zip，{uploadLimitText}）
            {#if onnavigate}
              <button
                class="ad-linkbtn"
                type="button"
                onclick={() => {
                  closeImport();
                  onnavigate('settings');
                }}>调整上限</button>
            {/if}
          </label>
          <div style="display:flex;gap:8px;align-items:center;flex-wrap:wrap">
            <input
              id="import-file"
              class="ad-input ad-input--path"
              style="flex:1;min-width:220px"
              readonly
              value={importFile ? `${importFile.name}（${fmtBytes(importFile.size)}）` : ''}
              placeholder="点「选择本地 zip」上传，或切到「服务器目录」直接读取服务器上的文件"
              aria-describedby="import-file-hint"
              disabled={importing}
            />
            <input
              bind:this={importFileEl}
              type="file"
              accept=".zip,application/zip,application/x-zip-compressed"
              onchange={pickImportFile}
              disabled={importing}
              style="display:none"
            />
            <button class="ad-btn" type="button" onclick={() => importFileEl?.click()} disabled={importing}>
              <Icon name="archive" size={15} /> 选择本地 zip
            </button>
            {#if importFile}
              <button class="ad-btn ad-btn--ghost ad-btn--sm" type="button" onclick={clearImportFile} disabled={importing}>
                清除
              </button>
            {/if}
          </div>
          {#if importFile}
            <span class="ad-form__hint" id="import-file-hint">
              已选择 {importFile.name}（{fmtBytes(importFile.size)}），提交后按「上传 zip 建站」解压部署。
            </span>
          {:else}
            <span class="ad-form__hint" id="import-file-hint">
              包内需含首页文件（默认 index.html），可执行文件与被引用的绝对路径会自动跳过或改写。
            </span>
          {/if}
        </div>
      {:else}
        <div class="ad-form__row ad-form__row--wide">
          <label class="ad-form__label" for="import-path">
            {importPathIsZip ? '已选择的服务器 zip 文件' : '服务器目录路径'}
          </label>
          <div style="display:flex;gap:8px;align-items:center;flex-wrap:wrap">
            <input
              id="import-path"
              class="ad-input ad-input--path"
              style="flex:1;min-width:220px"
              bind:value={importPathInput}
              oninput={() => (importPathIsZip = false)}
              placeholder="例如 /vol1/1000/web/demo，或点「浏览服务器」选择"
              aria-describedby="import-path-hint"
              disabled={importPathBusy || importing}
            />
            <button
              class="ad-btn"
              type="button"
              onclick={openBrowser}
              disabled={importPathBusy || importing}
            >
              <Icon name="folder" size={15} /> 浏览服务器
            </button>
            {#if importPathIsZip}
              <button class="ad-btn ad-btn--ghost ad-btn--sm" type="button" onclick={clearServerZip}>改填目录</button>
            {/if}
          </div>
          {#if importPathIsZip}
            <span class="ad-form__hint" id="import-path-hint">
              已选中服务器上的 zip，提交时按「服务器 zip 导入」解压建站；直接修改上方路径或点「改填目录」可恢复为按目录导入。
            </span>
          {:else}
            <span class="ad-form__hint" id="import-path-hint">
              适用于已解压好的静态站与 H5 游戏，免上传直读服务器目录；目录内需含 index.html。也可以点「浏览服务器」直接选择目录或 .zip 包。
            </span>
          {/if}
        </div>
      {/if}
      <div class="ad-form__row">
        <label class="ad-form__label" for="import-title">站点名称（可选）</label>
        <input
          id="import-title"
          class="ad-input"
          bind:value={importTitle}
          placeholder={importTargetSiteId !== null ? '留空沿用目标站点名称' : '留空按包内元数据自动识别'}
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
        <label class="ad-form__label" for="import-target">覆盖现有站点（留空新建）</label>
        <select
          id="import-target"
          class="ad-select"
          bind:value={importTargetSiteId}
          onchange={syncCategoryWithTarget}
          disabled={importing || importPathBusy}
        >
          <option value={null}>不覆盖，新建站点</option>
          {#each targetSites as site (site.id)}
            <option value={site.id}>{site.title}（#{site.id}）</option>
          {/each}
        </select>
        {#if importTargetSiteId !== null}
          <span class="ad-form__hint">
            覆盖导入会替换该站点的全部文件，地址 / 图标保持不变；名称、描述、分类留空或未选时沿用目标站点。
          </span>
        {/if}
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
            {#if importPercent >= 100}
              上传完成，正在解压并写入站点…
            {:else}
              正在上传 {importPercent}%
            {/if}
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
            type="submit"
            disabled={importPathBusy || !importPathInput.trim()}
          >{importPathBusy ? '正在导入…' : importPathIsZip ? '导入所选 zip' : '开始导入'}</button>
        {/if}
      {/if}
    </div>
  </form>
{/if}

{#if browserOpen}
  <div class="ad-scrim" role="presentation" onclick={closeBrowser}></div>
  <div
    class="ad-dialog ad-dialog--browser"
    role="dialog"
    aria-modal="true"
    aria-label="浏览服务器目录"
  >
    <div class="ad-browser__head">
      <div class="ad-browser__glyph"><Icon name="folder" size={20} /></div>
      <div class="ad-browser__headtext">
        <div class="ad-dialog__heading">
          <div class="ad-dialog__title">浏览服务器目录</div>
          <p class="ad-dialog__sub">进入目录挑选已解压的站点，或直接选中 .zip 压缩包导入。可用右侧下拉在站点目录、应用共享目录与飞牛「应用设置 → 授权目录」之间切换。</p>
        </div>
      </div>
      <button class="ad-icon-btn" type="button" aria-label="关闭目录浏览" onclick={closeBrowser}>
        <Icon name="close" size={16} />
      </button>
    </div>
    <div class="ad-browser__bar">
      <button
        class="ad-browser__tool"
        type="button"
        disabled={browserLoading}
        onclick={() => void loadBrowser('', browserRoot)}
      >
        <Icon name="database" size={14} /> 根目录
      </button>
      <button
        class="ad-browser__tool"
        type="button"
        disabled={!browserTree?.parent || browserLoading}
        onclick={() => browserTree?.parent && void loadBrowser(browserTree.parent)}
      >
        <Icon name="arrowUp" size={14} /> 上一级
      </button>
      {#if browserTree?.roots?.length}
        <select
          class="ad-browser__tool ad-browser__root"
          aria-label="选择浏览的根目录"
          value={browserTree?.root_key ?? browserRoot}
          onchange={(event: Event) =>
            switchBrowserRoot((event.currentTarget as HTMLSelectElement).value)}
        >
          {#each browserTree.roots as root (root.key)}
            <option value={root.key}>
              {root.label}{root.writable ? '' : '（只读）'}{root.exists ? '' : '（未挂载）'}
            </option>
          {/each}
        </select>
      {/if}
      <div class="ad-browser__crumbs">
        {#each buildCrumbs(browserTree?.path ?? '') as crumb, index (crumb.path)}
          {#if index > 0}<span class="ad-browser__crumb-sep">/</span>{/if}
          <button
            class="ad-browser__crumb"
            type="button"
            aria-current={crumb.path === (browserTree?.path ?? '')}
            onclick={() => void loadBrowser(crumb.path)}
          >{crumb.label}</button>
        {/each}
      </div>
    </div>
    <div class="ad-browser__path">
      <Icon name="folder" size={13} />
      <span>{browserTree?.path || browserTree?.root || '存储根目录'}</span>
      {#if browserTree?.root_label}<span>· {browserTree.root_label}</span>{/if}
      {#if browserTree?.truncated}<span>· 条目过多已截断</span>{/if}
    </div>
    {#if browserError}
      <div class="ad-flash ad-flash--err" role="alert" style="margin:12px 20px 0">{browserError}</div>
    {/if}
    <div class="ad-browser__body">
      {#if browserLoading}
        <div class="ad-browser__loading">
          <span class="ad-browser__spinner"></span>
          正在读取服务器目录…
        </div>
      {:else if !browserTree}
        <div class="ad-browser__empty">
          <div class="ad-browser__empty-icon"><Icon name="folder" size={24} /></div>
          <div>尚未读取目录<br />点「根目录」或「上一级」开始浏览。</div>
        </div>
      {:else if browserTree.missing}
        <div class="ad-browser__empty">
          <div class="ad-browser__empty-icon"><Icon name="folder" size={24} /></div>
          <div>
            这个根目录当前不可用：{browserTree.root}<br />
            若是飞牛授权目录，请在「应用设置 → 授权目录」重新授权后再试。
          </div>
        </div>
      {:else if browserEntries.length === 0}
        <div class="ad-browser__empty">
          <div class="ad-browser__empty-icon"><Icon name="inbox" size={24} /></div>
          <div>此目录下没有子目录，也没有 .zip 压缩包<br />其它类型的文件已自动隐藏。</div>
        </div>
      {:else}
        <div class="ad-browser__list">
          {#each browserEntries as entry (entry.path)}
            <div class="ad-browser__row">
              <div
                class="ad-browser__icon"
                class:ad-browser__icon--dir={entry.kind === 'dir'}
                class:ad-browser__icon--zip={entry.kind !== 'dir'}
              >
                <Icon name={entry.kind === 'dir' ? 'folder' : 'archive'} size={18} />
              </div>
              <button
                class="ad-browser__main"
                type="button"
                title={entry.kind === 'dir' ? '进入此目录' : '选择此 zip'}
                onclick={() =>
                  entry.kind === 'dir' ? void loadBrowser(entry.path) : selectBrowserZip(entry)}
              >
                <span class="ad-browser__name">
                  <span class="ad-browser__label">{entry.name}</span>
                  {#if entry.is_site_root}
                    <span class="ad-badge ad-badge--accent">站点根</span>
                  {/if}
                </span>
                <span class="ad-browser__pathline">{entry.path}</span>
              </button>
              <span class="ad-browser__size">
                {entry.kind === 'dir' ? '目录' : fmtBytes(entry.size)}
              </span>
              <div class="ad-browser__action">
                {#if entry.kind === 'dir'}
                  <button
                    class="ad-btn ad-btn--sm"
                    type="button"
                    title={entry.is_site_root ? '选择此站点根目录' : '选择此目录'}
                    onclick={() => selectBrowserDir(entry)}
                  >{entry.is_site_root ? '选择站点' : '选择目录'}</button>
                {:else}
                  <button
                    class="ad-btn ad-btn--sm ad-btn--primary"
                    type="button"
                    onclick={() => selectBrowserZip(entry)}
                  >选择</button>
                {/if}
              </div>
            </div>
          {/each}
        </div>
      {/if}
    </div>
    <div class="ad-browser__foot">
      <span>点目录名进入下一级，右侧按钮完成选择；仅显示目录与 .zip 压缩包。</span>
      <button class="ad-btn" type="button" onclick={closeBrowser}>关闭</button>
    </div>
  </div>
{/if}

{#if pendingDelete}
  <div class="ad-scrim" role="presentation" onclick={() => (pendingDelete = null)}></div>
  <div class="ad-dialog" role="dialog" aria-modal="true">
    <div class="ad-dialog__title">删除站点</div>
    <p class="ad-card__hint">
      即将删除「{pendingDelete.title}」，该操作会移除站点记录与点击统计，并同步删除磁盘上的站点文件与导入归档 zip，
      外链站点没有本地文件、仅删除记录，且无法撤销。
    </p>
    <div class="ad-dialog__foot">
      <button class="ad-btn" type="button" onclick={() => (pendingDelete = null)}>取消</button>
      <button class="ad-btn ad-btn--danger" type="button" onclick={() => void confirmDelete()}>确认删除</button>
    </div>
  </div>
{/if}
