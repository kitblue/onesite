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
  import { siteAddressText, sitePath } from '$lib/siteLink';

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
  let viewMode = $state<'grid' | 'list'>('grid');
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

  /** 面包屑与页头共用的当前视图名。 */
  const currentTitle = $derived(
    searchResults
      ? '搜索结果'
      : activeFilter === 'pinned'
        ? '常用站点'
        : activeFilter === 'all'
          ? '所有站点'
          : categoryName(Number(activeFilter.slice(4)))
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

<!-- 顶部命令栏 -->
<header class="wb-topbar">
  <div class="wb-topbar__inner">
    <nav class="wb-crumbs" aria-label="当前位置">
      <span class="wb-crumbs__root">工作台</span>
      <span class="wb-crumbs__sep" aria-hidden="true">/</span>
      <span class="wb-crumbs__current" aria-current="page">{currentTitle}</span>
    </nav>

    <div class="wb-search">
      <Icon name="search" size={16} cssClass="wb-search__icon" />
      <input
        class="wb-search__input"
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
          class="wb-search__clear"
          aria-label="清除搜索"
          onclick={clearSearch}
        >
          <Icon name="close" size={14} />
        </button>
      {:else}
        <span class="wb-search__keys" aria-hidden="true">
          <kbd>/</kbd>
          <kbd>Ctrl</kbd><kbd>K</kbd>
        </span>
      {/if}
    </div>

    <div class="wb-topbar__actions">
      <button
        type="button"
        class="os-btn os-btn--ghost os-btn--icon"
        aria-label={colorMode === 'dark' ? '切换到明亮主题' : '切换到暗黑主题'}
        title={themeMode === 'auto' ? '主题：跟随系统（点击切换）' : '切换主题'}
        onclick={cycleTheme}
      >
        <Icon name={colorMode === 'dark' ? 'sun' : 'moon'} size={17} />
      </button>
      <a
        class="os-btn os-btn--secondary os-btn--sm wb-admin-btn"
        href="/admin"
        onclick={(event) => {
          event.preventDefault();
          navigate('/admin');
        }}
      >
        <Icon name="sliders" size={15} />
        <span>后台</span>
      </a>
    </div>
  </div>
</header>

<div class="wb-shell">
  <!-- 左侧常驻导航 -->
  <aside class="wb-sidebar" aria-label="主导航">
    <div class="wb-sidebar__scroll">
      <div class="wb-brand" title={settings?.site_description || ''}>
        <span class="wb-brand__mark" aria-hidden="true">OS</span>
        <span class="wb-brand__text">
          <span class="wb-brand__name">{settings?.site_name || 'OneSite'}</span>
          <span class="wb-brand__sub">站点工作台</span>
        </span>
      </div>

      <nav class="wb-nav" aria-label="站点视图">
        <p class="wb-nav__label">导航</p>
        <button
          type="button"
          class="wb-nav__item"
          aria-pressed={activeFilter === 'all' && !searchResults}
          onclick={() => {
            activeFilter = 'all';
            clearSearch();
          }}
        >
          <Icon name="grid" size={16} />
          <span class="wb-nav__text">全部</span>
          <span class="wb-nav__count">{allSites.length}</span>
        </button>

        <button
          type="button"
          class="wb-nav__item"
          aria-pressed={activeFilter === 'pinned' && !searchResults}
          title="仅显示标记为置顶的站点"
          onclick={() => {
            activeFilter = 'pinned';
            clearSearch();
          }}
        >
          <Icon name="star" size={16} />
          <span class="wb-nav__text">置顶</span>
          <span class="wb-nav__count">{pinnedCount}</span>
        </button>
      </nav>

      {#if !loading && !loadError && categories.length > 0}
        <nav class="wb-nav" aria-label="分类">
          <p class="wb-nav__label">分类</p>
          {#each categories as category (category.id)}
            <button
              type="button"
              class="wb-nav__item"
              aria-pressed={activeFilter === `cat:${category.id}` && !searchResults}
              onclick={() => {
                activeFilter = `cat:${category.id}`;
                clearSearch();
              }}
            >
              {#if categoryIcon(category.icon)}
                <Icon name={categoryIcon(category.icon) as IconName} size={16} />
              {:else}
                <Icon name="folder" size={16} />
              {/if}
              <span class="wb-nav__text">{category.name}</span>
              <span class="wb-nav__count">{category.site_count}</span>
            </button>
          {/each}
        </nav>
      {/if}

      {#if settings?.show_stats !== false}
        <section class="wb-overview" aria-label="概览">
          <p class="wb-nav__label">概览</p>
          <dl class="wb-overview__list">
            <div class="wb-overview__row">
              <dt><Icon name="database" size={14} /> 收录站点</dt>
              <dd>{loading ? '—' : stats.total_sites}</dd>
            </div>
            <div class="wb-overview__row">
              <dt><Icon name="eye" size={14} /> 累计访问</dt>
              <dd>{loading ? '—' : stats.total_clicks}</dd>
            </div>
            <div class="wb-overview__row">
              <dt><Icon name="clock" size={14} /> 今日点击</dt>
              <dd>{loading ? '—' : stats.today_clicks}</dd>
            </div>
          </dl>
        </section>
      {/if}
    </div>

    <div class="wb-sidebar__foot">
      <a
        href="/admin"
        class="wb-sidebar__admin"
        onclick={(event) => {
          event.preventDefault();
          navigate('/admin');
        }}
      >
        <Icon name="sliders" size={15} />
        <span>管理后台</span>
        <Icon name="arrowRight" size={14} />
      </a>
    </div>
  </aside>

  <div class="wb-body">
    <main id="main" tabindex="-1" class="wb-main">
      <!-- 页头：标题 / 结果计数 / 视图切换 -->
      <section class="wb-pagehead" aria-labelledby="wb-page-title">
        <div class="wb-pagehead__text">
          <h1 class="wb-pagehead__title" id="wb-page-title">{currentTitle}</h1>
          <p class="wb-pagehead__count" aria-live="polite">
            {searching ? '检索中…' : resultLabel}
          </p>
        </div>
        <div class="wb-viewtoggle" role="group" aria-label="视图切换">
          <button
            type="button"
            class="wb-viewtoggle__btn"
            aria-pressed={viewMode === 'grid'}
            onclick={() => (viewMode = 'grid')}
          >
            <Icon name="grid" size={15} />
            <span>网格</span>
          </button>
          <button
            type="button"
            class="wb-viewtoggle__btn"
            aria-pressed={viewMode === 'list'}
            onclick={() => (viewMode = 'list')}
          >
            <Icon name="menu" size={15} />
            <span>列表</span>
          </button>
        </div>
      </section>

      {#if loading}
        <ul class="wb-skeleton" aria-hidden="true">
          {#each Array(6) as _, index (index)}
            <li class="wb-skeleton-card">
              <Skeleton width="36px" height="36px" radius="var(--radius-sm)" />
              <div class="wb-skeleton-card__lines">
                <Skeleton width="60%" height="0.85rem" />
                <Skeleton width="40%" height="0.7rem" />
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
        <ul
          class={viewMode === 'list' ? 'site-grid site-grid--list' : 'site-grid'}
          bind:this={gridEl}
          onkeydown={handleGridKey}
        >
          {#each filteredSites as site (site.id)}
            <li>
              <a
                class="site-card"
                href={sitePath(site)}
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
                      <img src={site.icon_url} alt="" width="26" height="26" loading="lazy" />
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

      <!-- 主内容区底部状态栏 -->
      <div class="wb-statusbar">
        <span class="wb-statusbar__dot" aria-hidden="true"></span>
        <span class="wb-statusbar__name">{settings?.site_name || 'OneSite'}</span>
        <span class="wb-statusbar__sep" aria-hidden="true">·</span>
        <span class="wb-statusbar__meta">
          {#if payload}数据更新于 {formatTime(payload.generated_at)}{:else}数据加载中{/if}
        </span>
        <a
          class="wb-statusbar__link"
          href="/admin"
          onclick={(event) => {
            event.preventDefault();
            navigate('/admin');
          }}>管理后台</a
        >
      </div>
    </main>

    <footer class="footer">
      <div class="footer__inner">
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
  </div>
</div>

<style>
  /* ======================================================================
     工作台外壳：平实表面 + 1px 边框 + 小圆角 + 紧凑行高
     颜色全部取自 tokens.css，明暗主题自动适配
     ====================================================================== */

  /* ---------- 顶部命令栏 ---------- */
  .wb-topbar {
    position: sticky;
    top: 0;
    z-index: var(--z-sticky);
    height: var(--topbar-h);
    background: var(--surface);
    border-bottom: 1px solid var(--border);
  }

  .wb-topbar__inner {
    display: grid;
    grid-template-columns: minmax(120px, auto) minmax(0, 1fr) auto;
    align-items: center;
    gap: var(--space-4);
    height: 100%;
    padding-inline: var(--space-5);
  }

  .wb-crumbs {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
    font-size: var(--text-sm);
    white-space: nowrap;
  }

  .wb-crumbs__root {
    color: var(--text-muted);
  }

  .wb-crumbs__sep {
    color: var(--border-strong);
  }

  .wb-crumbs__current {
    min-width: 0;
    color: var(--text);
    font-weight: var(--weight-medium);
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .wb-search {
    position: relative;
    display: flex;
    align-items: center;
    gap: var(--space-2);
    height: 34px;
    width: 100%;
    max-width: 480px;
    justify-self: center;
    padding: 0 var(--space-3);
    background: var(--surface-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    transition:
      border-color var(--duration-fast) var(--ease-out),
      box-shadow var(--duration-fast) var(--ease-out),
      background-color var(--duration-fast) var(--ease-out);
  }

  .wb-search:hover {
    border-color: var(--border-strong);
  }

  .wb-search:focus-within {
    border-color: var(--accent-500);
    background: var(--surface);
    box-shadow: var(--focus-ring);
  }

  :global(.wb-search__icon) {
    color: var(--text-muted);
  }

  .wb-search__input {
    flex: 1;
    min-width: 0;
    border: none;
    background: transparent;
    outline: none;
    font-size: var(--text-sm);
    color: var(--text);
  }

  .wb-search__input::-webkit-search-cancel-button {
    display: none;
  }

  .wb-search__input::placeholder {
    color: var(--text-muted);
  }

  .wb-search__keys {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    flex: none;
  }

  .wb-search__keys kbd {
    min-width: 20px;
    height: 19px;
    padding: 0 5px;
    display: inline-grid;
    place-items: center;
    font-family: var(--font-mono);
    font-size: var(--text-2xs);
    color: var(--text-muted);
    background: var(--surface);
    border: 1px solid var(--border);
    border-bottom-width: 2px;
    border-radius: var(--radius-xs);
  }

  .wb-search__clear {
    display: grid;
    place-items: center;
    width: 22px;
    height: 22px;
    flex: none;
    border-radius: var(--radius-sm);
    color: var(--text-muted);
    background: var(--surface);
  }

  .wb-search__clear:hover {
    color: var(--text);
    background: var(--surface-3);
  }

  .wb-topbar__actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  /* ---------- 外壳：左导航 + 右内容 ---------- */
  .wb-shell {
    display: grid;
    grid-template-columns: var(--sidebar-w) minmax(0, 1fr);
    align-items: start;
    min-height: calc(100dvh - var(--topbar-h));
  }

  .wb-sidebar {
    position: sticky;
    top: var(--topbar-h);
    align-self: start;
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    height: calc(100dvh - var(--topbar-h));
    background: var(--surface);
    border-right: 1px solid var(--border);
    overflow: hidden;
  }

  .wb-sidebar__scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: var(--space-4) var(--space-3);
  }

  .wb-sidebar__foot {
    flex: none;
    padding: var(--space-3);
    border-top: 1px solid var(--border);
  }

  .wb-brand {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    min-width: 0;
    padding: var(--space-1) var(--space-2) var(--space-5);
  }

  .wb-brand__mark {
    display: grid;
    place-items: center;
    flex: none;
    width: 32px;
    height: 32px;
    border: 1px solid var(--accent-line);
    border-radius: var(--radius-md);
    background: var(--accent-soft);
    color: var(--accent-text);
    font-size: var(--text-xs);
    font-weight: var(--weight-bold);
    letter-spacing: var(--tracking-wide);
  }

  .wb-brand__text {
    display: flex;
    flex-direction: column;
    min-width: 0;
    line-height: 1.3;
  }

  .wb-brand__name {
    font-size: var(--text-sm);
    font-weight: var(--weight-semibold);
    color: var(--text);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .wb-brand__sub {
    font-size: var(--text-2xs);
    color: var(--text-muted);
    letter-spacing: var(--tracking-wide);
  }

  /* ---------- 侧栏分组导航 ---------- */
  .wb-nav {
    margin-bottom: var(--space-5);
  }

  .wb-nav__label {
    padding: 0 var(--space-2);
    margin-bottom: var(--space-2);
    font-size: var(--text-2xs);
    font-weight: var(--weight-semibold);
    color: var(--text-muted);
    letter-spacing: var(--tracking-wide);
    text-transform: uppercase;
  }

  .wb-nav__item {
    position: relative;
    display: flex;
    align-items: center;
    gap: var(--space-3);
    width: 100%;
    height: 34px;
    padding: 0 var(--space-2);
    border-radius: var(--radius-sm);
    color: var(--text-secondary);
    font-size: var(--text-sm);
    text-align: left;
    transition:
      background-color var(--duration-fast) var(--ease-out),
      color var(--duration-fast) var(--ease-out);
  }

  .wb-nav__item:hover {
    background: var(--surface-2);
    color: var(--text);
  }

  .wb-nav__item[aria-pressed='true'] {
    background: var(--accent-soft);
    color: var(--accent-text);
    font-weight: var(--weight-medium);
  }

  .wb-nav__item[aria-pressed='true']::before {
    content: '';
    position: absolute;
    left: 0;
    top: 7px;
    bottom: 7px;
    width: 2px;
    border-radius: var(--radius-pill);
    background: var(--accent-500);
  }

  .wb-nav__text {
    flex: 1;
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .wb-nav__count {
    flex: none;
    min-width: 22px;
    padding: 0 var(--space-2);
    text-align: center;
    font-size: var(--text-2xs);
    font-variant-numeric: tabular-nums;
    color: var(--text-muted);
    background: var(--surface-2);
    border-radius: var(--radius-pill);
  }

  .wb-nav__item[aria-pressed='true'] .wb-nav__count {
    color: var(--accent-text);
    background: var(--accent-wash);
  }

  /* ---------- 侧栏概览面板 ---------- */
  .wb-overview {
    margin-bottom: var(--space-2);
  }

  .wb-overview__list {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    padding: var(--space-3);
    background: var(--surface-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
  }

  .wb-overview__row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    font-size: var(--text-xs);
  }

  .wb-overview__row dt {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    color: var(--text-muted);
  }

  .wb-overview__row dd {
    margin: 0;
    color: var(--text);
    font-weight: var(--weight-semibold);
    font-variant-numeric: tabular-nums;
  }

  .wb-sidebar__admin {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    height: 32px;
    padding: 0 var(--space-2);
    border-radius: var(--radius-sm);
    color: var(--text-secondary);
    font-size: var(--text-sm);
  }

  .wb-sidebar__admin:hover {
    background: var(--surface-2);
    color: var(--accent-text);
  }

  .wb-sidebar__admin span {
    flex: 1;
  }

  /* ---------- 主内容区 ---------- */
  .wb-body {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: calc(100dvh - var(--topbar-h));
  }

  .wb-main {
    flex: 1;
    min-width: 0;
    width: 100%;
    max-width: var(--container-max);
    margin-inline: auto;
    padding: var(--space-6) var(--space-6) var(--space-4);
  }

  .wb-pagehead {
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: var(--space-4);
    margin-bottom: var(--space-5);
    padding-bottom: var(--space-4);
    border-bottom: 1px solid var(--border);
  }

  .wb-pagehead__text {
    min-width: 0;
  }

  .wb-pagehead__title {
    font-size: var(--text-xl);
    font-weight: var(--weight-semibold);
    letter-spacing: var(--tracking-tight);
  }

  .wb-pagehead__count {
    margin-top: var(--space-1);
    font-size: var(--text-xs);
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .wb-viewtoggle {
    display: inline-flex;
    flex: none;
    gap: 2px;
    padding: 2px;
    background: var(--surface-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
  }

  .wb-viewtoggle__btn {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    height: 28px;
    padding: 0 var(--space-3);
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

  .wb-viewtoggle__btn:hover {
    color: var(--text);
  }

  .wb-viewtoggle__btn[aria-pressed='true'] {
    background: var(--surface);
    color: var(--text);
    box-shadow: var(--shadow-xs);
  }

  /* ---------- 加载骨架 ---------- */
  .wb-skeleton {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(224px, 1fr));
    gap: var(--space-3);
  }

  .wb-skeleton-card {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    min-height: 68px;
    padding: var(--space-3);
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
  }

  .wb-skeleton-card__lines {
    display: flex;
    flex: 1;
    min-width: 0;
    flex-direction: column;
    gap: var(--space-2);
  }

  /* ---------- 站点卡片（网格视图：紧凑卡片） ---------- */
  .site-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(224px, 1fr));
    gap: var(--space-3);
  }

  .site-grid > li {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .site-card {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    height: 100%;
    padding: var(--space-3);
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    color: var(--text);
    transition:
      border-color var(--duration-fast) var(--ease-out),
      background-color var(--duration-fast) var(--ease-out),
      box-shadow var(--duration-fast) var(--ease-out);
  }

  .site-card:hover {
    border-color: var(--border-strong);
    background: var(--surface-hover);
    box-shadow: var(--shadow-sm);
  }

  .site-card:focus-visible {
    outline: 2px solid var(--accent-500);
    outline-offset: 2px;
  }

  .site-card__top {
    display: grid;
    grid-template-columns: 36px minmax(0, 1fr) auto;
    align-items: center;
    gap: var(--space-3);
    min-width: 0;
  }

  .site-card__icon {
    display: grid;
    place-items: center;
    width: 36px;
    height: 36px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--surface-2);
    overflow: hidden;
  }

  .site-card__icon img {
    width: 24px;
    height: 24px;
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
    gap: 2px;
    min-width: 0;
  }

  .site-card__title {
    font-size: var(--text-sm);
    font-weight: var(--weight-semibold);
    line-height: var(--leading-snug);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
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
    width: 20px;
    height: 20px;
    border-radius: var(--radius-sm);
    color: var(--warning-600);
    background: var(--warning-soft);
  }

  .site-card__desc {
    font-size: var(--text-xs);
    line-height: 1.45;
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
    padding-top: var(--space-2);
    padding-right: var(--space-5);
    border-top: 1px solid var(--divider);
    font-size: var(--text-2xs);
    color: var(--text-muted);
    white-space: nowrap;
  }

  .site-card__category {
    padding: 1px var(--space-2);
    border-radius: var(--radius-sm);
    background: var(--surface-2);
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .site-card__clicks {
    margin-left: auto;
    font-variant-numeric: tabular-nums;
  }

  :global(.site-card__arrow) {
    position: absolute;
    right: var(--space-3);
    bottom: var(--space-3);
    color: var(--text-muted);
    opacity: 0.5;
    transition:
      opacity var(--duration-fast) var(--ease-out),
      color var(--duration-fast) var(--ease-out);
  }

  .site-card:hover :global(.site-card__arrow),
  .site-card:focus-visible :global(.site-card__arrow) {
    opacity: 1;
    color: var(--accent-500);
  }

  /* ---------- 站点列表（列表视图：表格行式布局） ---------- */
  .site-grid--list {
    display: flex;
    flex-direction: column;
    gap: 0;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    box-shadow: var(--shadow-xs);
    overflow: hidden;
  }

  .site-grid--list > li + li {
    border-top: 1px solid var(--divider);
  }

  .site-grid--list .site-card {
    display: grid;
    grid-template-columns: 32px minmax(0, 1fr) 130px 84px 22px 18px;
    align-items: center;
    gap: var(--space-3);
    min-height: 52px;
    height: auto;
    padding: var(--space-2) var(--space-3);
    border: none;
    border-radius: 0;
    background: transparent;
    box-shadow: none;
  }

  .site-grid--list .site-card:hover {
    border: none;
    background: var(--surface-2);
    box-shadow: none;
  }

  .site-grid--list .site-card:focus-visible {
    outline: 2px solid var(--accent-500);
    outline-offset: -2px;
  }

  /* 让顶层分组不生成盒子，子元素直接成为行内网格项 */
  .site-grid--list .site-card__top,
  .site-grid--list .site-card__meta {
    display: contents;
  }

  .site-grid--list .site-card__meta {
    margin: 0;
    padding: 0;
    border: 0;
    font-size: var(--text-xs);
  }

  .site-grid--list .site-card__icon {
    grid-column: 1;
    width: 32px;
    height: 32px;
  }

  .site-grid--list .site-card__icon img {
    width: 22px;
    height: 22px;
  }

  .site-grid--list .site-card__identity {
    grid-column: 2;
  }

  .site-grid--list .site-card__category {
    grid-column: 3;
    justify-self: start;
    font-size: var(--text-xs);
  }

  .site-grid--list .site-card__clicks {
    grid-column: 4;
    justify-self: end;
    margin-left: 0;
    font-size: var(--text-xs);
  }

  .site-grid--list .site-card__pin {
    grid-column: 5;
    justify-self: center;
  }

  .site-grid--list .site-card__desc {
    display: none;
  }

  .site-grid--list :global(.site-card__arrow) {
    grid-column: 6;
    position: static;
    justify-self: center;
    opacity: 0.55;
    transform: none;
  }

  .site-grid--list .site-card:hover :global(.site-card__arrow) {
    opacity: 1;
    color: var(--accent-500);
  }

  /* ---------- 底部状态栏 ---------- */
  .wb-statusbar {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    margin-top: var(--space-5);
    padding: var(--space-2) var(--space-3);
    background: var(--surface-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    font-size: var(--text-xs);
    color: var(--text-muted);
  }

  .wb-statusbar__dot {
    flex: none;
    width: 6px;
    height: 6px;
    border-radius: var(--radius-circle);
    background: var(--success-500);
  }

  .wb-statusbar__name {
    color: var(--text-secondary);
    font-weight: var(--weight-medium);
  }

  .wb-statusbar__sep {
    color: var(--border-strong);
  }

  .wb-statusbar__meta {
    font-variant-numeric: tabular-nums;
  }

  .wb-statusbar__link {
    margin-left: auto;
    color: var(--text-secondary);
  }

  .wb-statusbar__link:hover {
    color: var(--accent-text);
  }

  /* ---------- 页脚 ---------- */
  .footer {
    border-top: 1px solid var(--border);
    padding: var(--space-3) var(--space-6);
    background: var(--surface);
  }

  .footer__inner {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    width: 100%;
    max-width: var(--container-max);
    margin-inline: auto;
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

  /* ---------- 响应式：<=960px 左导航变横向滚动条 ---------- */
  @media (max-width: 960px) {
    .wb-shell {
      grid-template-columns: 1fr;
    }

    .wb-sidebar {
      position: static;
      display: block;
      height: auto;
      border-right: none;
      border-bottom: 1px solid var(--border);
      overflow-x: auto;
      overflow-y: hidden;
      white-space: nowrap;
      scrollbar-width: none;
    }

    .wb-sidebar::-webkit-scrollbar {
      display: none;
    }

    .wb-sidebar__scroll {
      display: flex;
      align-items: center;
      gap: var(--space-2);
      width: max-content;
      min-width: 100%;
      padding: var(--space-2) var(--space-4);
      overflow: visible;
    }

    .wb-brand {
      flex: none;
      padding: 0 var(--space-4) 0 0;
      margin-right: var(--space-1);
      border-right: 1px solid var(--border);
    }

    .wb-brand__sub {
      display: none;
    }

    .wb-nav {
      display: flex;
      align-items: center;
      gap: var(--space-1);
      flex: none;
      margin: 0;
    }

    .wb-nav__label,
    .wb-overview,
    .wb-sidebar__foot {
      display: none;
    }

    .wb-nav__item {
      width: auto;
      height: 30px;
      flex: none;
      padding: 0 var(--space-3);
    }

    .wb-nav__text {
      flex: none;
    }

    .wb-nav__item[aria-pressed='true']::before {
      display: none;
    }

    .wb-topbar__inner {
      padding-inline: var(--space-4);
    }

    .wb-search {
      max-width: none;
    }

    .wb-main {
      padding: var(--space-5) var(--space-4) var(--space-4);
    }

    .footer {
      padding-inline: var(--space-4);
    }

    .site-grid {
      grid-template-columns: repeat(auto-fill, minmax(200px, 1fr));
    }
  }

  /* ---------- 响应式：<=640px 单列 / 隐藏次要文字 / 快捷键 ---------- */
  @media (max-width: 640px) {
    .wb-crumbs {
      display: none;
    }

    .wb-topbar__inner {
      grid-template-columns: minmax(0, 1fr) auto;
      gap: var(--space-2);
      padding-inline: var(--space-3);
    }

    .wb-search__keys {
      display: none;
    }

    .wb-topbar__actions .wb-admin-btn span {
      display: none;
    }

    .wb-topbar__actions .wb-admin-btn {
      width: 32px;
      padding: 0;
    }

    .wb-main {
      padding: var(--space-4) var(--space-3) var(--space-3);
    }

    .wb-pagehead {
      flex-direction: column;
      align-items: flex-start;
      gap: var(--space-3);
    }

    .wb-skeleton,
    .site-grid {
      grid-template-columns: 1fr;
    }

    .site-card__desc {
      display: none;
    }

    .wb-brand__name {
      max-width: 120px;
    }

    .site-grid--list .site-card {
      grid-template-columns: 30px minmax(0, 1fr) 18px;
    }

    .site-grid--list .site-card__category,
    .site-grid--list .site-card__clicks,
    .site-grid--list .site-card__pin {
      display: none;
    }

    .site-grid--list :global(.site-card__arrow) {
      grid-column: 3;
    }

    .footer__inner {
      flex-direction: column;
      align-items: flex-start;
    }
  }
</style>
