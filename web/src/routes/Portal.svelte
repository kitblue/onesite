<script lang="ts">
  import { onMount } from 'svelte';
  import Icon from '$lib/components/Icon.svelte';
  import Skeleton from '$lib/components/Skeleton.svelte';
  import EmptyState from '$lib/components/EmptyState.svelte';
  import { api, ApiError } from '$lib/api';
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
  import builtinQr from '$lib/assets/donation_qr.webp';

  type FilterKey = 'all' | 'pinned' | `cat:${number}`;
  /** 站点排序方式：站点多了以后默认顺序不够用。 */
  type SortKey = 'default' | 'hot' | 'new' | 'name';

  let payload = $state<BootstrapPayload | null>(null);
  let loading = $state(true);
  let loadError = $state('');
  let keyword = $state('');
  let activeFilter = $state<FilterKey>('all');
  let searchResults = $state<Site[] | null>(null);
  let searching = $state(false);
  let themeMode = $state<ThemeMode>('auto');
  let colorMode = $state<ColorMode>('light');
  let viewMode = $state<'grid' | 'list'>('grid');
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

  // ── 打赏弹层：固定展示内置收款码，不读取后台配置 ─────────────────
  let donationOpen = $state(false);
  /** 收款码大图；点开弹层图片后叠一层全屏视图，方便手机凑近扫。 */
  let donationZoom = $state(false);
  /** 收款码加载状态：加载中/失败时给出文字提示，避免弹层出现空白。 */
  let donationImgState = $state<'loading' | 'ready' | 'error'>('loading');
  /** 加载失败后的重试计数，用于给图片地址追加随机参数击穿缓存。 */
  let donationRetry = $state(0);

  /** 收款码地址：内置图片，加载失败时追加重试参数，正常情况恒为 0。 */
  const donationQrSrc = $derived(`${builtinQr}?r=${donationRetry}`);

  /** 点图放大；若上次加载失败则先重试加载，不直接放大空白图。 */
  function zoomDonation(): void {
    if (donationImgState === 'error') {
      donationImgState = 'loading';
      donationRetry += 1;
      return;
    }
    donationZoom = true;
  }

  function openDonation(): void {
    donationZoom = false;
    donationImgState = 'loading';
    donationOpen = true;
  }

  function closeDonation(): void {
    donationZoom = false;
    donationOpen = false;
  }

  function handleGlobalKey(event: KeyboardEvent): void {
    const target = event.target as HTMLElement | null;
    const typing =
      !!target &&
      (target.tagName === 'INPUT' ||
        target.tagName === 'TEXTAREA' ||
        target.tagName === 'SELECT' ||
        target.isContentEditable);

    if (event.key === 'Escape' && donationOpen) {
      event.preventDefault();
      // 先关大图，再关弹层，避免一次 Escape 直接退出整个打赏层
      if (donationZoom) {
        donationZoom = false;
        return;
      }
      closeDonation();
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

  onMount(() => {
    themeMode = getThemeMode();
    colorMode = (document.documentElement.dataset.colorMode === 'dark' ? 'dark' : 'light') as ColorMode;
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
      <a class="pt-brand" href="/" aria-label={`${settings?.site_name || 'OneSite'} 首页`}>
        <span class="pt-brand__mark" aria-hidden="true">OS</span>
        <span class="pt-brand__text">
          <span class="pt-brand__name">{settings?.site_name || 'OneSite'}</span>
          <span class="pt-brand__sub">站点工作台</span>
        </span>
      </a>

      <div class="pt-topbar__actions">
        <button
          type="button"
          class="pt-donate"
          aria-label="打赏支持"
          title="打赏支持"
          onclick={openDonation}
        >
          <Icon name="star" size={15} />
          <span>打赏</span>
        </button>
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
          class="pt-admin"
          href="/admin"
          onclick={(event) => {
            event.preventDefault();
            navigate('/admin');
          }}
        >
          <Icon name="sliders" size={15} />
          <span>管理后台</span>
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
        <p class="pt-hero__eyebrow">
          <span class="pt-hero__dot" aria-hidden="true"></span>
          {settings?.site_name || 'OneSite'} · 站点导航
        </p>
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
            onclick={() => (viewMode = 'grid')}
          >
            <Icon name="grid" size={14} />
            <span>网格</span>
          </button>
          <button
            type="button"
            class="pt-view__btn"
            aria-pressed={viewMode === 'list'}
            onclick={() => (viewMode = 'list')}
          >
            <Icon name="menu" size={14} />
            <span>列表</span>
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
              <ul class={viewMode === 'list' ? 'pt-grid pt-grid--list' : 'pt-grid'}>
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
          class={viewMode === 'list' ? 'pt-grid pt-grid--list' : 'pt-grid'}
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
          href="/admin"
          onclick={(event) => {
            event.preventDefault();
            navigate('/admin');
          }}>管理后台</a
        >
      </p>
    </div>
  </footer>

  {#if donationOpen}
    <div
      class="pt-donate-mask"
      role="presentation"
      onclick={(event) => {
        if (event.target === event.currentTarget) closeDonation();
      }}
    >
      <div class="pt-donate-card" role="dialog" aria-modal="true" aria-labelledby="pt-donate-title">
        <button type="button" class="pt-donate-card__close" aria-label="关闭" onclick={closeDonation}>
          <Icon name="close" size={16} />
        </button>
        <h2 class="pt-donate-card__title" id="pt-donate-title">打赏支持</h2>
        <p class="pt-donate-card__desc">如果这个项目帮到了你，欢迎扫码请我喝杯咖啡。</p>
        <button
          type="button"
          class="pt-donate-card__qrwrap"
          aria-label="查看收款码大图"
          title="点击查看大图"
          onclick={zoomDonation}
        >
          <img
            class="pt-donate-card__qr"
            src={donationQrSrc}
            alt="打赏收款码"
            decoding="async"
            onload={() => (donationImgState = 'ready')}
            onerror={() => (donationImgState = 'error')}
          />
          {#if donationImgState !== 'ready'}
            <span class="pt-donate-card__qrstate" role="status">
              {donationImgState === 'error' ? '收款码加载失败，点此重试' : '收款码加载中…'}
            </span>
          {/if}
        </button>
        <p class="pt-donate-card__hint">点击图片可放大 · 微信扫一扫，感谢你的支持</p>
      </div>
    </div>
    {#if donationZoom}
      <div
        class="pt-donate-zoom"
        role="presentation"
        onclick={() => (donationZoom = false)}
        ondblclick={() => (donationZoom = false)}
      >
        <img class="pt-donate-zoom__img" src={donationQrSrc} alt="打赏收款码大图" />
        <p class="pt-donate-zoom__hint">点击任意处或按 Esc 关闭</p>
      </div>
    {/if}
  {/if}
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
    border-radius: var(--radius-md);
    background: var(--accent-gradient);
    color: var(--accent-contrast);
    font-size: var(--text-2xs);
    font-weight: var(--weight-bold);
    letter-spacing: var(--tracking-wide);
    box-shadow: var(--shadow-accent);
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

  .pt-admin {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    height: 36px;
    padding: 0 var(--space-4);
    border-radius: var(--radius-md);
    background: var(--accent-600);
    color: var(--accent-contrast);
    font-size: var(--text-xs);
    font-weight: var(--weight-medium);
    box-shadow: var(--shadow-sm);
    transition:
      background-color var(--duration-fast) var(--ease-out),
      box-shadow var(--duration-fast) var(--ease-out);
  }

  .pt-admin:hover {
    background: var(--accent-700);
    color: var(--accent-contrast);
    box-shadow: var(--shadow-accent);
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

  .pt-hero__eyebrow {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    padding: 5px 12px;
    border: 1px solid var(--accent-line);
    border-radius: var(--radius-pill);
    background: var(--accent-soft);
    color: var(--accent-text);
    font-size: var(--text-2xs);
    font-weight: var(--weight-semibold);
    letter-spacing: var(--tracking-wide);
  }

  .pt-hero__dot {
    width: 6px;
    height: 6px;
    border-radius: var(--radius-circle);
    background: var(--accent-500);
    box-shadow: 0 0 0 3px var(--accent-wash);
  }

  .pt-hero__title {
    margin-top: var(--space-2);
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
    gap: var(--space-2);
    width: 100%;
    height: 100%;
    padding: var(--space-4);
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
    grid-template-columns: 64px minmax(0, 1fr) auto;
    align-items: center;
    gap: var(--space-3);
    min-width: 0;
  }

  .pt-card__icon {
    display: grid;
    place-items: center;
    width: 64px;
    height: 64px;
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
    width: 52px;
    height: 52px;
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
    padding-right: var(--space-5);
    font-size: var(--text-xs);
    line-height: 1.55;
    color: var(--text-secondary);
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  .pt-card__meta {
    position: relative;
    z-index: 1;
    display: flex;
    align-items: center;
    gap: var(--space-2);
    margin-top: auto;
    padding-top: var(--space-2);
    padding-right: var(--space-5);
    border-top: 1px solid var(--divider);
    font-size: var(--text-2xs);
    color: var(--text-muted);
    white-space: nowrap;
  }

  .pt-card__category {
    padding: 2px var(--space-2);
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
    right: var(--space-3);
    bottom: var(--space-3);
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

  /* ---------- 打赏入口与弹层 ---------- */
  .pt-donate {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 32px;
    padding: 0 12px;
    border: 1px solid color-mix(in srgb, var(--accent) 34%, var(--border));
    border-radius: var(--radius-full, 999px);
    background: color-mix(in srgb, var(--accent) 10%, transparent);
    color: var(--accent-text);
    font-size: var(--text-xs);
    font-weight: var(--weight-medium);
    cursor: pointer;
    transition: background 0.16s ease, border-color 0.16s ease;
  }

  .pt-donate:hover {
    background: color-mix(in srgb, var(--accent) 18%, transparent);
    border-color: color-mix(in srgb, var(--accent) 52%, var(--border));
  }

  .pt-donate-mask {
    position: fixed;
    inset: 0;
    z-index: var(--z-modal, 1000);
    display: grid;
    place-items: center;
    padding: var(--space-6);
    background: rgba(15, 23, 42, 0.46);
    backdrop-filter: blur(3px);
    -webkit-backdrop-filter: blur(3px);
  }

  .pt-donate-card {
    max-width: min(720px, 96vw);
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-3);
    /* 弹窗整体放大：给整幅收款码原图留足空间，不再靠裁图凑方形 */
    width: min(720px, 100%);
    max-height: calc(100dvh - 32px);
    padding: 24px 24px 20px;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg, 16px);
    background: var(--surface);
    box-shadow: var(--shadow-lg, 0 24px 60px rgba(15, 23, 42, 0.24));
    text-align: center;
    overflow-y: auto;
  }

  .pt-donate-card__close {
    position: absolute;
    top: 10px;
    right: 10px;
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    border: none;
    border-radius: 50%;
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
  }

  .pt-donate-card__close:hover {
    background: color-mix(in srgb, var(--text) 8%, transparent);
    color: var(--text);
  }

  .pt-donate-card__title {
    margin: 0;
    font-size: var(--text-lg, 17px);
    font-weight: var(--weight-bold);
    color: var(--text);
  }

  .pt-donate-card__desc {
    margin: 0;
    font-size: var(--text-xs);
    line-height: 1.6;
    color: var(--text-secondary);
  }

  .pt-donate-card__qrwrap {
    place-items: center;
    position: relative;
    display: grid;
    /* 图片按原始比例整幅显示，容器不再限定方形或固定宽度 */
    width: 100%;
    max-width: none;
    padding: 0;
    border: 1px solid color-mix(in srgb, var(--text) 10%, var(--border));
    border-radius: var(--radius-md, 10px);
    background: #fff;
    cursor: zoom-in;
    overflow: hidden;
  }

  .pt-donate-card__qrwrap:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 3px;
  }

  .pt-donate-card__qr {
    object-fit: contain;
    max-height: calc(100dvh - 210px);
    display: block;
    width: 100%;
    height: auto;
    border-radius: inherit;
    background: #fff;
  }

  .pt-donate-card__qrstate {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    padding: 8px;
    font-size: var(--text-2xs, 11px);
    line-height: 1.5;
    color: var(--text-muted);
    background: color-mix(in srgb, var(--text) 4%, #fff);
  }

  .pt-donate-card__hint {
    margin: 0;
    font-size: var(--text-2xs, 11px);
    color: var(--text-muted);
  }

  /* 点开的大图：铺满视口，手机上可再双指放大 */
  .pt-donate-zoom {
    position: fixed;
    inset: 0;
    z-index: calc(var(--z-modal, 1000) + 1);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 12px;
    padding: 16px;
    background: rgba(15, 23, 42, 0.86);
    backdrop-filter: blur(2px);
    -webkit-backdrop-filter: blur(2px);
    cursor: zoom-out;
  }

  .pt-donate-zoom__img {
    object-fit: contain;
    width: auto;
    max-width: min(1200px, 96vw);
    max-height: min(88dvh, 1100px);
    height: auto;
    border-radius: 12px;
    background: #fff;
    box-shadow: 0 18px 48px rgba(0, 0, 0, 0.38);
  }

  .pt-donate-zoom__hint {
    margin: 0;
    font-size: var(--text-2xs, 11px);
    color: rgba(255, 255, 255, 0.82);
  }

  /* ---------- 打赏弹层移动端适配：小屏更大比例、贴边更少留白 ---------- */
  @media (max-width: 480px) {
    .pt-donate-mask {
      padding: var(--space-3);
    }

    .pt-donate-card {
      gap: 8px;
      padding: 22px 16px 16px;
    }

    .pt-donate-card {
      width: 100%;
      gap: var(--space-2);
    }

    .pt-donate-card__qr {
      max-height: calc(100dvh - 190px);
    }

    .pt-donate-zoom__img {
      max-width: 94vw;
      max-height: 80dvh;
    }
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
      padding: 16px var(--space-5) 12px;
    }

    .pt-grid {
      grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
    }
  }

  @media (max-width: 640px) {
    .pt-topbar__inner {
      padding-inline: var(--space-3);
    }

    .pt-brand__sub {
      display: none;
    }

    .pt-admin span {
      display: none;
    }

    .pt-admin {
      width: 36px;
      padding: 0;
      justify-content: center;
    }

    .pt-main {
      padding: var(--space-2) var(--space-3) 0;
    }

    .pt-scroll {
      margin-inline: calc(var(--space-3) * -1);
      padding: var(--space-1) var(--space-3) var(--space-6);
    }

    .pt-hero {
      border-radius: var(--radius-xl);
    }

    .pt-hero__inner {
      padding: 14px var(--space-4) 10px;
    }

    .pt-hero__title {
      font-size: 1.65rem;
    }

    .pt-hero__desc {
      font-size: var(--text-sm);
    }

    .pt-search {
      height: 46px;
      margin-top: var(--space-3);
      border-radius: var(--radius-lg);
    }

    .pt-search__keys {
      display: none;
    }

    .pt-stats {
      width: 100%;
      margin-top: var(--space-3);
    }

    .pt-stat {
      flex: 1;
      min-width: 0;
      padding: 4px var(--space-2);
    }

    .pt-stat dd {
      font-size: var(--text-lg);
    }

    .pt-toolbar {
      align-items: flex-start;
      gap: var(--space-3);
    }

    .pt-chips {
      flex-wrap: nowrap;
      width: 100%;
      overflow-x: auto;
      padding-bottom: 2px;
      scrollbar-width: none;
    }

    .pt-chips::-webkit-scrollbar {
      display: none;
    }

    .pt-toolbar__meta {
      width: 100%;
      justify-content: space-between;
      margin-left: 0;
    }

    /* 移动端一屏尽量多放站点：双列 + 紧凑卡片（原来是单列一屏一个） */
    .pt-grid,
    .pt-skeleton {
      grid-template-columns: repeat(2, minmax(0, 1fr));
      gap: var(--space-2);
    }

    .pt-card {
      gap: 6px;
      padding: 10px;
      min-height: 0;
    }

    .pt-card__top {
      grid-template-columns: 36px minmax(0, 1fr) auto;
      gap: 8px;
    }

    .pt-card__icon {
      width: 36px;
      height: 36px;
      border-radius: var(--radius-sm);
    }

    .pt-card__icon img {
      width: 28px;
      height: 28px;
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
    .pt-grid--list .pt-card {
      grid-template-columns: 34px minmax(0, 0.9fr) minmax(0, 1.1fr) 18px;
      gap: 8px;
      padding: 8px 10px;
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
