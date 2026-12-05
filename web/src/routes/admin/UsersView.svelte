<script lang="ts">
  /**
   * 管理员账号：后台只保留唯一内置管理员 `admin`。
   *
   * 本页只展示 admin 的账号状态并允许修改 admin 的口令，
   * 不提供任何新增用户 / 新建账号入口，角色也不可编辑。
   */
  import { onMount } from 'svelte';
  import { api } from '$lib/api';
  import type { User } from '$lib/types';
  import { errorText, fmtTime } from '$lib/format';

  interface Props {
    currentUserId?: number;
    onchanged?: () => void;
  }

  let { currentUserId = 0, onchanged }: Props = $props();

  let loading = $state(true);
  let error = $state('');
  let flash = $state('');
  let users = $state<User[]>([]);

  let saving = $state(false);
  let formError = $state('');

  let dialogOpen = $state(false);
  let resetPassword = $state('');
  let confirmPassword = $state('');
  let forceChange = $state(true);

  /** 后台唯一内置管理员：列表只保留 admin，历史遗留的其它账号不展示。 */
  let admin = $derived(users.find((user) => user.username === 'admin') ?? null);

  async function load(): Promise<void> {
    loading = true;
    error = '';
    try {
      const result = await api.listUsers();
      users = result.items.filter((user) => user.username === 'admin');
    } catch (err) {
      error = errorText(err, '管理员账号加载失败');
      users = [];
    } finally {
      loading = false;
    }
  }

  function openReset(): void {
    if (!admin) return;
    resetPassword = '';
    confirmPassword = '';
    forceChange = true;
    formError = '';
    dialogOpen = true;
  }

  function closeDialog(): void {
    if (saving) return;
    dialogOpen = false;
  }

  async function submitReset(): Promise<void> {
    const target = admin;
    if (!target || saving) return;
    if (resetPassword.length < 8) {
      formError = '新密码至少 8 位';
      return;
    }
    if (resetPassword !== confirmPassword) {
      formError = '两次输入的密码不一致';
      return;
    }
    saving = true;
    formError = '';
    try {
      await api.resetUserPassword(target.id, resetPassword, forceChange);
      dialogOpen = false;
      flash = `已修改管理员「${target.username}」的密码`;
      onchanged?.();
      await load();
    } catch (err) {
      formError = errorText(err, '修改密码失败');
    } finally {
      saving = false;
    }
  }

  onMount(() => {
    void load();
    return () => undefined;
  });
</script>

<section class="ad-view">
  <div class="ad-toolbar">
    <h2 class="ad-toolbar__title">管理员账号</h2>
    <span class="ad-card__hint">后台仅保留内置管理员 admin，不支持新增账号</span>
    <span class="ad-toolbar__spacer"></span>
    <button class="ad-btn ad-btn--sm" type="button" onclick={() => void load()} disabled={loading}>刷新</button>
    <button class="ad-btn ad-btn--primary" type="button" onclick={openReset} disabled={loading || !admin}>
      修改密码
    </button>
  </div>

  {#if flash}
    <div class="ad-flash ad-flash--ok" role="status">{flash}</div>
  {/if}
  {#if error}
    <div class="ad-flash ad-flash--err" role="alert">{error}</div>
  {/if}

  <div class="ad-card ad-card--flush">
    {#if loading}
      <div class="ad-empty">正在加载管理员账号…</div>
    {:else if !admin}
      <div class="ad-empty">
        <div class="ad-empty__title">未读取到内置管理员 admin</div>
        <div>正常安装的管理员账号固定为 admin，可点「刷新」重试。</div>
      </div>
    {:else}
      <div class="ad-table-wrap">
        <table class="ad-table ad-table--users">
          <thead>
            <tr>
              <th>用户名</th>
              <th>角色</th>
              <th>状态</th>
              <th>最近登录</th>
              <th style="text-align:right">操作</th>
            </tr>
          </thead>
          <tbody>
            <tr>
              <td>
                <div class="ad-cell-title">
                  {admin.username}
                  {#if admin.id === currentUserId}
                    <span class="ad-badge ad-badge--accent">当前登录</span>
                  {/if}
                </div>
                <div class="ad-cell-sub">系统内置唯一管理员，用户名固定</div>
              </td>
              <td>
                <span class="ad-badge ad-badge--accent">管理员</span>
              </td>
              <td>
                {#if admin.must_change_password}
                  <span class="ad-badge ad-badge--warn">待改密</span>
                {:else}
                  <span class="ad-badge ad-badge--ok">正常</span>
                {/if}
              </td>
              <td class="ad-table__num">{fmtTime(admin.last_login_at)}</td>
              <td>
                <div class="ad-table__actions">
                  <button class="ad-btn ad-btn--sm" type="button" onclick={openReset}>修改密码</button>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    {/if}
  </div>

  <div class="ad-card">
    <div class="ad-card__head">
      <span class="ad-card__title">账号策略</span>
    </div>
    <p class="ad-card__hint">
      后台只有一个内置管理员 <code>admin</code>：用户名固定、不可修改，也不提供新增用户或其它账号的入口。
    </p>
    <p class="ad-card__hint">
      忘记密码时，可在飞牛应用中心对本应用执行升级并勾选「恢复默认密码」，或在终端执行
      <code>onesite-server --reset-password</code>；恢复后密码回到默认值 <code>onesite666</code>、旧会话全部失效，登录后必须先改密。
    </p>
  </div>
</section>

{#if dialogOpen}
  <div class="ad-scrim" role="presentation" onclick={closeDialog}></div>
  <form
    class="ad-dialog"
    onsubmit={(event) => {
      event.preventDefault();
      void submitReset();
    }}
  >
    <div class="ad-dialog__title">修改管理员 admin 的密码</div>
    {#if formError}
      <div class="ad-flash ad-flash--err" role="alert">{formError}</div>
    {/if}
    <div class="ad-form">
      <div class="ad-form__row ad-form__row--wide">
        <label class="ad-form__label" for="reset-pass">新密码</label>
        <input id="reset-pass" class="ad-input" type="password" bind:value={resetPassword} autocomplete="new-password" required />
      </div>
      <div class="ad-form__row ad-form__row--wide">
        <label class="ad-form__label" for="reset-pass-confirm">确认新密码</label>
        <input id="reset-pass-confirm" class="ad-input" type="password" bind:value={confirmPassword} autocomplete="new-password" required />
      </div>
      <div class="ad-form__row">
        <span class="ad-form__label">下次登录须改密</span>
        <button
          class="ad-switch"
          type="button"
          role="switch"
          aria-checked={forceChange}
          aria-label="切换下次登录须改密"
          onclick={() => (forceChange = !forceChange)}
        ></button>
      </div>
    </div>
    <div class="ad-dialog__foot">
      <button class="ad-btn" type="button" onclick={closeDialog} disabled={saving}>取消</button>
      <button class="ad-btn ad-btn--primary" type="submit" disabled={saving}>{saving ? '保存中…' : '确认修改'}</button>
    </div>
  </form>
{/if}
