<script lang="ts">
  import { onMount } from 'svelte';
  import Icon from '$lib/components/Icon.svelte';
  import Skeleton from '$lib/components/Skeleton.svelte';
  import EmptyState from '$lib/components/EmptyState.svelte';
  import { api, ApiError } from '$lib/api';
  import type { BootstrapPayload, Site } from '$lib/types';
  import { iconPaths, type IconName } from '$lib/icons';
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

  type FilterKey = 'all' | 'pinned' | `cat:${number}`;

  let payload = $state<BootstrapPayload | null>(null);
  let loading = $state(true);
  let loadError = $state('');
  let keyword = $state('');
  let activeFilter = $state<FilterKey>('all');
  let searchResults = $state<Site[] | null>(null);
  let searching = $state(false);
  let themeMode = $state<ThemeMode>('auto');
  let colorMode = $state<ColorMode>('light');
  let searchEl = $state<HTMLInputElement | null>(null);
  let gridEl = $state<HTMLUListElement | null>(null);

  const settings = $derived(payload?.settings ?? null);
  const stats = $derived(
    payload?.stats ?? { total_sites: 0, total_clicks: 0, today_clicks: 0 }
  );
  const categories = $derived(payload?.categories ?? []);
  const allSites = $derived(payload?.sites ?? []);
  const pinnedCount = $derived(allSites.filter((site) => site.is_pinned).length);

  const filteredSites = $derived.by((): Site[] => {
    if (searchResults) return searchResults;
    if (activeFilter === 'all') return allSites;
    if (activeFilter === 'pinned') return allSites.filter((site) => site.is_pinned);
    const categoryId = Number(activeFilter.slice(4));
    return allSites.filter((site) => site.category_id === categoryId);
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
    if (site.slug) return `/s/${site.slug}/`;
    try {
      const url = new URL(site.url, window.location.href);
      const path = url.pathname.replace(/\/+$/, '') || '/';
      return `${url.host}${path === '/' ? '' : path}` || site.url;
    } catch {
      return site.url;
    }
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
    // 同步打开，避免 await 后触发浏览器弹窗拦截
    const win = window.open(site.url, '_blank', 'noopener,noreferrer');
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

  function handleGlobalKey(event: KeyboardEvent): void {
    const target = event.target as HTMLElement | null;
    const typing =
      !!target &&
      (target.tagName === 'INPUT' ||
        target.tagName === 'TEXTAREA' ||
        target.tagName === 'SELECT' ||
        target.isContentEditable);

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
      gridEl?.querySelectorAll<HTMLAnchorElement>('a.site-card') ?? []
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

<header class="topbar">
  <div class="container topbar__inner">
    <a
      class="brand"
      href="/"
      onclick={(event) => {
        event.preventDefault();
        if (keyword) clearSearch();
        navigate('/');
      }}
    >
      <span class="brand__mark" aria-hidden="true">
        <svg viewBox="0 0 32 32" width="30" height="30" role="presentation">
          <rect x="2" y="2" width="28" height="28" rx="9" fill="url(#brandGradient)" />
          <path
            d="M11 22V10.5l10 11V10.5"
            fill="none"
            stroke="#fff"
            stroke-width="2.25"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
          <defs>
            <linearGradient id="brandGradient" x1="0" y1="0" x2="32" y2="32">
              <stop offset="0%" stop-color="var(--accent-500)" />
              <stop offset="100%" stop-color="var(--accent-700)" />
            </linearGradient>
          </defs>
        </svg>
      </span>
      <span class="brand__text">
        <span class="brand__name">{settings?.site_name || 'OneSite'}</span>
        <span class="brand__sub">站点导航</span>
      </span>
    </a>

    <div class="searchbox">
      <Icon name="search" size={18} cssClass="searchbox__icon" />
      <input
        class="searchbox__input"
        type="search"
        placeholder="搜索站点名称、描述或域名"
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
          if (event.key === 'Enter' && filteredSites.length > 0) {
            openSite(filteredSites[0]);
          }
        }}
      />
      {#if keyword}
        <button
          type="button"
          class="searchbox__clear"
          aria-label="清除搜索"
          onclick={clearSearch}
        >
          <Icon name="close" size={14} />
        </button>
      {:else}
        <span class="searchbox__keys" aria-hidden="true">
          <kbd>/</kbd>
          <kbd>Ctrl</kbd><kbd>K</kbd>
        </span>
      {/if}
    </div>

    <div class="topbar__actions">
      <button
        type="button"
        class="os-btn os-btn--ghost os-btn--icon"
        aria-label={colorMode === 'dark' ? '切换到明亮主题' : '切换到暗黑主题'}
        title={themeMode === 'auto' ? '主题：跟随系统（点击切换）' : '切换主题'}
        onclick={cycleTheme}
      >
        <Icon name={colorMode === 'dark' ? 'sun' : 'moon'} size={18} />
      </button>
      <a
        class="os-btn os-btn--secondary os-btn--sm admin-link"
        href="/admin"
        onclick={(event) => {
          event.preventDefault();
          navigate('/admin');
        }}
      >
        <Icon name="sliders" size={16} />
        <span>后台</span>
      </a>
    </div>
  </div>
</header>

<main id="main" tabindex="-1">
  <section class="hero" aria-labelledby="hero-title">
    <div class="hero__glow" aria-hidden="true"></div>
    <div class="container hero__inner">
      <span class="hero__eyebrow">
        <span class="hero__pulse" aria-hidden="true"></span>
        自托管 · 一站直达
      </span>
      <h1 class="hero__title" id="hero-title">
        {settings?.site_name || 'OneSite'}
      </h1>
      <p class="hero__desc">
        {settings?.site_description || '把常用站点收进一个页面，自托管、可控、可迁移。'}
      </p>

      {#if loading}
        <div class="hero__stats">
          <Skeleton width="120px" height="54px" radius="var(--radius-lg)" count={3} />
        </div>
      {:else if settings?.show_stats !== false}
        <dl class="hero__stats">
          <div class="stat">
            <dt class="stat__label">收录站点</dt>
            <dd class="stat__value">{stats.total_sites}</dd>
          </div>
          <div class="stat">
            <dt class="stat__label">累计访问</dt>
            <dd class="stat__value">{stats.total_clicks}</dd>
          </div>
          <div class="stat">
            <dt class="stat__label">今日点击</dt>
            <dd class="stat__value">{stats.today_clicks}</dd>
          </div>
        </dl>
      {/if}
    </div>
  </section>

  {#if !loading && !loadError && categories.length > 0}
    <nav class="chips container" aria-label="按分类筛选">
      <button
        type="button"
        class="os-chip"
        aria-pressed={activeFilter === 'all' && !searchResults}
        onclick={() => {
          activeFilter = 'all';
          clearSearch();
        }}
      >
        <Icon name="grid" size={15} />
        <span>全部</span>
        <span class="os-chip__count">{allSites.length}</span>
      </button>

      <button
        type="button"
        class="os-chip"
        aria-pressed={activeFilter === 'pinned' && !searchResults}
        title="仅显示标记为置顶的站点"
        onclick={() => {
          activeFilter = 'pinned';
          clearSearch();
        }}
      >
        <Icon name="star" size={15} />
        <span>置顶</span>
        <span class="os-chip__count">{pinnedCount}</span>
      </button>

      {#each categories as category (category.id)}
        <button
          type="button"
          class="os-chip"
          aria-pressed={activeFilter === `cat:${category.id}` && !searchResults}
          onclick={() => {
            activeFilter = `cat:${category.id}`;
            clearSearch();
          }}
        >
          {#if categoryIcon(category.icon)}
            <Icon name={categoryIcon(category.icon) as IconName} size={15} />
          {:else}
            <Icon name="folder" size={15} />
          {/if}
          <span>{category.name}</span>
          <span class="os-chip__count">{category.site_count}</span>
        </button>
      {/each}
    </nav>
  {/if}

  <section class="sites container" aria-labelledby="sites-title">
    <div class="sites__head">
      <h2 class="sites__title" id="sites-title">
        {#if searchResults}
          搜索结果
        {:else if activeFilter === 'pinned'}
          常用站点
        {:else if activeFilter === 'all'}
          所有站点
        {:else}
          {categoryName(Number(activeFilter.slice(4)))}
        {/if}
      </h2>
      <p class="sites__count" aria-live="polite">
        {searching ? '检索中…' : resultLabel}
      </p>
    </div>

    {#if loading}
      <ul class="site-grid" aria-hidden="true">
        {#each Array(6) as _, index (index)}
          <li class="site-card site-card--skeleton">
            <div class="site-card__top">
              <Skeleton width="40px" height="40px" radius="var(--radius-md)" />
              <div class="site-card__identity">
                <Skeleton width="72%" height="0.95rem" />
                <Skeleton width="48%" height="0.7rem" />
              </div>
            </div>
            <Skeleton width="100%" height="0.75rem" />
            <div class="site-card__meta site-card__meta--skeleton">
              <Skeleton width="52px" height="1.1rem" radius="var(--radius-pill)" />
              <Skeleton width="64px" height="0.7rem" />
            </div>
          </li>
        {/each}
      </ul>
    {:else if loadError}
      <EmptyState
        icon="alert"
        title="门户数据加载失败"
        description={loadError}
      >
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
            <button
              type="button"
              class="os-btn os-btn--primary"
              onclick={() => navigate('/admin')}
            >
              <Icon name="plus" size={16} />
              去后台添加
            </button>
          {/snippet}
        </EmptyState>
      {/if}
    {:else}
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <ul class="site-grid" bind:this={gridEl} onkeydown={handleGridKey}>
        {#each filteredSites as site (site.id)}
          <li>
            <a
              class="site-card"
              href={site.url}
              target="_blank"
              rel="noopener noreferrer"
              onclick={(event) => {
                event.preventDefault();
                openSite(site);
              }}
            >
              <span class="site-card__top">
                <span class="site-card__icon">
                  {#if site.icon_url}
                    <img src={site.icon_url} alt="" width="28" height="28" loading="lazy" />
                  {:else}
                    <span class="site-card__letter" aria-hidden="true">{initialOf(site.title)}</span>
                  {/if}
                </span>
                <span class="site-card__identity">
                  <span class="site-card__title" title={site.title}>{site.title}</span>
                  <span class="site-card__address" title={site.url}>{siteAddress(site)}</span>
                </span>
                {#if site.is_pinned}
                  <span class="site-card__pin" title="常用站点">
                    <Icon name="star" size={13} label="常用站点" />
                  </span>
                {/if}
              </span>

              {#if site.description && site.description.trim()}
                <span class="site-card__desc" title={site.description}>
                  {site.description}
                </span>
              {/if}

              <span class="site-card__meta">
                <span class="site-card__category">
                  {categoryName(site.category_id ?? -1)}
                </span>
                <span class="site-card__clicks">{site.click_count} 次访问</span>
              </span>
              <Icon name="arrowRight" size={15} cssClass="site-card__arrow" />
            </a>
          </li>
        {/each}
      </ul>
    {/if}
  </section>
</main>


<footer class="footer">
  <div class="container footer__inner">
    <p class="footer__text">
      {settings?.footer || 'OneSite · 自托管站点导航'}
    </p>
    <p class="footer__meta">
      {#if settings?.icp}
        <span class="footer__icp">{settings.icp}</span>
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

<style>
  .topbar {
    position: sticky;
    top: 0;
    z-index: var(--z-sticky);
    background: color-mix(in srgb, var(--surface-glass) 92%, transparent);
    backdrop-filter: saturate(180%) blur(18px);
    border-bottom: 1px solid var(--border);
    box-shadow: 0 8px 24px -22px rgba(15, 23, 42, 0.45);
  }

  .topbar::after {
    content: '';
    position: absolute;
    inset: auto 0 -1px;
    height: 1px;
    background: linear-gradient(90deg, transparent, var(--accent-line), transparent);
    pointer-events: none;
  }

  .topbar__inner {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: var(--space-4);
    min-height: var(--topbar-h);
  }

  .brand {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3);
    color: var(--text);
    min-width: 0;
  }

  .brand__mark {
    display: grid;
    place-items: center;
    border-radius: var(--radius-md);
    box-shadow: var(--shadow-accent);
  }

  .brand__text {
    display: flex;
    flex-direction: column;
    line-height: 1.15;
    min-width: 0;
  }

  .brand__name {
    font-size: var(--text-md);
    font-weight: var(--weight-semibold);
    letter-spacing: var(--tracking-tight);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .brand__sub {
    font-size: var(--text-2xs);
    color: var(--text-muted);
    letter-spacing: var(--tracking-wide);
  }

  .searchbox {
    position: relative;
    display: flex;
    align-items: center;
    gap: var(--space-2);
    height: 44px;
    max-width: 520px;
    width: 100%;
    justify-self: center;
    padding: 0 var(--space-3) 0 var(--space-4);
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-pill);
    box-shadow: var(--shadow-sm), inset 0 1px 2px var(--hairline);
    transition:
      border-color var(--duration-fast) var(--ease-out),
      box-shadow var(--duration-fast) var(--ease-out),
      transform var(--duration-fast) var(--ease-out);
  }

  .searchbox:hover {
    border-color: var(--border-strong);
  }

  .searchbox:focus-within {
    border-color: var(--accent-500);
    box-shadow: var(--focus-ring), var(--shadow-sm);
    transform: translateY(-1px);
  }

  :global(.searchbox__icon) {
    color: var(--text-muted);
  }

  .searchbox__input {
    flex: 1;
    min-width: 0;
    border: none;
    background: transparent;
    outline: none;
    font-size: var(--text-sm);
    color: var(--text);
  }

  .searchbox__input::-webkit-search-cancel-button {
    display: none;
  }

  .searchbox__input::placeholder {
    color: var(--text-muted);
  }

  .searchbox__keys {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    color: var(--text-muted);
  }

  .searchbox__keys kbd {
    min-width: 20px;
    height: 20px;
    padding: 0 5px;
    display: inline-grid;
    place-items: center;
    font-family: var(--font-mono);
    font-size: var(--text-2xs);
    background: var(--surface-2);
    border: 1px solid var(--border);
    border-bottom-width: 2px;
    border-radius: var(--radius-xs);
  }

  .searchbox__clear {
    display: grid;
    place-items: center;
    width: 22px;
    height: 22px;
    border-radius: var(--radius-circle);
    color: var(--text-muted);
    background: var(--surface-2);
  }

  .searchbox__clear:hover {
    color: var(--text);
    background: var(--surface-3);
  }

  .topbar__actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .hero {
    position: relative;
    padding: var(--space-14) 0 var(--space-8);
    overflow: hidden;
    isolation: isolate;
  }

  .hero::before {
    content: '';
    position: absolute;
    inset: 0;
    background-image: var(--dot-grid);
    background-size: 22px 22px;
    mask-image: linear-gradient(to bottom, rgba(0, 0, 0, 0.55), transparent 78%);
    pointer-events: none;
    z-index: -1;
  }

  .hero__glow {
    position: absolute;
    inset: 0;
    background: var(--hero-glow);
    pointer-events: none;
    z-index: -1;
  }

  .hero__inner {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    gap: var(--space-3);
  }

  .hero__eyebrow {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    padding: 5px var(--space-3);
    border: 1px solid var(--accent-line);
    border-radius: var(--radius-pill);
    background: var(--accent-wash);
    color: var(--accent-text);
    font-size: var(--text-2xs);
    font-weight: var(--weight-medium);
    letter-spacing: var(--tracking-wide);
  }

  .hero__pulse {
    width: 6px;
    height: 6px;
    border-radius: var(--radius-circle);
    background: var(--accent-500);
    box-shadow: 0 0 0 4px var(--accent-soft);
  }

  .hero__title {
    font-size: var(--text-2xl);
    font-weight: var(--weight-bold);
    letter-spacing: -0.035em;
    text-wrap: balance;
  }

  .hero__desc {
    max-width: 52ch;
    color: var(--text-secondary);
    font-size: var(--text-base);
    text-wrap: balance;
  }

  .hero__stats {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: var(--space-1);
    margin: var(--space-4) 0 0;
    padding: var(--space-2);
    background: var(--surface-glass);
    border: 1px solid var(--border);
    border-radius: var(--radius-xl);
    box-shadow: var(--shadow-md);
    backdrop-filter: blur(12px);
  }

  .stat {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 3px;
    min-width: 124px;
    padding: var(--space-2) var(--space-5);
    border-radius: var(--radius-lg);
    transition: background var(--duration-fast) var(--ease-out);
  }

  .stat:hover {
    background: var(--surface-hover);
  }

  .stat:not(:last-child)::after {
    content: '';
    position: absolute;
    top: 18%;
    right: 0;
    bottom: 18%;
    width: 1px;
    background: var(--divider);
  }

  .stat__label {
    font-size: var(--text-2xs);
    color: var(--text-muted);
    letter-spacing: var(--tracking-wide);
  }

  .stat__value {
    margin: 0;
    font-size: var(--text-2xl);
    font-weight: var(--weight-semibold);
    font-variant-numeric: tabular-nums;
    letter-spacing: var(--tracking-tight);
    line-height: 1.15;
  }

  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    margin-bottom: var(--space-7);
  }

  .sites {
    padding-bottom: var(--space-10);
  }

  .sites__head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--space-4);
    margin-bottom: var(--space-4);
  }

  .sites__title {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    font-size: var(--text-lg);
  }

  .sites__title::before {
    content: '';
    width: 3px;
    height: 17px;
    border-radius: var(--radius-pill);
    background: var(--accent-gradient);
  }

  .sites__count {
    font-size: var(--text-xs);
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .site-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
    gap: var(--space-4);
  }

  .site-card {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    height: 100%;
    min-height: 118px;
    padding: var(--space-4);
    overflow: hidden;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-xs);
    color: var(--text);
    transition:
      transform var(--duration-base) var(--ease-out),
      border-color var(--duration-base) var(--ease-out),
      box-shadow var(--duration-base) var(--ease-out);
  }

  .site-card::before {
    content: '';
    position: absolute;
    inset: 0 0 auto;
    height: 2px;
    background: var(--accent-gradient);
    opacity: 0;
    transform: scaleX(0.4);
    transition: opacity var(--duration-base) var(--ease-out), transform var(--duration-base) var(--ease-out);
  }

  .site-card--skeleton {
    cursor: default;
  }

  .site-card:hover {
    transform: translateY(-3px);
    border-color: var(--card-hover-border);
    box-shadow: var(--shadow-lg);
  }

  .site-card:hover::before,
  .site-card:focus-visible::before {
    opacity: 1;
    transform: scaleX(1);
  }

  .site-card:focus-visible {
    outline: 2px solid var(--accent-500);
    outline-offset: 3px;
    transform: translateY(-3px);
    box-shadow: var(--shadow-lg);
  }

  .site-card__top {
    display: grid;
    grid-template-columns: 40px minmax(0, 1fr) auto;
    align-items: start;
    gap: var(--space-3);
    min-width: 0;
  }

  .site-card__icon {
    display: grid;
    place-items: center;
    width: 40px;
    height: 40px;
    border-radius: var(--radius-md);
    background: var(--surface-tint);
    border: 1px solid var(--accent-line);
    box-shadow: var(--shadow-xs);
    overflow: hidden;
  }

  .site-card__icon img {
    width: 26px;
    height: 26px;
    object-fit: contain;
  }

  .site-card__letter {
    font-size: var(--text-sm);
    font-weight: var(--weight-bold);
    color: var(--accent-text);
  }

  .site-card__identity {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }

  .site-card__title {
    font-size: var(--text-base);
    font-weight: var(--weight-semibold);
    line-height: 1.35;
    letter-spacing: var(--tracking-tight);
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  .site-card__address {
    font-family: var(--font-mono);
    font-size: var(--text-2xs);
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .site-card__pin {
    display: grid;
    place-items: center;
    width: 22px;
    height: 22px;
    border-radius: var(--radius-pill);
    color: var(--warning-600);
    background: var(--warning-soft);
  }

  .site-card__desc {
    margin-top: -2px;
    font-size: var(--text-xs);
    line-height: 1.5;
    color: var(--text-secondary);
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  .site-card__meta {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    margin-top: auto;
    padding-top: var(--space-3);
    padding-right: var(--space-5);
    border-top: 1px solid var(--hairline);
    font-size: var(--text-2xs);
    color: var(--text-muted);
    white-space: nowrap;
  }

  .site-card__meta--skeleton {
    padding-top: var(--space-3);
  }

  .site-card__category {
    padding: 2px 8px;
    border-radius: var(--radius-pill);
    background: var(--surface-2);
    color: var(--text-secondary);
  }

  .site-card__clicks {
    font-variant-numeric: tabular-nums;
  }

  :global(.site-card__arrow) {
    position: absolute;
    right: var(--space-4);
    bottom: var(--space-3);
    color: var(--accent-500);
    opacity: 0;
    transform: translateX(-6px);
    transition: opacity var(--duration-base) var(--ease-out), transform var(--duration-base) var(--ease-out);
  }

  .site-card:hover :global(.site-card__arrow),
  .site-card:focus-visible :global(.site-card__arrow) {
    opacity: 1;
    transform: translateX(0);
  }

  .site-grid > li {
    display: flex;
    flex-direction: column;
  }

  .footer {
    position: relative;
    border-top: 1px solid var(--border);
    padding: var(--space-6) 0 var(--space-8);
    background: var(--bg-elevated);
  }

  .footer::before {
    content: '';
    position: absolute;
    inset: -1px 0 auto;
    height: 1px;
    background: linear-gradient(90deg, transparent, var(--accent-line), transparent);
  }

  .footer__inner {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    font-size: var(--text-xs);
    color: var(--text-muted);
  }

  .footer__meta {
    display: inline-flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
  }

  .footer a {
    color: var(--text-secondary);
  }

  .footer a:hover {
    color: var(--accent-text);
  }

  /* ---------- 响应式：640 / 960 / 1280 ---------- */
  @media (max-width: 960px) {
    .topbar__inner {
      grid-template-columns: auto 1fr;
      grid-template-areas:
        'brand actions'
        'search search';
      padding-block: var(--space-3);
      row-gap: var(--space-3);
    }

    .brand {
      grid-area: brand;
    }

    .searchbox {
      grid-area: search;
      max-width: none;
    }

    .topbar__actions {
      grid-area: actions;
    }

    .hero {
      padding-top: var(--space-8);
    }

    .site-grid {
      grid-template-columns: repeat(auto-fill, minmax(200px, 1fr));
      gap: var(--space-3);
    }
  }

  @media (max-width: 640px) {
    .brand__sub {
      display: none;
    }

    .hero__title {
      font-size: var(--text-xl);
    }

    .hero__desc {
      font-size: var(--text-sm);
    }

    .stat {
      flex: 1 1 30%;
      min-width: 0;
      align-items: center;
      padding: var(--space-2) var(--space-3);
    }

    .stat__value {
      font-size: var(--text-lg);
    }

    .chips {
      flex-wrap: nowrap;
      overflow-x: auto;
      padding-bottom: var(--space-2);
      scrollbar-width: none;
    }

    .chips::-webkit-scrollbar {
      display: none;
    }

    .os-chip {
      flex: none;
    }

    .site-grid {
      grid-template-columns: 1fr;
      gap: var(--space-3);
    }

    .site-card {
      padding: var(--space-4);
    }

    .searchbox__keys {
      display: none;
    }

    .sites__head {
      flex-direction: column;
      align-items: flex-start;
      gap: var(--space-1);
    }

    .admin-link span {
      display: none;
    }

    .admin-link {
      width: 38px;
      padding: 0;
    }
  }

  @media (min-width: 1280px) {
    .hero {
      padding: var(--space-16) 0 var(--space-10);
    }

    .hero__title {
      font-size: var(--text-4xl);
    }

    .site-grid {
      grid-template-columns: repeat(auto-fill, minmax(230px, 1fr));
      gap: var(--space-4);
    }
  }
</style>
