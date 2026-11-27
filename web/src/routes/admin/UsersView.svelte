<script lang="ts">
  /** 用户管理：列表、创建账号、重置密码。 */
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

  let showCreate = $state(false);
  let newName = $state('');
  let newPassword = $state('');
  let newRole = $state('user');
  let saving = $state(false);
  let formError = $state('');

  let resetTarget = $state<User | null>(null);
  let resetPassword = $state('');
  let forceChange = $state(true);

  async function load(): Promise<void> {
    loading = true;
    error = '';
    try {
      const result = await api.listUsers();
      users = result.items;
    } catch (err) {
      error = errorText(err, '用户列表加载失败');
      users = [];
    } finally {
      loading = false;
    }
  }

  function openCreate(): void {
    newName = '';
    newPassword = '';
    newRole = 'user';
    formError = '';
    showCreate = true;
  }

  async function submitCreate(): Promise<void> {
    if (saving) return;
    const username = newName.trim();
    if (!username || !newPassword) {
      formError = '用户名与初始密码均为必填项';
      return;
    }
    if (newPassword.length < 8) {
      formError = '初始密码至少 8 位';
      return;
    }
    saving = true;
    formError = '';
    try {
      await api.createUser({ username, password: newPassword, role: newRole });
      showCreate = false;
      flash = `已创建用户「${username}」`;
      onchanged?.();
      await load();
    } catch (err) {
      formError = errorText(err, '创建用户失败');
    } finally {
      saving = false;
    }
  }

  function openReset(user: User): void {
    resetTarget = user;
    resetPassword = '';
    forceChange = true;
    formError = '';
  }

  async function submitReset(): Promise<void> {
    const target = resetTarget;
    if (!target) return;
    if (resetPassword.length < 8) {
      formError = '新密码至少 8 位';
      return;
    }
    try {
      await api.resetUserPassword(target.id, resetPassword, forceChange);
      resetTarget = null;
      flash = `已重置「${target.username}」的密码`;
      onchanged?.();
      await load();
    } catch (err) {
      formError = errorText(err, '重置密码失败');
    }
  }

  function roleLabel(role: string): string {
    return role === 'admin' ? '管理员' : '普通用户';
  }

  onMount(() => {
    void load();
    return () => undefined;
  });
</script>

<section class="ad-view">
  <div class="ad-toolbar">
    <h2 class="ad-toolbar__title">账号列表</h2>
    <span class="ad-card__hint">共 {users.length} 个账号</span>
    <span class="ad-toolbar__spacer"></span>
    <button class="ad-btn ad-btn--sm" type="button" onclick={() => void load()} disabled={loading}>刷新</button>
    <button class="ad-btn ad-btn--primary" type="button" onclick={openCreate}>创建用户</button>
  </div>

  {#if flash}
    <div class="ad-flash ad-flash--ok" role="status">{flash}</div>
  {/if}
  {#if error}
    <div class="ad-flash ad-flash--err" role="alert">{error}</div>
  {/if}

  <div class="ad-card ad-card--flush">
    {#if loading}
      <div class="ad-empty">正在加载用户…</div>
    {:else if users.length === 0}
      <div class="ad-empty">
        <div class="ad-empty__title">暂无用户</div>
        <div>点击「创建用户」添加新的后台账号。</div>
      </div>
    {:else}
      <div class="ad-table-wrap">
        <table class="ad-table">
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
            {#each users as user (user.id)}
              <tr>
                <td>
                  <div class="ad-cell-title">
                    {user.username}
                    {#if user.id === currentUserId}
                      <span class="ad-badge ad-badge--accent">当前登录</span>
                    {/if}
                  </div>
                  <div class="ad-cell-sub">ID {user.id}</div>
                </td>
                <td>
                  <span class="ad-badge" class:ad-badge--accent={user.role === 'admin'}>{roleLabel(user.role)}</span>
                </td>
                <td>
                  {#if user.must_change_password}
                    <span class="ad-badge ad-badge--warn">待改密</span>
                  {:else}
                    <span class="ad-badge ad-badge--ok">正常</span>
                  {/if}
                </td>
                <td class="ad-table__num">{fmtTime(user.last_login_at)}</td>
                <td>
                  <div class="ad-table__actions">
                    <button class="ad-btn ad-btn--sm" type="button" onclick={() => openReset(user)}>重置密码</button>
                  </div>
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}
  </div>
</section>

{#if showCreate}
  <div class="ad-scrim" role="presentation" onclick={() => (showCreate = false)}></div>
  <form
    class="ad-dialog"
    onsubmit={(event) => {
      event.preventDefault();
      void submitCreate();
    }}
  >
    <div class="ad-dialog__title">创建用户</div>
    {#if formError}
      <div class="ad-flash ad-flash--err" role="alert">{formError}</div>
    {/if}
    <div class="ad-form">
      <div class="ad-form__row">
        <label class="ad-form__label" for="user-name">用户名</label>
        <input id="user-name" class="ad-input" bind:value={newName} autocomplete="off" required />
      </div>
      <div class="ad-form__row">
        <label class="ad-form__label" for="user-pass">初始密码</label>
        <input id="user-pass" class="ad-input" type="password" bind:value={newPassword} autocomplete="new-password" required />
      </div>
      <div class="ad-form__row">
        <label class="ad-form__label" for="user-role">角色</label>
        <select id="user-role" class="ad-select" bind:value={newRole}>
          <option value="user">普通用户</option>
          <option value="admin">管理员</option>
        </select>
      </div>
    </div>
    <div class="ad-dialog__foot">
      <button class="ad-btn" type="button" onclick={() => (showCreate = false)}>取消</button>
      <button class="ad-btn ad-btn--primary" type="submit" disabled={saving}>{saving ? '创建中…' : '创建'}</button>
    </div>
  </form>
{/if}

{#if resetTarget}
  <div class="ad-scrim" role="presentation" onclick={() => (resetTarget = null)}></div>
  <form
    class="ad-dialog"
    onsubmit={(event) => {
      event.preventDefault();
      void submitReset();
    }}
  >
    <div class="ad-dialog__title">重置「{resetTarget.username}」的密码</div>
    {#if formError}
      <div class="ad-flash ad-flash--err" role="alert">{formError}</div>
    {/if}
    <div class="ad-form">
      <div class="ad-form__row ad-form__row--wide">
        <label class="ad-form__label" for="reset-pass">新密码</label>
        <input id="reset-pass" class="ad-input" type="password" bind:value={resetPassword} autocomplete="new-password" required />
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
      <button class="ad-btn" type="button" onclick={() => (resetTarget = null)}>取消</button>
      <button class="ad-btn ad-btn--primary" type="submit">确认重置</button>
    </div>
  </form>
{/if}
