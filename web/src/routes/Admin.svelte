<script lang="ts">
  /**
   * 后台外壳：左侧固定导航 + 顶栏 + 内容区按标签渲染视图。
   * URL hash 与标签双向同步（#/sites），刷新后保持当前视图；960px 以下折叠为抽屉。
   */
  import { onMount } from 'svelte';
  import { api, ApiError } from '$lib/api';
  import type { User } from '$lib/types';
  import { navigate } from '$lib/router';
  import { getThemeMode, onThemeChange, setThemeMode, type ColorMode } from '$lib/theme';
  import { ADMIN_TABS, isAdminTab, type AdminTab, type TabMeta } from './admin/tabs';
  import OverviewView from './admin/OverviewView.svelte';
  import SitesView from './admin/SitesView.svelte';
  import CategoriesView from './admin/CategoriesView.svelte';
  import UsersView from './admin/UsersView.svelte';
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
  let revision = $state(0);

  let username = $state('');
  let password = $state('');
  let submitting = $state(false);
  let loginError = $state('');

  const activeMeta = $derived<TabMeta>(ADMIN_TABS.find((item) => item.key === tab) ?? ADMIN_TABS[0]);

  /** 侧栏分组：工作台 / 内容管理 / 系统维护，降低长列表的扫描成本。 */
  const navGroups = [
    { label: '工作台', keys: ['overview'] },
    { label: '内容管理', keys: ['sites', 'categories', 'users'] },
    { label: '系统维护', keys: ['storage', 'logs', 'backups', 'settings'] }
  ].map((group) => ({
    label: group.label,
    items: ADMIN_TABS.filter((item) => group.keys.includes(item.key))
  }));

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

  async function loadSiteName(): Promise<void> {
    try {
      const payload = await api.bootstrap();
      const name = payload.settings?.site_name?.trim();
      if (name) siteName = name;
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
      const result = await api.login(username.trim(), password);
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
    username = '';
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

{#if booting}
  <div class="ad-login">
    <div class="ad-login__card">
      <div class="ad-login__title">正在载入控制台</div>
      <p class="ad-login__hint">正在校验登录状态，请稍候。</p>
    </div>
  </div>
{:else if !user}
  <div class="ad-login">
    <section class="ad-login__scene" aria-hidden="true">
      <div class="ad-login__scene-inner">
        <div class="ad-login__scene-mark">OS</div>
        <p class="ad-login__scene-kicker">ONESITE · 3.0</p>
        <h2 class="ad-login__scene-title">你的站点，<br />尽在掌控。</h2>
        <p class="ad-login__scene-desc">
          上传即建站，导航即入口。把分散的站点链接、静态页面与团队入口收进一处。
        </p>
        <div class="ad-login__scene-pills">
          <span>一键建站</span>
          <span>分类导航</span>
          <span>自托管</span>
        </div>
      </div>
    </section>

    <form class="ad-login__card" onsubmit={handleLogin}>
      <div class="ad-brand" style="border:0;padding:0">
        <span class="ad-brand__mark">OS</span>
        <div>
          <div class="ad-brand__name">{siteName}</div>
          <div class="ad-brand__hint">管理控制台</div>
        </div>
      </div>
      <div class="ad-form__row">
        <label class="ad-form__label" for="login-username">用户名</label>
        <input id="login-username" class="ad-input" bind:value={username} autocomplete="username" />
      </div>
      <div class="ad-form__row">
        <label class="ad-form__label" for="login-password">口令</label>
        <input
          id="login-password"
          class="ad-input"
          type="password"
          bind:value={password}
          autocomplete="current-password"
        />
      </div>
      {#if loginError}
        <div class="ad-flash ad-flash--err" role="alert">{loginError}</div>
      {/if}
      <button class="ad-btn ad-btn--primary" type="submit" disabled={submitting || !username.trim() || !password}>
        {submitting ? '登录中…' : '登录'}
      </button>
      <p class="ad-login__hint">首次启动的管理员口令仅在启动日志中出现一次，登录后请及时更换。</p>
      <button class="ad-btn ad-btn--ghost" type="button" onclick={() => navigate('/')}>返回门户</button>
    </form>
  </div>
{:else}
  <div class="ad-shell">
    <button
      class="ad-drawer-scrim"
      class:is-open={drawerOpen}
      type="button"
      aria-label="关闭导航"
      onclick={() => (drawerOpen = false)}
    ></button>

    <aside
      class="ad-side"
      class:is-open={drawerOpen}
      aria-hidden={isMobile && !drawerOpen}
      inert={isMobile && !drawerOpen}
    >
      <div class="ad-brand">
        <span class="ad-brand__mark">OS</span>
        <div>
          <div class="ad-brand__name">{siteName}</div>
          <div class="ad-brand__hint">管理控制台</div>
        </div>
      </div>

      <nav class="ad-nav" aria-label="后台视图导航">
        {#each navGroups as group (group.label)}
          <div class="ad-nav__group">
            <p class="ad-nav__label">{group.label}</p>
            {#each group.items as item (item.key)}
              <button
                type="button"
                class="ad-nav__item"
                aria-current={tab === item.key ? 'page' : undefined}
                title={item.desc}
                onclick={() => switchTab(item.key)}
              >
                <svg class="ad-nav__icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <use href={`#i-${item.icon}`} />
                </svg>
                <span>{item.label}</span>
              </button>
            {/each}
          </div>
        {/each}
      </nav>

      <div class="ad-side__foot">
        <div>OneSite 3.0 · Rust</div>
        <button class="ad-btn ad-btn--ghost ad-btn--sm" type="button" onclick={() => navigate('/')}>查看门户</button>
      </div>
    </aside>

    <div class="ad-main">
      <header class="ad-top">
        <button class="ad-icon-btn ad-menu-btn" type="button" aria-label="打开导航" onclick={() => (drawerOpen = true)}>
          <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" aria-hidden="true">
            <use href="#i-menu" />
          </svg>
        </button>

        <div class="ad-top__titles">
          <h1 class="ad-top__title">{activeMeta.label}</h1>
          <p class="ad-top__sub">{activeMeta.desc}</p>
        </div>

        <div class="ad-top__actions">
          <button class="ad-icon-btn" type="button" aria-label="切换深浅色" title="切换深浅色" onclick={toggleTheme}>
            <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <use href={colorMode === 'dark' ? '#i-sun' : '#i-moon'} />
            </svg>
          </button>

          <div class="ad-user">
            <span class="ad-user__avatar">{user.username.slice(0, 1).toUpperCase()}</span>
            <span class="ad-user__name">{user.username}</span>
            <span class="ad-user__role">{user.role === 'admin' ? '管理员' : '普通用户'}</span>
          </div>

          <button class="ad-icon-btn" type="button" aria-label="退出登录" title="退出登录" onclick={handleLogout}>
            <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <use href="#i-logout" />
            </svg>
          </button>
        </div>
      </header>

      <main class="ad-content">
        {#key revision}
          {#if tab === 'overview'}
            <OverviewView onnavigate={(next) => go(next)} />
          {:else if tab === 'sites'}
            <SitesView onchanged={bump} />
          {:else if tab === 'categories'}
            <CategoriesView onchanged={bump} />
          {:else if tab === 'users'}
            <UsersView currentUserId={user.id} />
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
{/if}

<style>
  .ad-menu-btn {
    display: none;
  }

  @media (max-width: 960px) {
    .ad-menu-btn {
      display: grid;
    }
  }
</style>
