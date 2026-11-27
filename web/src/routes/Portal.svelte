<script lang="ts">
  import { onMount } from 'svelte';
  import Icon from '$lib/components/Icon.svelte';
  import Skeleton from '$lib/components/Skeleton.svelte';
  import EmptyState from '$lib/components/EmptyState.svelte';
  import Drawer from '$lib/components/Drawer.svelte';
  import { api, ApiError } from '$lib/api';
  import type { BootstrapPayload, Site } from '$lib/types';
  import { techGroups, techSummary } from '$lib/tech';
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
  let detailSite = $state<Site | null>(null);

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

  function hostOf(url: string): string {
    try {
      return new URL(url).host;
    } catch {
      return url;
    }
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
            <Skeleton width="44px" height="44px" radius="var(--radius-md)" />
            <Skeleton width="60%" height="1rem" />
            <Skeleton width="100%" height="0.75rem" />
            <Skeleton width="45%" height="0.75rem" />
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
              <span class="site-card__head">
                <span class="site-card__icon">
                  {#if site.icon_url}
                    <img src={site.icon_url} alt="" width="28" height="28" loading="lazy" />
                  {:else}
                    <span class="site-card__letter" aria-hidden="true">{initialOf(site.title)}</span>
                  {/if}
                </span>
                {#if site.is_pinned}
                  <span class="site-card__pin" title="常用站点">
                    <Icon name="star" size={14} label="常用站点" />
                  </span>
                {/if}
              </span>

              <span class="site-card__title">{site.title}</span>
              <span class="site-card__desc">
                {site.description || '暂无描述'}
              </span>
              <span class="site-card__meta">
                <span class="site-card__host">{hostOf(site.url)}</span>
                <Icon name="external" size={14} cssClass="site-card__ext" />
              </span>
            </a>
            <button
              class="site-card__techbar"
              type="button"
              aria-label={`查看 ${site.title} 的站点详情与技术信息`}
              onclick={(event) => {
                event.preventDefault();
                event.stopPropagation();
                detailSite = site;
              }}
            >
              <span class="site-card__tags">
                {#each techSummary(site) as tag}
                  <span class="site-card__tag">{tag}</span>
                {/each}
                {#if !techSummary(site).length}
                  <span class="site-card__tag site-card__tag--muted">未探测技术信息</span>
                {/if}
              </span>
              <span class="site-card__more">详情</span>
            </button>
          </li>
        {/each}
      </ul>
    {/if}
  </section>
</main>

<Drawer open={detailSite !== null} title="站点详情" onclose={() => (detailSite = null)}>
  {#if detailSite}
    {@const site = detailSite}
    <div class="site-detail">
      <div class="site-detail__head">
        <span class="site-detail__icon">
          {#if site.icon_url}
            <img src={site.icon_url} alt="" width="36" height="36" loading="lazy" />
          {:else}
            <span class="site-detail__letter" aria-hidden="true">{initialOf(site.title)}</span>
          {/if}
        </span>
        <div class="site-detail__title">
          <h3>{site.title}</h3>
          <a class="site-detail__link" href={site.url} target="_blank" rel="noopener noreferrer">
            {hostOf(site.url)}
          </a>
        </div>
      </div>

      <p class="site-detail__desc">{site.description || '暂无描述'}</p>

      <dl class="site-detail__meta">
        <div>
          <dt>所属分类</dt>
          <dd>{site.category_id ? categoryName(site.category_id) : '未分类'}</dd>
        </div>
        <div>
          <dt>托管路径</dt>
          <dd>{site.slug ? `/s/${site.slug}` : '外链站点'}</dd>
        </div>
        <div>
          <dt>累计点击</dt>
          <dd>{site.click_count}</dd>
        </div>
        <div>
          <dt>添加时间</dt>
          <dd>{formatTime(site.created_at)}</dd>
        </div>
      </dl>

      <section class="site-detail__tech">
        <h4>技术信息</h4>
        {#if techGroups(site).length}
          <div class="site-detail__groups">
            {#each techGroups(site) as group}
              <div class="site-detail__group">
                <span class="site-detail__group-label">{group.label}</span>
                <div class="site-detail__tags">
                  {#each group.items as tag}
                    <span class="site-detail__tag" title={tag.evidence}>{tag.label}</span>
                  {/each}
                </div>
              </div>
            {/each}
          </div>
          <p class="site-detail__hint">标签由后端扫描站点目录得出，悬停可看判定依据。</p>
        {:else}
          <p class="site-detail__hint">
            暂未探测到技术信息。托管站点在导入时会自动扫描；也可以到后台打开该站点详情触发一次探测。
          </p>
        {/if}
      </section>
    </div>
  {/if}
  {#snippet footer()}
    {#if detailSite}
      <button class="os-btn os-btn--primary" type="button" onclick={() => openSite(detailSite!)}>
        打开站点
      </button>
    {/if}
  {/snippet}
</Drawer>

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
    background: color-mix(in srgb, var(--bg) 82%, transparent);
    backdrop-filter: saturate(180%) blur(14px);
    border-bottom: 1px solid var(--border);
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
    box-shadow: var(--shadow-xs);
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
    height: 40px;
    max-width: 520px;
    width: 100%;
    justify-self: center;
    padding: 0 var(--space-3);
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-pill);
    transition:
      border-color var(--duration-fast) var(--ease-out),
      box-shadow var(--duration-fast) var(--ease-out);
  }

  .searchbox:focus-within {
    border-color: var(--accent-text);
    box-shadow: 0 0 0 3px var(--accent-ring);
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
    padding: var(--space-12) 0 var(--space-8);
    overflow: hidden;
  }

  .hero__glow {
    position: absolute;
    inset: 0;
    background: var(--hero-glow);
    pointer-events: none;
  }

  .hero__inner {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    gap: var(--space-3);
  }

  .hero__title {
    font-size: var(--text-2xl);
    font-weight: var(--weight-bold);
  }

  .hero__desc {
    max-width: 56ch;
    color: var(--text-secondary);
    font-size: var(--text-base);
  }

  .hero__stats {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: var(--space-3);
    margin: var(--space-4) 0 0;
  }

  .stat {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 2px;
    min-width: 108px;
    padding: var(--space-3) var(--space-4);
    background: color-mix(in srgb, var(--surface) 88%, transparent);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-xs);
  }

  .stat__label {
    font-size: var(--text-2xs);
    color: var(--text-muted);
    letter-spacing: var(--tracking-wide);
  }

  .stat__value {
    margin: 0;
    font-size: var(--text-xl);
    font-weight: var(--weight-semibold);
    font-variant-numeric: tabular-nums;
    letter-spacing: var(--tracking-tight);
  }

  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    margin-bottom: var(--space-6);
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
    font-size: var(--text-lg);
  }

  .sites__count {
    font-size: var(--text-xs);
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .site-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(260px, 1fr));
    gap: var(--space-4);
  }

  .site-card {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    height: 100%;
    padding: var(--space-5);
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

  .site-card--skeleton {
    gap: var(--space-3);
    cursor: default;
  }

  .site-card:hover {
    transform: translateY(-3px);
    border-color: var(--card-hover-border);
    box-shadow: var(--shadow-md);
  }

  .site-card:focus-visible {
    outline: 2px solid var(--accent-500);
    outline-offset: 3px;
    transform: translateY(-3px);
    box-shadow: var(--shadow-md);
  }

  .site-card__head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--space-2);
  }

  .site-card__icon {
    display: grid;
    place-items: center;
    width: 44px;
    height: 44px;
    border-radius: var(--radius-md);
    background: var(--surface-2);
    border: 1px solid var(--border);
    overflow: hidden;
  }

  .site-card__icon img {
    width: 28px;
    height: 28px;
    object-fit: contain;
  }

  .site-card__letter {
    font-size: var(--text-md);
    font-weight: var(--weight-semibold);
    color: var(--accent-text);
  }

  .site-card__pin {
    color: var(--warning-500);
  }

  .site-card__title {
    font-size: var(--text-lg);
    font-weight: var(--weight-semibold);
    letter-spacing: var(--tracking-tight);
  }

  .site-card__desc {
    flex: 1;
    font-size: var(--text-sm);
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
    justify-content: space-between;
    gap: var(--space-2);
    padding-top: var(--space-2);
    border-top: 1px solid var(--divider);
    font-size: var(--text-xs);
    color: var(--text-muted);
  }

  .site-card__host {
    font-family: var(--font-mono);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  :global(.site-card__ext) {
    color: var(--text-muted);
    opacity: 0.7;
    transition: opacity var(--duration-fast) var(--ease-out);
  }

  .site-card:hover :global(.site-card__ext) {
    opacity: 1;
    color: var(--accent-text);
  }

  /* 技术信息条：卡片下方独立的辅助行，展示技术标签并提供详情入口（避免在 <a> 内嵌套按钮） */
  .site-grid > li {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .site-card__techbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    width: 100%;
    padding: 1px 4px;
    border: 0;
    background: none;
    color: var(--text-muted);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }

  .site-card__techbar:focus-visible {
    outline: 2px solid var(--accent-500);
    outline-offset: 2px;
    border-radius: var(--radius-sm);
  }

  .site-card__tags {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    min-width: 0;
  }

  .site-card__tag {
    padding: 1px 7px;
    border-radius: 999px;
    background: var(--surface-2);
    border: 1px solid var(--border);
    font-size: 11px;
    line-height: 1.6;
    color: var(--text-muted);
    white-space: nowrap;
  }

  .site-card__tag--muted {
    opacity: 0.65;
  }

  .site-card__more {
    flex: none;
    font-size: 11px;
    color: var(--text-muted);
    transition: color var(--duration-fast) var(--ease-out);
  }

  .site-card__techbar:hover .site-card__more {
    color: var(--accent-text);
  }

  /* 详情抽屉 */
  .site-detail {
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
  }

  .site-detail__head {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }

  .site-detail__icon {
    display: grid;
    place-items: center;
    width: 48px;
    height: 48px;
    border-radius: var(--radius-md);
    background: var(--surface-2);
    border: 1px solid var(--border);
    overflow: hidden;
    flex: none;
  }

  .site-detail__icon img {
    width: 32px;
    height: 32px;
    object-fit: contain;
  }

  .site-detail__letter {
    font-size: var(--text-lg);
    font-weight: 600;
    color: var(--accent-text);
  }

  .site-detail__title h3 {
    font-size: var(--text-base);
    margin-bottom: 2px;
  }

  .site-detail__link {
    font-family: var(--font-mono);
    font-size: var(--text-xs);
    color: var(--text-muted);
    text-decoration: none;
    word-break: break-all;
  }

  .site-detail__link:hover {
    color: var(--accent-text);
    text-decoration: underline;
  }

  .site-detail__desc {
    font-size: var(--text-sm);
    color: var(--text-muted);
    line-height: 1.7;
  }

  .site-detail__meta {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-3);
    margin: 0;
    padding: var(--space-4);
    border-radius: var(--radius-md);
    background: var(--surface-2);
  }

  .site-detail__meta dt {
    font-size: var(--text-xs);
    color: var(--text-muted);
    margin-bottom: 2px;
  }

  .site-detail__meta dd {
    margin: 0;
    font-size: var(--text-sm);
    font-variant-numeric: tabular-nums;
  }

  .site-detail__tech h4 {
    font-size: var(--text-sm);
    margin-bottom: var(--space-3);
  }

  .site-detail__groups {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .site-detail__group {
    display: grid;
    grid-template-columns: 76px minmax(0, 1fr);
    align-items: start;
    gap: var(--space-2);
  }

  .site-detail__group-label {
    font-size: var(--text-xs);
    color: var(--text-muted);
    padding-top: 2px;
  }

  .site-detail__tags {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .site-detail__tag {
    padding: 2px 9px;
    border-radius: 999px;
    background: var(--surface-2);
    border: 1px solid var(--border);
    font-size: var(--text-xs);
    cursor: help;
  }

  .site-detail__hint {
    margin-top: var(--space-3);
    font-size: var(--text-xs);
    color: var(--text-muted);
    line-height: 1.7;
  }

  .footer {
    border-top: 1px solid var(--border);
    padding: var(--space-6) 0 var(--space-8);
    background: var(--bg-elevated);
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
      grid-template-columns: repeat(auto-fill, minmax(230px, 1fr));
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
      grid-template-columns: repeat(auto-fill, minmax(280px, 1fr));
      gap: var(--space-5);
    }
  }
</style>
