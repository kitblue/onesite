<script lang="ts">
  import { onMount } from 'svelte';
  import Icon from '$lib/components/Icon.svelte';
  import Skeleton from '$lib/components/Skeleton.svelte';
  import EmptyState from '$lib/components/EmptyState.svelte';
  import { api, ApiError } from '$lib/api';
import { appUrl } from '$lib/appPath';
  import type { BootstrapPayload, Site } from '$lib/types';
  import { iconPaths, customIconUrl, type IconName } from '$lib/icons';
  import {
    applyAccent,
    getThemeMode,
    onThemeChange,
    setThemeMode,
    type ColorMode,
    type ThemeMode
  } from '$lib/theme';
  import { navigate } from '$lib/router';
  import { pushToast } from '$lib/stores/toast';
  import { siteAddressText, sitePath } from '$lib/siteLink';
  import DonateButton from '$lib/components/DonateButton.svelte';
  import DonationDialog from '$lib/components/DonationDialog.svelte';
  import BrandMark from '$lib/components/BrandMark.svelte';

  type FilterKey = 'all' | 'pinned' | `cat:${number}`;
  /** 站点排序方式：站点多了以后默认顺序不够用。 */
  type SortKey = 'default' | 'hot' | 'new' | 'name';
  /** 站点显示模式：网格 / 列表 / 大图卡片（只留图标和名称）。 */
  type ViewMode = 'grid' | 'list' | 'large';

  const VIEW_MODE_KEY = 'onesite.portal.view-mode';

  let payload = $state<BootstrapPayload | null>(null);
  let loading = $state(true);
  let loadError = $state('');
  let keyword = $state('');
  let activeFilter = $state<FilterKey>('all');
  let searchResults = $state<Site[] | null>(null);
  let searching = $state(false);
  let themeMode = $state<ThemeMode>('auto');
  let colorMode = $state<ColorMode>('light');
  let viewMode = $state<ViewMode>('grid');
  let sortKey = $state<SortKey>('default');
  let searchEl = $state<HTMLInputElement | null>(null);
  let gridEl = $state<HTMLElement | null>(null);

  const settings = $derived(payload?.settings ?? null);
  const stats = $derived(
    payload?.stats ?? { total_sites: 0, total_clicks: 0, today_clicks: 0 }
  );
  // 服务端已经只下发非空分类；这里再兜一层，避免旧缓存把空分类带出来。
  const categories = $derived((payload?.categories ?? []).filter((item) => item.site_count > 0));
  const allSites = $derived(payload?.sites ?? []);
  const pinnedCount = $derived(allSites.filter((site) => site.is_pinned).length);

  /** 三种显示模式共用同一套卡片结构，靠容器类名切换排布。 */
  const gridClass = $derived(
    viewMode === 'list'
      ? 'pt-grid pt-grid--list'
      : viewMode === 'large'
        ? 'pt-grid pt-grid--large'
        : 'pt-grid'
  );

  const filteredSites = $derived.by((): Site[] => {
    if (searchResults) return searchResults;
    if (activeFilter === 'all') return allSites;
    if (activeFilter === 'pinned') return allSites.filter((site) => site.is_pinned);
    const categoryId = Number(activeFilter.slice(4));
    return allSites.filter((site) => site.category_id === categoryId);
  });

  /** 默认顺序沿用后台 sort_order；站点多了以后支持按热度/入库时间/名称重排。 */
  const orderedSites = $derived.by((): Site[] => {
    const base = filteredSites;
    if (sortKey === 'default') return base;
    const byName = (a: Site, b: Site): number => a.title.localeCompare(b.title, 'zh-CN');
    const copy = [...base];
    if (sortKey === 'hot') copy.sort((a, b) => b.click_count - a.click_count || byName(a, b));
    else if (sortKey === 'new') copy.sort((a, b) => b.created_at - a.created_at || byName(a, b));
    else copy.sort(byName);
    return copy;
  });

  /** 站点达到这个数量后，「全部」视图自动按分类分组，避免一条长列表扫不到重点。 */
  const AUTO_GROUP_MIN = 18;

  interface SiteGroup {
    key: string;
    name: string;
    icon: IconName | null;
    /** 分类用了候选图标库里自有图标时的图片地址。 */
    iconUrl: string | null;
    sites: Site[];
  }

  const groupedSites = $derived.by((): SiteGroup[] | null => {
    if (sortKey !== 'default' || activeFilter !== 'all') return null;
    if (keyword.trim() || searchResults) return null;
    if (orderedSites.length < AUTO_GROUP_MIN) return null;

    const buckets = new Map<number | null, Site[]>();
    for (const site of orderedSites) {
      const key = site.category_id ?? null;
      const list = buckets.get(key);
      if (list) list.push(site);
      else buckets.set(key, [site]);
    }

    // 分类按后台设定的顺序排，未分类兜到最后。
    const groups: SiteGroup[] = [];
    for (const category of categories) {
      const list = buckets.get(category.id);
      if (list && list.length > 0) {
        groups.push({
          key: `cat-${category.id}`,
          name: category.name,
          icon: categoryIcon(category.icon),
          iconUrl: customIconUrl(category.icon),
          sites: list
        });
        buckets.delete(category.id);
      }
    }
    const rest: Site[] = [];
    for (const list of buckets.values()) rest.push(...list);
    if (rest.length > 0) groups.push({ key: 'none', name: '未分类', icon: null, iconUrl: null, sites: rest });

    return groups.length > 1 ? groups : null;
  });

  const resultLabel = $derived(
    keyword.trim()
      ? `“${keyword.trim()}” 匹配到 ${filteredSites.length} 个站点`
      : activeFilter === 'all'
        ? `共 ${filteredSites.length} 个站点`
        : activeFilter === 'pinned'
          ? `置顶 ${filteredSites.length} 个`
          : `${categoryName(Number(activeFilter.slice(4)))} · ${filteredSites.length} 个`
  );

  function greeting(): string {
    const hour = new Date().getHours();
    if (hour < 6) return '夜深了';
    if (hour < 11) return '早上好';
    if (hour < 14) return '中午好';
    if (hour < 18) return '下午好';
    return '晚上好';
  }

  function formatCount(value: number): string {
    return value.toLocaleString('zh-CN');
  }

  function categoryName(id: number): string {
    return categories.find((item) => item.id === id)?.name ?? '未分类';
  }

  function categoryIcon(icon: string): IconName | null {
    return icon && icon in iconPaths ? (icon as IconName) : null;
  }

  function initialOf(title: string): string {
    const trimmed = title.trim();
    return trimmed ? trimmed.slice(0, 1).toUpperCase() : '?';
  }

  function formatTime(ts: number): string {
    if (!ts) return '—';
    const date = new Date(ts * 1000);
    const pad = (value: number): string => String(value).padStart(2, '0');
    return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}`;
  }

  /** 卡片副标题：站内站点显示访问路径，外链显示去协议后的域名与路径。 */
  function siteAddress(site: Site): string {
    return siteAddressText(site);
  }

  async function load(): Promise<void> {
    loading = true;
    loadError = '';
    try {
      payload = await api.bootstrap();
      if (payload.settings.accent) applyAccent(payload.settings.accent);
      if (payload.settings.site_name) document.title = `${payload.settings.site_name} · 站点导航`;
    } catch (error) {
      loadError = error instanceof ApiError ? error.message : '门户数据加载失败';
    } finally {
      loading = false;
    }
  }

  function focusSearch(): void {
    searchEl?.focus();
    searchEl?.select();
  }

  function cycleTheme(): void {
    setThemeMode(colorMode === 'dark' ? 'light' : 'dark');
  }

  /** 切换显示模式并记住选择，重进页面沿用上次的视图。 */
  function chooseViewMode(mode: ViewMode): void {
    viewMode = mode;
    try {
      localStorage.setItem(VIEW_MODE_KEY, mode);
    } catch {
      // 隐私模式或禁用本地存储时忽略，切换本身照常生效
    }
  }

  function readViewMode(): ViewMode {
    try {
      const saved = localStorage.getItem(VIEW_MODE_KEY);
      if (saved === 'grid' || saved === 'list' || saved === 'large') return saved;
    } catch {
      // 读取失败时回落到默认网格
    }
    return 'grid';
  }

  function openSite(site: Site): void {
    // 同步打开，避免 await 后触发浏览器弹窗拦截；站内站点按当前 origin 解析。
    const win = window.open(sitePath(site), '_blank', 'noopener,noreferrer');
    if (!win) {
      pushToast('浏览器拦截了新窗口，请允许本站弹窗后重试', 'warning');
    }
    void api
      .click(site.id)
      .then((result) => {
        const target = payload?.sites.find((item) => item.id === site.id);
        if (target) target.click_count = result.click_count;
        if (payload) {
          payload.stats.total_clicks += 1;
          payload.stats.today_clicks = result.today_hits;
        }
      })
      .catch(() => {
        // 点击统计失败不影响用户访问目标站点，静默忽略
      });
  }

  function clearSearch(): void {
    keyword = '';
    searchResults = null;
    searchEl?.focus();
  }

  // ── 打赏：入口按钮与弹层都与后台共用同一套组件，不再各写一份 ──
  let donationOpen = $state(false);

  function handleGlobalKey(event: KeyboardEvent): void {
    const target = event.target as HTMLElement | null;
    const typing =
      !!target &&
      (target.tagName === 'INPUT' ||
        target.tagName === 'TEXTAREA' ||
        target.tagName === 'SELECT' ||
        target.isContentEditable);

    if (event.key === 'Escape' && donationOpen) {
      // 关闭动作由 DonationDialog 自己处理，这里只阻止 Escape 继续冒泡触发其它快捷键
      event.preventDefault();
      return;
    }
    // 弹层打开时不要再让快捷键跳到搜索框
    if (donationOpen) return;

    if (event.key.toLowerCase() === 'k' && (event.ctrlKey || event.metaKey)) {
      event.preventDefault();
      focusSearch();
      return;
    }
    if (event.key === '/' && !typing) {
      event.preventDefault();
      focusSearch();
    }
  }

  /** 卡片网格方向键导航：按当前列数计算目标索引，Enter/Space 交给原生链接行为。 */
  function handleGridKey(event: KeyboardEvent): void {
    const handled = ['ArrowRight', 'ArrowLeft', 'ArrowDown', 'ArrowUp', 'Home', 'End'];
    if (!handled.includes(event.key)) return;

    const cards = Array.from(
      gridEl?.querySelectorAll<HTMLAnchorElement>('a.pt-card') ?? []
    );
    if (cards.length === 0) return;

    const index = cards.indexOf(document.activeElement as HTMLAnchorElement);
    if (index < 0) return;

    const firstTop = cards[0].offsetTop;
    const columns = Math.max(1, cards.filter((card) => card.offsetTop === firstTop).length);

    let next = index;
    switch (event.key) {
      case 'ArrowRight':
        next = Math.min(cards.length - 1, index + 1);
        break;
      case 'ArrowLeft':
        next = Math.max(0, index - 1);
        break;
      case 'ArrowDown':
        next = index + columns < cards.length ? index + columns : index;
        break;
      case 'ArrowUp':
        next = index - columns >= 0 ? index - columns : index;
        break;
      case 'Home':
        next = 0;
        break;
      case 'End':
        next = cards.length - 1;
        break;
      default:
        return;
    }

    if (next !== index) {
      event.preventDefault();
      cards[next].focus();
    }
  }

  /** 减弱动效偏好：命中时列表不做滚动浮现，直接静态显示。 */
  function prefersReducedMotion(): boolean {
    return window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  }

  /**
   * 列表视图的滚动浮现：条目进入视口时淡入上浮，划过一次后不再重播。
   * 只在「列表」视图加类，网格与大图视图保持原样；减弱动效偏好下整体跳过。
   */
  $effect(() => {
    const el = gridEl;
    // 视图模式、分组结构或站点集合变化都要重新绑定
    void viewMode;
    void groupedSites;
    void filteredSites.length;

    if (!el) return;

    const items = Array.from(el.querySelectorAll<HTMLElement>('li'));
    const animate = viewMode === 'list' && !prefersReducedMotion();
    if (!animate) {
      for (const li of items) {
        li.classList.remove('pt-reveal', 'is-in');
        li.style.removeProperty('--reveal-delay');
      }
      return;
    }

    items.forEach((li, index) => {
      li.classList.add('pt-reveal');
      li.classList.remove('is-in');
      // 首屏条目按顺序错峰，滚动出来的条目不再额外等待
      li.style.setProperty('--reveal-delay', `${(index % 8) * 45}ms`);
    });

    let firstPass = true;
    const observer = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          if (!entry.isIntersecting) continue;
          const li = entry.target as HTMLElement;
          if (!firstPass) li.style.removeProperty('--reveal-delay');
          li.classList.add('is-in');
          observer.unobserve(li);
        }
        firstPass = false;
      },
      { rootMargin: '0px 0px -6% 0px', threshold: 0.08 }
    );
    for (const li of items) observer.observe(li);

    return () => observer.disconnect();
  });

  onMount(() => {
    themeMode = getThemeMode();
    colorMode = (document.documentElement.dataset.colorMode === 'dark' ? 'dark' : 'light') as ColorMode;
    viewMode = readViewMode();
    const offTheme = onThemeChange((mode, color) => {
      themeMode = mode;
      colorMode = color;
    });
    void load();
    return offTheme;
  });

  // 关键词防抖检索：清空关键词立即回落到本地分类视图
  $effect(() => {
    const query = keyword.trim();
    if (!query) {
      searchResults = null;
      searching = false;
      return;
    }

    const controller = new AbortController();
    searching = true;
    const timer = setTimeout(() => {
      api
        .search(query, controller.signal)
        .then((result) => {
          searchResults = result.items;
        })
        .catch((error: unknown) => {
          if ((error as Error)?.name === 'AbortError') return;
          searchResults = [];
          pushToast('搜索失败，请稍后重试', 'error');
        })
        .finally(() => {
          searching = false;
        });
    }, 220);

    return () => {
      clearTimeout(timer);
      controller.abort();
    };
  });
</script>

<svelte:window onkeydown={handleGlobalKey} />

<a class="skip-link" href="#main">跳到主内容</a>

<div class="portal">
  <header class="pt-topbar">
    <div class="pt-topbar__inner">
      <a class="pt-brand" href={appUrl('/')} aria-label={`${settings?.site_name || 'OneSite'} 首页`}>
        <span class="pt-brand__mark" aria-hidden="true"><BrandMark size={34} /></span>
        <span class="pt-brand__text">
          <span class="pt-brand__name">{settings?.site_name || 'OneSite'}</span>
          <span class="pt-brand__sub">站点工作台</span>
        </span>
      </a>

      <div class="pt-topbar__actions">
        <DonateButton onclick={() => (donationOpen = true)} />
        <button
          type="button"
          class="pt-iconbtn"
          aria-label={colorMode === 'dark' ? '切换到明亮主题' : '切换到暗黑主题'}
          title={themeMode === 'auto' ? '主题：跟随系统（点击切换）' : '切换主题'}
          onclick={cycleTheme}
        >
          <Icon name={colorMode === 'dark' ? 'sun' : 'moon'} size={17} />
        </button>
        <a
          class="pt-iconbtn"
          href={appUrl('/admin')}
          aria-label="管理后台"
          title="进入管理后台"
          onclick={(event) => {
            event.preventDefault();
            navigate('/admin');
          }}
        >
          <Icon name="sliders" size={17} />
        </a>
      </div>
    </div>
  </header>

  <main id="main" tabindex="-1" class="pt-main">
  {#snippet siteCard(site: Site)}
    <li>
      <a
        class="pt-card"
        href={sitePath(site)}
        target="_blank"
        rel="noopener noreferrer"
        onclick={(event) => {
          event.preventDefault();
          openSite(site);
        }}
      >
        <span class="pt-card__top">
          <span class="pt-card__icon">
            {#if site.icon_url}
              <img src={site.icon_url} alt="" width="52" height="52" loading="lazy" />
            {:else}
              <span class="pt-card__letter" aria-hidden="true">{initialOf(site.title)}</span>
            {/if}
          </span>
          <span class="pt-card__identity">
            <span class="pt-card__title" title={site.title}>{site.title}</span>
            <span class="pt-card__address" title={site.url}>{siteAddress(site)}</span>
          </span>
          {#if site.is_pinned}
            <span class="pt-card__pin" title="常用站点">
              <Icon name="star" size={13} label="常用站点" />
            </span>
          {/if}
        </span>

        {#if site.description && site.description.trim()}
          <span class="pt-card__desc" title={site.description}>{site.description}</span>
        {/if}

        <span class="pt-card__meta">
          <span class="pt-card__category">{categoryName(site.category_id ?? -1)}</span>
          <span class="pt-card__clicks">{formatCount(site.click_count)} 次访问</span>
        </span>
        <Icon name="arrowRight" size={15} cssClass="pt-card__go" />
      </a>
    </li>
  {/snippet}

    <section class="pt-hero" aria-labelledby="pt-title">
      <span class="pt-hero__glow" aria-hidden="true"></span>
      <div class="pt-hero__inner">
        <h1 class="pt-hero__title" id="pt-title">
          {greeting()}，<span class="pt-hero__accent">欢迎回来</span>
        </h1>
        <p class="pt-hero__desc">
          {settings?.site_description || '把常用站点、工具与 Web 应用收进同一个入口，随时一键打开。'}
        </p>

        <div class="pt-search">
          <Icon name="search" size={18} cssClass="pt-search__icon" />
          <input
            class="pt-search__input"
            type="search"
            placeholder="搜索站点名称、描述或地址"
            aria-label="搜索站点"
            autocomplete="off"
            spellcheck="false"
            bind:this={searchEl}
            bind:value={keyword}
            onkeydown={(event) => {
              if (event.key === 'Escape' && keyword) {
                event.stopPropagation();
                clearSearch();
              }
              if (event.key === 'Enter' && orderedSites.length > 0) {
                openSite(orderedSites[0]);
              }
            }}
          />
          {#if keyword}
            <button type="button" class="pt-search__clear" aria-label="清除搜索" onclick={clearSearch}>
              <Icon name="close" size={14} />
            </button>
          {:else}
            <span class="pt-search__keys" aria-hidden="true">
              <kbd>/</kbd>
              <kbd>Ctrl</kbd><kbd>K</kbd>
            </span>
          {/if}
        </div>

        {#if settings?.show_stats !== false}
          <dl class="pt-stats">
            <div class="pt-stat">
              <dt>收录站点</dt>
              <dd>{loading ? '—' : formatCount(stats.total_sites)}</dd>
            </div>
            <div class="pt-stat">
              <dt>累计访问</dt>
              <dd>{loading ? '—' : formatCount(stats.total_clicks)}</dd>
            </div>
            <div class="pt-stat">
              <dt>今日点击</dt>
              <dd>{loading ? '—' : formatCount(stats.today_clicks)}</dd>
            </div>
          </dl>
        {/if}
      </div>
    </section>

    <section class="pt-toolbar" aria-label="站点筛选与视图">
      <div class="pt-chips" role="group" aria-label="站点筛选">
        <button
          type="button"
          class="pt-chip"
          aria-pressed={activeFilter === 'all' && !searchResults}
          onclick={() => {
            activeFilter = 'all';
            clearSearch();
          }}
        >
          <Icon name="grid" size={14} />
          <span>全部</span>
          <span class="pt-chip__count">{allSites.length}</span>
        </button>
        <button
          type="button"
          class="pt-chip"
          aria-pressed={activeFilter === 'pinned' && !searchResults}
          title="仅显示标记为置顶的站点"
          onclick={() => {
            activeFilter = 'pinned';
            clearSearch();
          }}
        >
          <Icon name="star" size={14} />
          <span>置顶</span>
          <span class="pt-chip__count">{pinnedCount}</span>
        </button>
        {#each categories as category (category.id)}
          <button
            type="button"
            class="pt-chip"
            aria-pressed={activeFilter === `cat:${category.id}` && !searchResults}
            onclick={() => {
              activeFilter = `cat:${category.id}`;
              clearSearch();
            }}
          >
            {#if customIconUrl(category.icon)}
              <img
                src={customIconUrl(category.icon) as string}
                alt=""
                aria-hidden="true"
                width="14"
                height="14"
                style="object-fit:contain;border-radius:3px"
              />
            {:else if categoryIcon(category.icon)}
              <Icon name={categoryIcon(category.icon) as IconName} size={14} />
            {:else}
              <Icon name="folder" size={14} />
            {/if}
            <span>{category.name}</span>
            <span class="pt-chip__count">{category.site_count}</span>
          </button>
        {/each}
      </div>

      <div class="pt-toolbar__meta">
        <span class="pt-result" aria-live="polite">{searching ? '检索中…' : resultLabel}</span>
        <label class="pt-sort">
          <span class="pt-sort__label">排序</span>
          <select class="pt-sort__select" bind:value={sortKey} aria-label="站点排序方式">
            <option value="default">默认顺序</option>
            <option value="hot">最常访问</option>
            <option value="new">最近入库</option>
            <option value="name">按名称</option>
          </select>
        </label>
        <div class="pt-view" role="group" aria-label="视图切换">
          <button
            type="button"
            class="pt-view__btn"
            aria-pressed={viewMode === 'grid'}
            onclick={() => chooseViewMode('grid')}
          >
            <Icon name="grid" size={14} />
            <span>网格</span>
          </button>
          <button
            type="button"
            class="pt-view__btn"
            aria-pressed={viewMode === 'list'}
            onclick={() => chooseViewMode('list')}
          >
            <Icon name="menu" size={14} />
            <span>列表</span>
          </button>
          <button
            type="button"
            class="pt-view__btn"
            aria-pressed={viewMode === 'large'}
            onclick={() => chooseViewMode('large')}
            title="大图卡片：只显示图标和名称"
          >
            <Icon name="image" size={14} />
            <span>大图</span>
          </button>
        </div>
      </div>
    </section>

    <div class="pt-scroll">
    {#if loading}
      <ul class="pt-skeleton" aria-hidden="true">
        {#each Array(8) as _, index (index)}
          <li class="pt-skeleton-card">
            <Skeleton width="64px" height="64px" radius="var(--radius-md)" />
            <div class="pt-skeleton-card__lines">
              <Skeleton width="58%" height="0.85rem" />
              <Skeleton width="42%" height="0.7rem" />
              <Skeleton width="76%" height="0.68rem" />
            </div>
          </li>
        {/each}
      </ul>
    {:else if loadError}
      <EmptyState icon="alert" title="门户数据加载失败" description={loadError}>
        {#snippet action()}
          <button type="button" class="os-btn os-btn--primary" onclick={() => void load()}>
            <Icon name="refresh" size={16} />
            重新加载
          </button>
        {/snippet}
      </EmptyState>
    {:else if filteredSites.length === 0}
      {#if searchResults}
        <EmptyState
          icon="search"
          title="没有匹配的站点"
          description={`没有找到包含“${keyword.trim()}”的站点，换个关键词试试。`}
        >
          {#snippet action()}
            <button type="button" class="os-btn os-btn--secondary" onclick={clearSearch}>
              清空搜索
            </button>
          {/snippet}
        </EmptyState>
      {:else if activeFilter === 'pinned'}
        <EmptyState
          icon="star"
          title="还没有常用站点"
          description="在后台把常访问的站点标记为置顶，它们会出现在这里。"
        />
      {:else}
        <EmptyState
          icon="inbox"
          title="这个分类还没有站点"
          description="去后台添加第一个站点，或者切换到其他分类看看。"
        >
          {#snippet action()}
            <button type="button" class="os-btn os-btn--primary" onclick={() => navigate('/admin')}>
              <Icon name="plus" size={16} />
              去后台添加
            </button>
          {/snippet}
        </EmptyState>
      {/if}
    {:else}
      {#if groupedSites}
        <div class="pt-groups" bind:this={gridEl}>
          {#each groupedSites as group (group.key)}
            <section class="pt-group">
              <header class="pt-group__head">
                <h2 class="pt-group__title">
                  {#if group.iconUrl}
                    <img
                      src={group.iconUrl}
                      alt=""
                      aria-hidden="true"
                      width="15"
                      height="15"
                      style="object-fit:contain;border-radius:3px"
                    />
                  {:else if group.icon}
                    <Icon name={group.icon} size={15} />
                  {/if}
                  <span>{group.name}</span>
                </h2>
                <span class="pt-group__count">{group.sites.length}</span>
              </header>
              <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
              <ul class={gridClass}>
                {#each group.sites as site (site.id)}
                  {@render siteCard(site)}
                {/each}
              </ul>
            </section>
          {/each}
        </div>
      {:else}
        <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
        <ul
          class={gridClass}
          bind:this={gridEl}
          onkeydown={handleGridKey}
        >
          {#each orderedSites as site (site.id)}
            {@render siteCard(site)}
          {/each}
        </ul>
      {/if}
    {/if}
    </div>
  </main>

  <footer class="pt-footer">
    <div class="pt-footer__inner">
      <p class="pt-footer__text">{settings?.footer || 'OneSite · 自托管站点导航'}</p>
      <p class="pt-footer__meta">
        {#if settings?.icp}
          <span>{settings.icp}</span>
          <span aria-hidden="true">·</span>
        {/if}
        {#if payload}
          <span>数据更新于 {formatTime(payload.generated_at)}</span>
          <span aria-hidden="true">·</span>
        {/if}
        <a
          href={appUrl('/admin')}
          onclick={(event) => {
            event.preventDefault();
            navigate('/admin');
          }}>管理后台</a
        >
      </p>
    </div>
  </footer>

  <DonationDialog open={donationOpen} onClose={() => (donationOpen = false)} />
</div>

<style>
  /* ======================================================================
     门户启动台：品牌顶栏 + 欢迎 Hero + 大搜索 + 分类胶囊 + 站点卡片
     视觉取自“安静工作台”：青绿强调色、细边框、克制的光感
     ====================================================================== */

  .portal {
    display: flex;
    flex-direction: column;
    height: 100dvh;
    min-height: 0;
    overflow: hidden;
    background: var(--bg);
  }

  /* ---------- 顶栏 ---------- */
  .pt-topbar {
    position: sticky;
    top: 0;
    z-index: var(--z-sticky);
    background: var(--surface-glass);
    border-bottom: 1px solid color-mix(in srgb, var(--border) 72%, transparent);
    backdrop-filter: blur(18px) saturate(1.2);
    -webkit-backdrop-filter: blur(18px) saturate(1.2);
  }

  .pt-topbar__inner {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    height: var(--topbar-h);
    max-width: var(--container-max);
    margin-inline: auto;
    padding-inline: var(--space-6);
  }

  .pt-brand {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3);
    min-width: 0;
    color: var(--text);
  }

  .pt-brand:hover {
    color: var(--text);
  }

  .pt-brand__mark {
    display: grid;
    place-items: center;
    width: 34px;
    height: 34px;
    flex: none;
    border-radius: var(--radius-md);
    /* 图标本身已带渐变底色与圆角，外框只负责占位与对齐 */
    background: transparent;
    box-shadow: var(--shadow-accent);
    overflow: hidden;
  }

  .pt-brand__text {
    display: flex;
    flex-direction: column;
    min-width: 0;
    line-height: 1.2;
  }

  .pt-brand__name {
    font-size: var(--text-sm);
    font-weight: var(--weight-semibold);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .pt-brand__sub {
    font-size: 10px;
    color: var(--text-muted);
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }

  .pt-topbar__actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    margin-left: auto;
  }

  .pt-iconbtn {
    display: grid;
    place-items: center;
    width: 36px;
    height: 36px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border);
    background: var(--surface);
    color: var(--text-secondary);
    transition:
      color var(--duration-fast) var(--ease-out),
      border-color var(--duration-fast) var(--ease-out),
      background-color var(--duration-fast) var(--ease-out);
  }

  .pt-iconbtn:hover {
    color: var(--text);
    border-color: var(--border-strong);
    background: var(--surface-hover);
  }

  /* ---------- 主内容 ---------- */
  .pt-main {
    display: flex;
    flex: 1;
    flex-direction: column;
    width: 100%;
    max-width: var(--container-max);
    min-height: 0;
    margin-inline: auto;
    padding: var(--space-3) var(--space-6) 0;
    overflow: hidden;
  }

  .pt-hero,
  .pt-toolbar {
    flex: 0 0 auto;
  }

  /* 站点卡片区域独立滚动：外层 Hero、筛选栏、页脚保持不动 */
  .pt-scroll {
    flex: 1 1 auto;
    min-height: 0;
    margin-inline: calc(var(--space-6) * -1);
    padding: var(--space-1) var(--space-6) var(--space-8);
    overflow-x: hidden;
    overflow-y: auto;
    overscroll-behavior-y: contain;
  }

  /* ---------- 欢迎 Hero ---------- */
  .pt-hero {
    position: relative;
    overflow: hidden;
    margin-top: var(--space-2);
    border: 1px solid color-mix(in srgb, var(--accent-500) 12%, var(--border));
    border-radius: var(--radius-2xl);
    background:
      linear-gradient(180deg, color-mix(in srgb, var(--accent-500) 5%, var(--surface)), var(--surface) 62%);
    box-shadow: var(--shadow-sm);
  }

  .pt-hero__glow {
    position: absolute;
    inset: -45% -10% auto;
    height: 150%;
    background: var(--hero-glow);
    pointer-events: none;
  }

  .pt-hero::after {
    content: '';
    position: absolute;
    inset: 0;
    background-image: var(--dot-grid);
    background-size: 22px 22px;
    opacity: 0.55;
    -webkit-mask-image: radial-gradient(ellipse 70% 80% at 50% 0%, #000 10%, transparent 72%);
    mask-image: radial-gradient(ellipse 70% 80% at 50% 0%, #000 10%, transparent 72%);
    pointer-events: none;
  }

  .pt-hero__inner {
    position: relative;
    z-index: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    /* 首屏只做入口，纵向留白压到最低，把高度让给下方站点区 */
    padding: clamp(16px, 2.2vw, 24px) clamp(20px, 5vw, 64px) clamp(12px, 1.6vw, 18px);
    text-align: center;
  }

  .pt-hero__title {
    margin-top: 0;
    font-size: clamp(1.75rem, 3.6vw, 2.75rem);
    font-weight: var(--weight-bold);
    letter-spacing: -0.03em;
    line-height: var(--leading-tight);
    color: var(--text);
  }

  .pt-hero__accent {
    background: linear-gradient(
      110deg,
      var(--accent-aurora-2),
      var(--accent-500) 52%,
      var(--accent-aurora-1)
    );
    -webkit-background-clip: text;
    background-clip: text;
    color: transparent;
  }

  .pt-hero__desc {
    max-width: 54ch;
    margin-top: var(--space-2);
    color: var(--text-secondary);
    font-size: var(--text-base);
    line-height: var(--leading-relaxed);
  }

  /* 大搜索 */
  .pt-search {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    width: min(620px, 100%);
    height: 48px;
    margin-top: var(--space-4);
    padding: 0 var(--space-4);
    background: var(--surface);
    border: 1px solid color-mix(in srgb, var(--border) 70%, var(--border-strong));
    border-radius: var(--radius-xl);
    box-shadow: var(--shadow-md);
    transition:
      border-color var(--duration-fast) var(--ease-out),
      box-shadow var(--duration-fast) var(--ease-out);
  }

  .pt-search:hover {
    border-color: var(--border-strong);
  }

  .pt-search:focus-within {
    border-color: var(--accent-500);
    box-shadow: var(--focus-ring), var(--shadow-lg);
  }

  :global(.pt-search__icon) {
    color: var(--text-muted);
  }

  .pt-search__input {
    flex: 1;
    min-width: 0;
    height: 100%;
    border: none;
    background: transparent;
    outline: none;
    font-size: var(--text-base);
    color: var(--text);
  }

  .pt-search__input::-webkit-search-cancel-button {
    display: none;
  }

  .pt-search__input::placeholder {
    color: var(--text-muted);
  }

  .pt-search__keys {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    flex: none;
  }

  .pt-search__keys kbd {
    min-width: 22px;
    height: 21px;
    padding: 0 6px;
    display: inline-grid;
    place-items: center;
    font-family: var(--font-mono);
    font-size: var(--text-2xs);
    color: var(--text-muted);
    background: var(--surface-2);
    border: 1px solid var(--border);
    border-bottom-width: 2px;
    border-radius: var(--radius-xs);
  }

  .pt-search__clear {
    display: grid;
    place-items: center;
    width: 26px;
    height: 26px;
    flex: none;
    border-radius: var(--radius-sm);
    color: var(--text-muted);
    background: var(--surface-2);
  }

  .pt-search__clear:hover {
    color: var(--text);
    background: var(--surface-3);
  }

  /* 概览指标 */
  .pt-stats {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 2px;
    margin-top: var(--space-4);
    padding: 4px;
    background: var(--surface-glass);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-xs);
    backdrop-filter: blur(10px);
  }

  .pt-stat {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 1px;
    min-width: 112px;
    padding: 4px var(--space-4);
    border-radius: var(--radius-md);
  }

  .pt-stat + .pt-stat {
    border-left: 1px solid var(--divider);
  }

  .pt-stat dt {
    font-size: var(--text-2xs);
    color: var(--text-muted);
    letter-spacing: var(--tracking-wide);
  }

  .pt-stat dd {
    margin: 0;
    font-size: var(--text-xl);
    font-weight: var(--weight-bold);
    line-height: 1.15;
    font-variant-numeric: tabular-nums;
    letter-spacing: var(--tracking-tight);
    color: var(--text);
  }

  /* ---------- 筛选栏 ---------- */
  .pt-toolbar {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    flex-wrap: wrap;
    margin: var(--space-3) 0 var(--space-3);
  }

  .pt-chips {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    flex-wrap: wrap;
    min-width: 0;
  }

  .pt-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 32px;
    padding: 0 var(--space-3);
    border: 1px solid transparent;
    border-radius: var(--radius-pill);
    color: var(--text-secondary);
    font-size: var(--text-xs);
    font-weight: var(--weight-medium);
    white-space: nowrap;
    transition:
      background-color var(--duration-fast) var(--ease-out),
      border-color var(--duration-fast) var(--ease-out),
      color var(--duration-fast) var(--ease-out);
  }

  .pt-chip:hover {
    background: var(--surface-2);
    color: var(--text);
  }

  .pt-chip[aria-pressed='true'] {
    background: var(--accent-soft);
    border-color: var(--accent-line);
    color: var(--accent-text);
    font-weight: var(--weight-semibold);
  }

  .pt-chip__count {
    display: inline-grid;
    place-items: center;
    min-width: 18px;
    height: 18px;
    padding: 0 5px;
    border-radius: var(--radius-pill);
    background: color-mix(in srgb, var(--text) 7%, transparent);
    color: var(--text-muted);
    font-size: 10.5px;
    font-variant-numeric: tabular-nums;
  }

  .pt-chip[aria-pressed='true'] .pt-chip__count {
    background: var(--accent-wash);
    color: var(--accent-text);
  }

  .pt-toolbar__meta {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    margin-left: auto;
  }

  .pt-result {
    font-size: var(--text-xs);
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .pt-sort {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 34px;
    padding: 0 6px 0 10px;
    background: var(--surface-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    color: var(--text-muted);
    font-size: var(--text-xs);
    font-weight: var(--weight-medium);
    white-space: nowrap;
  }

  .pt-sort__select {
    height: 26px;
    padding: 0 4px;
    background: transparent;
    border: 0;
    color: var(--text);
    font: inherit;
    font-weight: var(--weight-medium);
    cursor: pointer;
  }

  .pt-sort__select:focus-visible {
    outline: 2px solid var(--accent-500);
    outline-offset: 1px;
    border-radius: var(--radius-sm);
  }

  .pt-view {
    display: inline-flex;
    gap: 2px;
    padding: 3px;
    background: var(--surface-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
  }

  .pt-view__btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 28px;
    padding: 0 10px;
    border-radius: var(--radius-sm);
    color: var(--text-muted);
    font-size: var(--text-xs);
    font-weight: var(--weight-medium);
    white-space: nowrap;
    transition:
      background-color var(--duration-fast) var(--ease-out),
      color var(--duration-fast) var(--ease-out),
      box-shadow var(--duration-fast) var(--ease-out);
  }

  .pt-view__btn:hover {
    color: var(--text);
  }

  .pt-view__btn[aria-pressed='true'] {
    background: var(--surface);
    color: var(--text);
    box-shadow: var(--shadow-xs);
  }

  /* ---------- 加载骨架 ---------- */
  .pt-skeleton {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(250px, 1fr));
    gap: var(--space-3);
  }

  .pt-skeleton-card {
    display: flex;
    align-items: flex-start;
    gap: var(--space-3);
    min-height: 104px;
    padding: var(--space-4);
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
  }

  .pt-skeleton-card__lines {
    display: flex;
    flex: 1;
    min-width: 0;
    flex-direction: column;
    gap: var(--space-2);
    padding-top: 2px;
  }

  /* ---------- 分组浏览（站点多了以后按分类分段） ---------- */
  .pt-groups {
    display: flex;
    flex-direction: column;
    gap: var(--space-6);
  }

  .pt-group__head {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    margin-bottom: var(--space-3);
    padding-bottom: var(--space-2);
    border-bottom: 1px solid var(--border-subtle, var(--border));
  }

  .pt-group__title {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    margin: 0;
    font-size: var(--text-md);
    font-weight: var(--weight-semibold);
    color: var(--text);
  }

  .pt-group__title :global(svg) {
    color: var(--accent-text);
  }

  .pt-group__count {
    padding: 1px 8px;
    border-radius: 999px;
    background: var(--surface-2);
    border: 1px solid var(--border);
    color: var(--text-muted);
    font-size: var(--text-xs);
    font-weight: var(--weight-medium);
  }

  /* ---------- 站点卡片（网格） ---------- */
  .pt-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(250px, 1fr));
    gap: var(--space-3);
  }

  .pt-grid > li {
    display: flex;
    min-width: 0;
  }

  .pt-card {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 6px;
    width: 100%;
    height: 100%;
    padding: var(--space-3);
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    color: var(--text);
    transition:
      transform var(--duration-base) var(--ease-out),
      border-color var(--duration-base) var(--ease-out),
      box-shadow var(--duration-base) var(--ease-out),
      background-color var(--duration-base) var(--ease-out);
  }

  .pt-card::before {
    content: '';
    position: absolute;
    inset: 0;
    border-radius: inherit;
    background: linear-gradient(
      135deg,
      color-mix(in srgb, var(--accent-500) 7%, transparent),
      transparent 46%
    );
    opacity: 0;
    pointer-events: none;
    transition: opacity var(--duration-base) var(--ease-out);
  }

  .pt-card:hover {
    transform: translateY(-3px);
    border-color: var(--accent-line);
    box-shadow: var(--shadow-md);
  }

  .pt-card:hover::before {
    opacity: 1;
  }

  .pt-card:focus-visible {
    outline: 2px solid var(--accent-500);
    outline-offset: 2px;
  }

  .pt-card__top {
    position: relative;
    z-index: 1;
    display: grid;
    grid-template-columns: 52px minmax(0, 1fr) auto;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }

  .pt-card__icon {
    display: grid;
    place-items: center;
    width: 52px;
    height: 52px;
    border: 1px solid color-mix(in srgb, var(--accent-500) 16%, var(--border));
    border-radius: var(--radius-md);
    background: linear-gradient(
      160deg,
      color-mix(in srgb, var(--accent-500) 11%, var(--surface)),
      var(--surface-2)
    );
    color: var(--accent-text);
    overflow: hidden;
  }

  .pt-card__icon img {
    width: 42px;
    height: 42px;
    object-fit: contain;
  }

  .pt-card__letter {
    font-size: var(--text-xl);
    font-weight: var(--weight-bold);
  }

  .pt-card__identity {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }

  .pt-card__title {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
    white-space: normal;
    overflow-wrap: anywhere;
    font-size: var(--text-sm);
    font-weight: var(--weight-semibold);
    line-height: var(--leading-snug);
  }

  .pt-card__address {
    font-family: var(--font-mono);
    font-size: 10.5px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .pt-card__pin {
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
    border-radius: var(--radius-sm);
    color: var(--warning-600);
    background: var(--warning-soft);
  }

  .pt-card__desc {
    position: relative;
    z-index: 1;
    padding-right: var(--space-4);
    font-size: var(--text-xs);
    line-height: 1.5;
    color: var(--text-secondary);
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  .pt-card__meta {
    position: relative;
    z-index: 1;
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: auto;
    padding-top: 4px;
    padding-right: var(--space-4);
    border-top: 1px solid var(--divider);
    font-size: var(--text-2xs);
    line-height: 1.25;
    color: var(--text-muted);
    white-space: nowrap;
  }

  .pt-card__category {
    padding: 1px var(--space-2);
    border-radius: var(--radius-pill);
    background: var(--surface-2);
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .pt-card__clicks {
    margin-left: auto;
    font-variant-numeric: tabular-nums;
  }

  :global(.pt-card__go) {
    position: absolute;
    right: var(--space-2);
    bottom: var(--space-2);
    color: var(--text-muted);
    opacity: 0.4;
    transition:
      opacity var(--duration-fast) var(--ease-out),
      color var(--duration-fast) var(--ease-out),
      transform var(--duration-fast) var(--ease-out);
  }

  .pt-card:hover :global(.pt-card__go),
  .pt-card:focus-visible :global(.pt-card__go) {
    opacity: 1;
    color: var(--accent-500);
    transform: translateX(2px);
  }

  /* ---------- 列表视图 ---------- */
  .pt-grid--list {
    display: flex;
    flex-direction: column;
    gap: 0;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-xs);
    overflow: hidden;
  }

  .pt-grid--list > li + li {
    border-top: 1px solid var(--divider);
  }

  /* ---------- 列表视图：滚动浮现 ---------- */
  /* .pt-reveal 由 IntersectionObserver 在运行时打上，未打类的条目保持原样 */
  .pt-grid--list > :global(li.pt-reveal) {
    opacity: 0;
    transform: translateY(10px);
  }

  .pt-grid--list > :global(li.pt-reveal.is-in) {
    animation: pt-reveal-in 0.42s cubic-bezier(0.22, 0.68, 0.24, 1) both;
    animation-delay: var(--reveal-delay, 0ms);
  }

  @keyframes pt-reveal-in {
    from {
      opacity: 0;
      transform: translateY(10px);
    }

    to {
      opacity: 1;
      transform: none;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .pt-grid--list > :global(li.pt-reveal) {
      opacity: 1;
      transform: none;
      animation: none;
    }
  }

  .pt-grid--list .pt-card {
    display: grid;
    grid-template-columns: 52px minmax(0, 1fr) minmax(0, 1.5fr) 24px 118px 86px 18px;
    align-items: center;
    gap: var(--space-3);
    min-height: 58px;
    height: auto;
    padding: var(--space-2) var(--space-4);
    border: none;
    border-radius: 0;
    background: transparent;
    box-shadow: none;
  }

  .pt-grid--list .pt-card::before {
    display: none;
  }

  .pt-grid--list .pt-card:hover {
    transform: none;
    background: var(--surface-2);
  }

  /* 让分组不生成盒子，子元素直接作为网格项 */
  .pt-grid--list .pt-card__top,
  .pt-grid--list .pt-card__meta {
    display: contents;
  }

  .pt-grid--list .pt-card__icon {
    grid-column: 1;
    width: 48px;
    height: 48px;
  }

  .pt-grid--list .pt-card__icon img {
    width: 36px;
    height: 36px;
  }

  .pt-grid--list .pt-card__identity {
    grid-column: 2;
  }

  .pt-grid--list .pt-card__pin {
    grid-column: 4;
    justify-self: center;
  }

  .pt-grid--list .pt-card__desc {
    display: block;
    grid-column: 3;
    min-width: 0;
    padding-right: 0;
    font-size: var(--text-xs);
    line-height: 1.5;
    color: var(--text-secondary);
    -webkit-line-clamp: 1;
    line-clamp: 1;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .pt-grid--list .pt-card__category {
    grid-column: 5;
    justify-self: start;
    font-size: var(--text-xs);
  }

  .pt-grid--list .pt-card__clicks {
    grid-column: 6;
    justify-self: end;
    margin-left: 0;
    font-size: var(--text-xs);
  }

  .pt-grid--list :global(.pt-card__go) {
    grid-column: 7;
    position: static;
    justify-self: center;
    opacity: 0.45;
  }

  .pt-grid--list .pt-card:hover :global(.pt-card__go) {
    opacity: 1;
    transform: none;
    color: var(--accent-500);
  }

  /* ---------- 大图卡片视图：只留大图标 + 名称 ---------- */
  /* 可调色值/尺寸全部收拢到这里，后续调外观只改这些变量 */
  .pt-grid--large {
    --tile-bg: transparent;
    --tile-bg-hover: color-mix(in srgb, var(--accent-500) 6%, transparent);
    /* 按压态：比 hover 再深一档，松手即回弹到 hover 或默认态 */
    --tile-bg-active: color-mix(in srgb, var(--accent-500) 13%, transparent);
    /* 默认态无可见边框：保留 1px 透明边框占位，避免 hover 时尺寸/行高跳动 */
    --tile-border: transparent;
    --tile-border-hover: color-mix(in srgb, var(--accent-500) 22%, transparent);
    /* 聚焦/按压描边更清晰，配合外圈光环 */
    --tile-border-focus: color-mix(in srgb, var(--accent-500) 46%, transparent);
    --tile-shadow-hover: none;
    --tile-radius: var(--radius-md);
    --tile-pad-y: 4px;
    --tile-pad-x: 4px;
    /* 图标盒跟随卡片内容区宽度（100%），用 aspect-ratio 保持正方形；图片占盒的 88% */
    --tile-icon-img: 88%;
    /* 间距：卡片之间、卡片内部各段、图标与名称之间（标题上方留白）；收紧后同屏多放一行 */
    --tile-gap: 4px;
    --tile-gap-inner: 4px;
    --tile-gap-title: 3px;
    /* 卡片宽度：PC 端放宽到 112px，列数由 auto-fill 自动决定，不再拉伸填满整行 */
    --tile-w: 112px;

    grid-template-columns: repeat(auto-fill, minmax(0, var(--tile-w)));
    justify-content: start;
    gap: var(--tile-gap);
  }

  .pt-grid--large .pt-card {
    align-items: center;
    justify-content: center;
    gap: var(--tile-gap-inner);
    padding: var(--tile-pad-y) var(--tile-pad-x);
    text-align: center;
    background: var(--tile-bg);
    border: 1px solid var(--tile-border);
    border-radius: var(--tile-radius);
  }

  /* 小方块不做位移动效、不加阴影，仅靠浅底色与描边变深体现 hover */
  .pt-grid--large .pt-card:hover {
    transform: none;
    background: var(--tile-bg-hover);
    border-color: var(--tile-border-hover);
    box-shadow: var(--tile-shadow-hover);
  }

  /* 获取焦点：Tab / 程序化聚焦时与 hover 同底色，另加一圈柔和光环，一眼看出焦点落在哪一格 */
  .pt-grid--large .pt-card:focus-visible {
    outline: none;
    background: var(--tile-bg-hover);
    border-color: var(--tile-border-focus);
    box-shadow: 0 0 0 2px color-mix(in srgb, var(--accent-500) 34%, transparent);
  }

  /* 点击按压：整格轻微下沉收缩、底色加深，松手立刻回弹 */
  .pt-grid--large .pt-card:active {
    transform: scale(0.955);
    background: var(--tile-bg-active);
    border-color: var(--tile-border-focus);
    box-shadow: none;
  }

  .pt-grid--large .pt-card::before {
    display: none;
  }

  .pt-grid--large .pt-card__top {
    grid-template-columns: minmax(0, 1fr);
    justify-items: center;
    gap: var(--tile-gap-title);
    width: 100%;
  }

  /* 图标容器占满卡片内容区宽度，aspect-ratio 保持正方形；图片用 contain 缩放，任何比例都不被裁切 */
  .pt-grid--large .pt-card__icon {
    width: 100%;
    height: auto;
    aspect-ratio: 1 / 1;
    border-radius: var(--radius-md);
    transition:
      transform var(--duration-base) var(--ease-out),
      border-color var(--duration-base) var(--ease-out),
      box-shadow var(--duration-base) var(--ease-out);
  }

  /* 图标盒单独做轻微上浮放大，格子本身不移动，避免整片网格抖动 */
  .pt-grid--large .pt-card:hover .pt-card__icon,
  .pt-grid--large .pt-card:focus-visible .pt-card__icon {
    transform: translateY(-1px) scale(1.04);
    border-color: color-mix(in srgb, var(--accent-500) 30%, var(--border));
    box-shadow: 0 3px 10px color-mix(in srgb, var(--accent-500) 15%, transparent);
  }

  /* 点击瞬间图标回缩，形成「按下去」的实感 */
  .pt-grid--large .pt-card:active .pt-card__icon {
    transform: scale(0.94);
    box-shadow: none;
  }

  .pt-grid--large .pt-card__icon img {
    width: var(--tile-icon-img);
    height: var(--tile-icon-img);
  }

  .pt-grid--large .pt-card__letter {
    font-size: 1.5rem;
    line-height: 1;
  }

  .pt-grid--large .pt-card__identity {
    align-items: center;
    gap: 0;
    width: 100%;
  }

  /* 名称居中、最多两行省略；预留两行高度，让同一行的图标在视觉上齐平 */
  .pt-grid--large .pt-card__title {
    width: 100%;
    min-height: calc(2 * 1.35em);
    /* 标题上下留白只由 --tile-gap-title 与卡片内边距决定，不再叠加默认行盒外边距 */
    margin: 0;
    padding-block: 0;
    text-align: center;
    font-size: var(--text-xs);
    line-height: 1.35;
    overflow-wrap: anywhere;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  /* 大图模式只看图标和名称：地址、描述、分类、点击量、置顶角标、跳转箭头一律隐藏 */
  .pt-grid--large .pt-card__address,
  .pt-grid--large .pt-card__pin,
  .pt-grid--large .pt-card__desc,
  .pt-grid--large .pt-card__meta,
  .pt-grid--large :global(.pt-card__go) {
    display: none;
  }

  /* 关闭动效偏好下：只保留颜色变化，去掉缩放与上浮位移 */
  @media (prefers-reduced-motion: reduce) {
    .pt-grid--large .pt-card:active,
    .pt-grid--large .pt-card:hover .pt-card__icon,
    .pt-grid--large .pt-card:focus-visible .pt-card__icon,
    .pt-grid--large .pt-card:active .pt-card__icon {
      transform: none;
    }
  }

  /* ---------- 页脚 ---------- */
  .pt-footer {
    flex: 0 0 auto;
    border-top: 1px solid var(--border);
    background: var(--surface);
  }

  .pt-footer__inner {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    width: 100%;
    max-width: var(--container-max);
    margin-inline: auto;
    padding: var(--space-4) var(--space-6);
    font-size: var(--text-xs);
    color: var(--text-muted);
  }

  .pt-footer__meta {
    display: inline-flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
  }

  .pt-footer a {
    color: var(--text-secondary);
  }

  .pt-footer a:hover {
    color: var(--accent-text);
  }

   /* ---------- 响应式 ---------- */
  @media (max-width: 960px) {
    .pt-main {
      padding: var(--space-2) var(--space-4) 0;
    }

    .pt-scroll {
      margin-inline: calc(var(--space-4) * -1);
      padding: var(--space-1) var(--space-4) var(--space-8);
    }

    .pt-topbar__inner {
      padding-inline: var(--space-4);
    }

    .pt-hero__inner {
      padding: 12px var(--space-4) 10px;
    }

    .pt-grid {
      grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
    }

    /* 大图卡片：宽度固定，列数交给 auto-fill，不做等分拉伸 */
    .pt-grid--large {
      grid-template-columns: repeat(auto-fill, minmax(0, var(--tile-w)));
    }
  }

  @media (max-width: 640px) {
    /* 顶栏压缩：60px → 46px，品牌标记与操作按钮同步缩小，给站点区让出高度 */
    .pt-topbar__inner {
      height: 46px;
      gap: var(--space-2);
      padding-inline: var(--space-3);
    }

    .pt-brand {
      gap: var(--space-2);
    }

    .pt-brand__mark {
      width: 26px;
      height: 26px;
      border-radius: var(--radius-sm);
    }

    .pt-brand__name {
      font-size: var(--text-xs);
    }

    .pt-brand__sub {
      display: none;
    }

    .pt-iconbtn {
      width: 30px;
      height: 30px;
    }

    /* 主体与 Hero：上下留白收到最小，首屏高度全部让给站点卡片 */
    .pt-main {
      padding: var(--space-1) var(--space-3) 0;
    }

    .pt-scroll {
      margin-inline: calc(var(--space-3) * -1);
      padding: 0 var(--space-3) var(--space-5);
    }

    .pt-hero {
      margin-top: var(--space-1);
      border-radius: var(--radius-lg);
    }

    .pt-hero__inner {
      padding: 8px var(--space-3) 8px;
    }

    .pt-hero__title {
      margin-top: 0;
      font-size: 1.35rem;
    }

    .pt-hero__desc {
      margin-top: 3px;
      font-size: var(--text-2xs);
      line-height: 1.45;
    }

    /* 搜索框：46px → 38px，内外边距同步收紧 */
    .pt-search {
      height: 38px;
      margin-top: var(--space-2);
      padding: 0 var(--space-3);
      gap: var(--space-2);
      border-radius: var(--radius-lg);
    }

    .pt-search__input {
      font-size: var(--text-sm);
    }

    .pt-search__keys {
      display: none;
    }

    /* 统计条：更薄的一行，不挤压卡片区 */
    .pt-stats {
      width: 100%;
      margin-top: var(--space-2);
      padding: 2px;
      border-radius: var(--radius-md);
    }

    .pt-stat {
      flex: 1;
      min-width: 0;
      padding: 2px var(--space-2);
    }

    .pt-stat dt {
      font-size: 10px;
    }

    .pt-stat dd {
      font-size: var(--text-md);
    }

    /* 分类栏：上下间距与胶囊高度一起压缩 */
    .pt-toolbar {
      align-items: center;
      gap: var(--space-2);
      margin: var(--space-2) 0;
    }

    .pt-chip {
      height: 26px;
      padding: 0 var(--space-2);
      gap: 4px;
      font-size: var(--text-2xs);
    }

    .pt-chip__count {
      min-width: 16px;
      height: 16px;
      padding: 0 4px;
      font-size: 10px;
    }

    .pt-chips {
      flex-wrap: nowrap;
      width: 100%;
      overflow-x: auto;
      padding-bottom: 0;
      scrollbar-width: none;
    }

    .pt-chips::-webkit-scrollbar {
      display: none;
    }

    .pt-toolbar__meta {
      width: 100%;
      gap: var(--space-2);
      justify-content: space-between;
      margin-left: 0;
    }

    .pt-sort {
      height: 28px;
      padding: 0 4px 0 8px;
    }

    .pt-sort__select {
      height: 22px;
    }

    .pt-view {
      padding: 2px;
    }

    .pt-view__btn {
      height: 24px;
      padding: 0 8px;
      font-size: var(--text-2xs);
    }

    /* 移动端一屏尽量多放站点：双列 + 紧凑卡片（原来是单列一屏一个） */
    .pt-grid,
    .pt-skeleton {
      grid-template-columns: repeat(2, minmax(0, 1fr));
      gap: var(--space-2);
    }

    /* 列表模式用分隔线分行，不再叠加网格间隙，省下的竖向空间留给站点 */
    .pt-grid--list {
      gap: 0;
    }

    /* 大图卡片：更窄的固定卡宽 + 更小内边距，列数由 auto-fill 决定 */
    .pt-grid--large {
      /* 上下内边距 4px→2px、图标与名称间距 3px→2px：手机上一屏多挤出一行站点 */
      --tile-pad-y: 2px;
      --tile-pad-x: 2px;
      /* 图标盒仍为 100% 内容区宽度 + 正方形比例，图片同样占盒 88% */
      --tile-gap: 2px;
      --tile-gap-inner: 1px;
      --tile-gap-title: 0px;
      --tile-w: 88px;

      grid-template-columns: repeat(auto-fill, minmax(0, var(--tile-w)));
      justify-content: start;
      gap: var(--tile-gap);
    }

    .pt-grid--large .pt-card__letter {
      font-size: var(--text-lg);
    }

    /* 手机上站点名收成一行，图标格子对齐更整齐、每屏多放一整行 */
    .pt-grid--large .pt-card__title {
      display: block;
      /* 桌面端为对齐预留了 2.7em 两行高度，手机上收回单行高度 */
      min-height: 0;
      font-size: var(--text-2xs);
      line-height: 1.25;
      white-space: nowrap;
      overflow: hidden;
      text-overflow: ellipsis;
      -webkit-line-clamp: 1;
      line-clamp: 1;
    }

    .pt-card {
      gap: 5px;
      padding: 8px;
      min-height: 0;
    }

    .pt-card__top {
      grid-template-columns: 32px minmax(0, 1fr) auto;
      gap: 7px;
    }

    .pt-card__icon {
      width: 32px;
      height: 32px;
      border-radius: var(--radius-sm);
    }

    .pt-card__icon img {
      width: 26px;
      height: 26px;
    }

    .pt-card__letter {
      font-size: var(--text-md);
    }

    .pt-card__title {
      font-size: var(--text-sm);
    }

    .pt-card__address {
      font-size: 11px;
    }

    .pt-card__desc {
      font-size: var(--text-2xs);
      line-height: 1.45;
      -webkit-line-clamp: 1;
      line-clamp: 1;
    }

    /* 网格模式省掉底部统计条，换取更高密度 */
    .pt-grid:not(.pt-grid--list) .pt-card__meta {
      display: none;
    }

    .pt-skeleton-card {
      min-height: 0;
      padding: 10px;
    }

    /* 列表模式：保留描述列，隐藏分类/次数等次要列 */
    /* 行高由 48px 图标 + 8px 内边距压到 30px 图标 + 3px 内边距，一屏多显示数行 */
    .pt-grid--list .pt-card {
      grid-template-columns: 30px minmax(0, 0.9fr) minmax(0, 1.1fr) 16px;
      gap: 7px;
      min-height: 0;
      padding: 3px 8px;
    }

    .pt-grid--list .pt-card__icon {
      width: 30px;
      height: 30px;
      border-radius: var(--radius-sm);
    }

    .pt-grid--list .pt-card__icon img {
      width: 24px;
      height: 24px;
    }

    /* 标题与地址两行之间不再额外留白，靠字号层级区分即可 */
    .pt-grid--list .pt-card__identity {
      gap: 1px;
    }

    .pt-grid--list .pt-card__title {
      font-size: var(--text-xs);
      line-height: 1.3;
    }

    .pt-grid--list .pt-card__address {
      font-size: 10px;
      line-height: 1.25;
    }

    .pt-grid--list .pt-card__desc {
      grid-column: 3;
    }

    .pt-grid--list .pt-card__pin,
    .pt-grid--list .pt-card__category,
    .pt-grid--list .pt-card__clicks {
      display: none;
    }

    .pt-grid--list :global(.pt-card__go) {
      grid-column: 4;
    }

    .pt-footer__inner {
      flex-direction: column;
      align-items: flex-start;
      padding-inline: var(--space-4);
    }
  }
</style>
