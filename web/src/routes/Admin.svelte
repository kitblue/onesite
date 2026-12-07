<script lang="ts">
  /**
   * 后台外壳：左侧固定导航 + 顶栏 + 内容区按标签渲染视图。
   * URL hash 与标签双向同步（#/sites），刷新后保持当前视图；960px 以下折叠为抽屉。
   * 导航分组与搜索元数据由 ./admin/tabs 提供，桌面端可收起为图标条（rail）。
   */
  import { onMount } from 'svelte';
  import { api, ApiError } from '$lib/api';
  import type { User } from '$lib/types';
  import { navigate } from '$lib/router';
  import { applyAccent, getThemeMode, onThemeChange, setThemeMode, type ColorMode } from '$lib/theme';
  import DonationDialog from '$lib/components/DonationDialog.svelte';
  import DonateButton from '$lib/components/DonateButton.svelte';
  import BrandMark from '$lib/components/BrandMark.svelte';
  import {
    ADMIN_TABS,
    filteredAdminGroups,
    isAdminTab,
    type AdminTab,
    type TabMeta
  } from './admin/tabs';
  import OverviewView from './admin/OverviewView.svelte';
  import SitesView from './admin/SitesView.svelte';
  import CategoriesView from './admin/CategoriesView.svelte';
  import UsersView from './admin/UsersView.svelte';
  import TokensView from './admin/TokensView.svelte';
  import StorageView from './admin/StorageView.svelte';
  import LogsView from './admin/LogsView.svelte';
  import BackupsView from './admin/BackupsView.svelte';
  import SettingsView from './admin/SettingsView.svelte';
  import '$styles/admin-ui.css';

  let booting = $state(true);
  let user = $state<User | null>(null);
  let tab = $state<AdminTab>('overview');
  let colorMode = $state<ColorMode>('light');
  let drawerOpen = $state(false);
  /** 960px 以下为抽屉模式，此时收起态需从无障碍树中移除。 */
  let isMobile = $state(false);
  let siteName = $state('OneSite');
  /** 后端版本号（取自 /api/healthz），拿不到时留空即不展示。 */
  let appVersion = $state('');
  let revision = $state(0);

  /** 侧栏导航筛选词。 */
  let navQuery = $state('');
  /** 桌面端侧栏图标条模式；移动端不生效。 */
  let railMode = $state(false);
  let userMenuOpen = $state(false);

  /** 打赏入口与弹层：固定展示内置收款码，不读取后台配置。 */
  let donationOpen = $state(false);

  /** 后台只有唯一管理员，登录表单不再让用户填账号。 */
  const LOGIN_USERNAME = 'admin';
  let password = $state('');
  let submitting = $state(false);
  let loginError = $state('');

  const activeMeta = $derived<TabMeta>(ADMIN_TABS.find((item) => item.key === tab) ?? ADMIN_TABS[0]);
  /** 分组与排序全部由 tabs.ts 派生，并按筛选词过滤。 */
  const navGroups = $derived(filteredAdminGroups(navQuery));

  function readHash(): AdminTab {
    const raw = window.location.hash.replace(/^#\/?/, '').trim();
    return isAdminTab(raw) ? raw : 'overview';
  }

  function switchTab(next: AdminTab, syncHash = true): void {
    tab = next;
    drawerOpen = false;
    if (syncHash && window.location.hash !== `#/${next}`) {
      window.history.replaceState(null, '', `#/${next}`);
    }
  }

  function go(next: AdminTab): void {
    switchTab(next);
  }

  function bump(): void {
    revision += 1;
  }

  function toggleTheme(): void {
    setThemeMode(colorMode === 'dark' ? 'light' : 'dark');
  }

  function toggleRail(): void {
    railMode = !railMode;
    if (railMode) navQuery = '';
  }

  function viewPortal(): void {
    userMenuOpen = false;
    navigate('/');
  }

  function logoutFromMenu(): void {
    userMenuOpen = false;
    void handleLogout();
  }

  function onWindowKeydown(event: KeyboardEvent): void {
    if (event.key !== 'Escape') return;
    if (donationOpen) {
      donationOpen = false;
      return;
    }
    userMenuOpen = false;
  }

  async function loadSiteName(): Promise<void> {
    try {
      const payload = await api.bootstrap();
      const name = payload.settings?.site_name?.trim();
      if (name) siteName = name;
      const accent = payload.settings?.accent?.trim();
      if (accent) applyAccent(accent);
    } catch {
      /* 未登录或后端不可用时保留默认名称 */
    }
  }

  async function handleLogin(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (submitting) return;
    submitting = true;
    loginError = '';
    try {
      const result = await api.login(LOGIN_USERNAME, password);
      user = result.user;
      password = '';
      await loadSiteName();
    } catch (error) {
      loginError = error instanceof ApiError ? error.message : '登录失败，请稍后重试';
    } finally {
      submitting = false;
    }
  }

  async function handleLogout(): Promise<void> {
    try {
      await api.logout();
    } catch {
      /* 会话已失效时同样退回登录页 */
    }
    user = null;
    password = '';
  }

  onMount(() => {
    tab = readHash();
    colorMode = getThemeMode() === 'dark' ? 'dark' : getThemeMode() === 'light' ? 'light' : colorMode;
    const offTheme = onThemeChange((_mode, color) => {
      colorMode = color;
    });
    const onHash = () => {
      tab = readHash();
      drawerOpen = false;
    };
    window.addEventListener('hashchange', onHash);

    const mq = window.matchMedia('(max-width: 960px)');
    const syncViewport = () => {
      isMobile = mq.matches;
      if (!isMobile) drawerOpen = false;
    };
    syncViewport();
    mq.addEventListener('change', syncViewport);

    void (async () => {
      try {
        const health = await api.healthz();
        appVersion = health.version ?? '';
      } catch {
        /* 后端不可用或版本接口异常时保持留空，不影响后台使用 */
      }
    })();

    void (async () => {
      try {
        const result = await api.me();
        user = result.user;
        await loadSiteName();
      } catch {
        user = null;
      } finally {
        booting = false;
      }
    })();

    return () => {
      offTheme();
      window.removeEventListener('hashchange', onHash);
      mq.removeEventListener('change', syncViewport);
    };
  });
</script>

<svelte:window onkeydown={onWindowKeydown} />

{#if booting}
  <div class="ad-login">
    <div class="ad-login__card">
      <div class="ad-login__brand">
        <span class="ad-brand__mark"><BrandMark size={40} /></span>
        <div>
          <div class="ad-brand__name">{siteName}</div>
          <div class="ad-brand__hint">管理控制台</div>
        </div>
      </div>
      <div class="ad-login__title">正在载入控制台</div>
      <p class="ad-login__hint">正在校验登录状态，请稍候。</p>
    </div>
  </div>
{:else if !user}
  <div class="ad-login">
    <form class="ad-login__card" onsubmit={handleLogin}>
      <div class="ad-login__brand">
        <span class="ad-brand__mark"><BrandMark size={40} /></span>
        <div>
          <div class="ad-brand__name">{siteName}</div>
          <div class="ad-brand__hint">管理控制台</div>
        </div>
      </div>
      <div class="ad-login__head">
        <h1 class="ad-login__title">登录控制台</h1>
        <p class="ad-login__hint">请输入管理员密码以继续。</p>
      </div>
      <div class="ad-form__row">
        <label class="ad-form__label" for="login-password">密码</label>
        <input
          id="login-password"
          class="ad-input"
          type="password"
          bind:value={password}
          autocomplete="current-password"
          placeholder="请输入管理员密码"
        />
      </div>
      {#if loginError}
        <div class="ad-flash ad-flash--err" role="alert">{loginError}</div>
      {/if}
      <button class="ad-btn ad-btn--primary" type="submit" disabled={submitting || !password}>
        {submitting ? '登录中…' : '登录'}
      </button>
      <p class="ad-login__hint">
        默认密码为 onesite666。忘记密码：在飞牛应用中心对该应用执行升级（勾选「恢复默认密码」）即可。
      </p>
      <button class="ad-btn ad-btn--ghost" type="button" onclick={() => navigate('/')}>返回门户</button>
    </form>
  </div>
{:else}
  <div class="ad-shell" class:is-rail={railMode}>
    <button
      class="ad-drawer-scrim"
      class:is-open={drawerOpen}
      type="button"
      aria-label="关闭导航"
      onclick={() => (drawerOpen = false)}
    ></button>

    <div class="ad-frame">
      <aside
        class="ad-side"
        class:is-open={drawerOpen}
        aria-hidden={isMobile && !drawerOpen}
        inert={isMobile && !drawerOpen}
      >
        <div class="ad-brand">
          <span class="ad-brand__mark"><BrandMark size={34} /></span>
          <div class="ad-brand__text">
            <div class="ad-brand__name">{siteName}</div>
            <div class="ad-brand__hint">管理控制台</div>
          </div>
        </div>

        <div class="ad-nav__search-wrap">
          <svg class="ad-nav__search-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <use href="#i-search" />
          </svg>
          <input
            class="ad-nav__search"
            type="search"
            placeholder="筛选导航…"
            aria-label="筛选导航项"
            bind:value={navQuery}
          />
        </div>

        <nav class="ad-nav" aria-label="后台视图导航">
          {#each navGroups as group (group.group)}
            <div class="ad-nav__group">
              <p class="ad-nav__label">{group.label}</p>
              {#each group.items as item (item.key)}
                <button
                  type="button"
                  class="ad-nav__item"
                  aria-current={tab === item.key ? 'page' : undefined}
                  aria-label={item.label}
                  title={item.desc}
                  onclick={() => switchTab(item.key)}
                >
                  <svg class="ad-nav__icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                    <use href={`#i-${item.icon}`} />
                  </svg>
                  <span class="ad-nav__text">{item.label}</span>
                </button>
              {/each}
            </div>
          {/each}
          {#if navGroups.length === 0}
            <p class="ad-nav__empty">没有匹配的导航项</p>
          {/if}
        </nav>
      </aside>

      <div class="ad-main">
        <header class="ad-top">
          <button class="ad-icon-btn ad-menu-btn" type="button" aria-label="打开导航" onclick={() => (drawerOpen = true)}>
            <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" aria-hidden="true">
              <use href="#i-menu" />
            </svg>
          </button>

          <button
            class="ad-icon-btn ad-rail-btn"
            type="button"
            aria-label={railMode ? '展开侧栏' : '收起侧栏'}
            aria-pressed={railMode}
            title={railMode ? '展开侧栏' : '收起侧栏'}
            onclick={toggleRail}
          >
            <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <use href={railMode ? '#i-chevronRight' : '#i-chevronLeft'} />
            </svg>
          </button>

          <div class="ad-top__titles">
            <nav class="ad-breadcrumb" aria-label="当前位置">
              <span class="ad-breadcrumb__group">{activeMeta.groupLabel}</span>
              <span class="ad-breadcrumb__sep" aria-hidden="true">/</span>
              <span class="ad-breadcrumb__current" aria-current="page">{activeMeta.label}</span>
            </nav>
            <p class="ad-top__sub" title={activeMeta.desc}>{activeMeta.desc}</p>
          </div>

          <div class="ad-top__actions">
            {#if appVersion}
              <span class="ad-version" title={`OneSite v${appVersion}`}>v{appVersion}</span>
            {/if}
            <DonateButton testid="admin-donate-btn" onclick={() => (donationOpen = true)} />
            <button class="ad-icon-btn" type="button" aria-label="切换深浅色" title="切换深浅色" onclick={toggleTheme}>
              <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <use href={colorMode === 'dark' ? '#i-sun' : '#i-moon'} />
              </svg>
            </button>
            <a
              class="ad-icon-btn"
              href="/"
              aria-label="查看门户"
              title="查看门户"
              onclick={(event) => {
                event.preventDefault();
                viewPortal();
              }}
            >
              <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <use href="#i-home" />
              </svg>
            </a>

            <div class="ad-user-menu">
              <button
                class="ad-user-menu__trigger"
                type="button"
                aria-haspopup="menu"
                aria-expanded={userMenuOpen}
                onclick={() => (userMenuOpen = !userMenuOpen)}
              >
                <span class="ad-user__avatar">{user.username.slice(0, 1).toUpperCase()}</span>
                <span class="ad-user-menu__meta">
                  <span class="ad-user__name">{user.username}</span>
                  <span class="ad-user__role">{user.role === 'admin' ? '管理员' : '普通用户'}</span>
                </span>
                <svg class="ad-user-menu__caret" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <use href="#i-chevronDown" />
                </svg>
              </button>

              {#if userMenuOpen}
                <button class="ad-user-menu__backdrop" type="button" aria-label="关闭用户菜单" onclick={() => (userMenuOpen = false)}></button>
                <div class="ad-user-menu__panel" role="menu">
                  <div class="ad-user-menu__header">
                    <span class="ad-user__avatar">{user.username.slice(0, 1).toUpperCase()}</span>
                    <div>
                      <div class="ad-user__name">{user.username}</div>
                      <div class="ad-user__role">{user.role === 'admin' ? '管理员' : '普通用户'}</div>
                    </div>
                  </div>
                  <div class="ad-user-menu__divider"></div>
                  <button class="ad-user-menu__item" type="button" role="menuitem" onclick={viewPortal}>
                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                      <use href="#i-external" />
                    </svg>
                    查看门户
                  </button>
                  <button class="ad-user-menu__item" type="button" role="menuitem" onclick={logoutFromMenu}>
                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                      <use href="#i-logout" />
                    </svg>
                    退出登录
                  </button>
                </div>
              {/if}
            </div>
          </div>
        </header>

        <main class="ad-content">
          {#key revision}
            {#if tab === 'overview'}
              <OverviewView onnavigate={(next) => go(next)} />
            {:else if tab === 'sites'}
              <SitesView onchanged={bump} onnavigate={(next) => go(next)} />
            {:else if tab === 'categories'}
              <CategoriesView onchanged={bump} />
            {:else if tab === 'users'}
              <UsersView currentUserId={user.id} onchanged={bump} />
            {:else if tab === 'tokens'}
              <TokensView onchanged={bump} />
            {:else if tab === 'storage'}
              <StorageView />
            {:else if tab === 'logs'}
              <LogsView />
            {:else if tab === 'backups'}
              <BackupsView onchanged={bump} />
            {:else if tab === 'settings'}
              <SettingsView
                onchanged={() => {
                  bump();
                  void loadSiteName();
                }}
              />
            {/if}
          {/key}
        </main>
      </div>
    </div>
  </div>

  <DonationDialog open={donationOpen} onClose={() => (donationOpen = false)} />
{/if}

<style>
  .ad-menu-btn,
  .ad-rail-btn {
    display: none;
  }

  /* 折叠按钮与 rail 样式仅在 >960px 生效；移动端仍只保留抽屉按钮 */
  @media (min-width: 961px) {
    .ad-rail-btn {
      display: grid;
    }
  }

  @media (max-width: 960px) {
    .ad-menu-btn {
      display: grid;
    }
  }
</style>
