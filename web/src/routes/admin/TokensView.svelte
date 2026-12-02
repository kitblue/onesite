<script lang="ts">
  /** API 令牌：给 AI 辅助工具 / 脚本签发长期凭据，替代抓浏览器 Cookie。 */
  import { onMount } from 'svelte';
  import { api } from '$lib/api';
  import type { ApiToken } from '$lib/types';
  import { errorText, fmtTime } from '$lib/format';

  interface Props {
    onchanged?: () => void;
  }

  let { onchanged }: Props = $props();

  let loading = $state(true);
  let error = $state('');
  let flash = $state('');
  let items = $state<ApiToken[]>([]);

  let showCreate = $state(false);
  let formName = $state('');
  let formWrite = $state(true);
  let formDays = $state('0');
  let saving = $state(false);
  let formError = $state('');

  /** 新建成功后的一次性明文，只在这里出现。 */
  let issued = $state<{ name: string; token: string; scopes: string[] } | null>(null);
  let copied = $state(false);

  let revokeTarget = $state<ApiToken | null>(null);

  /** 站点根地址，用于生成示例命令。 */
  let origin = $state('');

  async function load(): Promise<void> {
    loading = true;
    error = '';
    try {
      const result = await api.listTokens();
      items = result.items;
    } catch (err) {
      error = errorText(err, '令牌列表加载失败');
      items = [];
    } finally {
      loading = false;
    }
  }

  function openCreate(): void {
    formName = '';
    formWrite = true;
    formDays = '0';
    formError = '';
    showCreate = true;
  }

  async function submitCreate(): Promise<void> {
    if (saving) return;
    const name = formName.trim();
    if (!name) {
      formError = '给令牌起个名字，方便日后认出是给哪个工具用的';
      return;
    }
    saving = true;
    formError = '';
    try {
      const result = await api.createToken({
        name,
        scopes: formWrite ? ['read', 'write'] : ['read'],
        expires_in_days: Number(formDays) || 0
      });
      showCreate = false;
      issued = { name, token: result.token, scopes: result.scopes };
      copied = false;
      flash = `已签发令牌「${name}」，明文只显示这一次`;
      onchanged?.();
      await load();
    } catch (err) {
      formError = errorText(err, '签发令牌失败');
    } finally {
      saving = false;
    }
  }

  async function copyToken(): Promise<void> {
    if (!issued) return;
    try {
      await navigator.clipboard.writeText(issued.token);
      copied = true;
    } catch {
      formError = '浏览器未授权剪贴板，请手动选中复制';
    }
  }

  async function submitRevoke(): Promise<void> {
    const target = revokeTarget;
    if (!target) return;
    try {
      await api.revokeToken(target.id);
      revokeTarget = null;
      flash = `已吊销令牌「${target.name}」`;
      onchanged?.();
      await load();
    } catch (err) {
      formError = errorText(err, '吊销令牌失败');
    }
  }

  function scopeLabel(scopes: string[]): string {
    return scopes.includes('write') ? '读写' : '只读';
  }

  function expiryLabel(token: ApiToken): string {
    if (!token.expires_at) return '长期有效';
    return fmtTime(token.expires_at);
  }

  onMount(() => {
    origin = window.location.origin;
    void load();
    return () => undefined;
  });
</script>

<section class="ad-view">
  <div class="ad-toolbar">
    <h2 class="ad-toolbar__title">API 令牌</h2>
    <span class="ad-card__hint">共 {items.length} 个令牌</span>
    <span class="ad-toolbar__spacer"></span>
    <button class="ad-btn ad-btn--sm" type="button" onclick={() => void load()} disabled={loading}>刷新</button>
    <button class="ad-btn ad-btn--primary" type="button" onclick={openCreate}>签发令牌</button>
  </div>

  <div class="ad-card">
    <div class="ad-card__hint">
      给 AI 辅助工具或脚本用的长期凭据：调用接口时带上
      <code>Authorization: Bearer &lt;令牌&gt;</code> 即可，无需登录会话与 CSRF。
      只读令牌可查询站点与目录，读写令牌才能新建、修改、导入站点。令牌明文只在签发时显示一次。
    </div>
  </div>

  {#if flash}
    <div class="ad-flash ad-flash--ok" role="status">{flash}</div>
  {/if}
  {#if error}
    <div class="ad-flash ad-flash--err" role="alert">{error}</div>
  {/if}

  {#if issued}
    <div class="ad-card ad-token-issued">
      <div class="ad-token-issued__head">
        <strong>令牌「{issued.name}」已签发</strong>
        <span class="ad-badge ad-badge--accent">{scopeLabel(issued.scopes)}</span>
      </div>
      <div class="ad-token-issued__hint">请立即复制并保存到调用方配置里，关闭后无法再次查看。</div>
      <div class="ad-token-issued__row">
        <code class="ad-token-issued__code">{issued.token}</code>
        <button class="ad-btn ad-btn--sm" type="button" onclick={() => void copyToken()}>
          {copied ? '已复制' : '复制'}
        </button>
        <button class="ad-btn ad-btn--sm" type="button" onclick={() => (issued = null)}>关闭</button>
      </div>
      <pre class="ad-token-issued__sample">curl -H "Authorization: Bearer {issued.token}" \
  {origin}/api/sites</pre>
    </div>
  {/if}

  <div class="ad-card ad-card--flush">
    {#if loading}
      <div class="ad-empty">正在加载令牌…</div>
    {:else if items.length === 0}
      <div class="ad-empty">
        <div class="ad-empty__title">暂无令牌</div>
        <div>点击「签发令牌」生成一个，交给 AI 助手管理站点。</div>
      </div>
    {:else}
      <div class="ad-table-wrap">
        <table class="ad-table">
          <thead>
            <tr>
              <th>名称</th>
              <th>权限</th>
              <th>创建时间</th>
              <th>最近使用</th>
              <th>有效期至</th>
              <th style="text-align:right">操作</th>
            </tr>
          </thead>
          <tbody>
            {#each items as token (token.id)}
              <tr>
                <td>
                  <div class="ad-cell-title">{token.name}</div>
                  <div class="ad-cell-sub"><code>{token.prefix}…</code></div>
                </td>
                <td>
                  <span class="ad-badge" class:ad-badge--accent={token.scopes.includes('write')}>
                    {scopeLabel(token.scopes)}
                  </span>
                </td>
                <td class="ad-table__num">{fmtTime(token.created_at)}</td>
                <td class="ad-table__num">{token.last_used_at ? fmtTime(token.last_used_at) : '未使用'}</td>
                <td class="ad-table__num">{expiryLabel(token)}</td>
                <td>
                  <div class="ad-table__actions">
                    <button class="ad-btn ad-btn--sm" type="button" onclick={() => (revokeTarget = token)}>
                      吊销
                    </button>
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
    <div class="ad-dialog__title">签发 API 令牌</div>
    {#if formError}
      <div class="ad-flash ad-flash--err" role="alert">{formError}</div>
    {/if}
    <div class="ad-form">
      <div class="ad-form__row ad-form__row--wide">
        <label class="ad-form__label" for="token-name">令牌名称</label>
        <input
          id="token-name"
          class="ad-input"
          bind:value={formName}
          placeholder="例如：AI 助手 / 部署脚本"
          autocomplete="off"
          required
        />
      </div>
      <div class="ad-form__row">
        <span class="ad-form__label">允许修改数据</span>
        <button
          class="ad-switch"
          type="button"
          role="switch"
          aria-checked={formWrite}
          aria-label="切换是否允许修改数据"
          onclick={() => (formWrite = !formWrite)}
        ></button>
      </div>
      <div class="ad-form__row">
        <label class="ad-form__label" for="token-days">有效期</label>
        <select id="token-days" class="ad-select" bind:value={formDays}>
          <option value="0">长期有效</option>
          <option value="30">30 天</option>
          <option value="90">90 天</option>
          <option value="365">1 年</option>
        </select>
      </div>
    </div>
    <div class="ad-dialog__foot">
      <button class="ad-btn" type="button" onclick={() => (showCreate = false)}>取消</button>
      <button class="ad-btn ad-btn--primary" type="submit" disabled={saving}>
        {saving ? '签发中…' : '签发'}
      </button>
    </div>
  </form>
{/if}

{#if revokeTarget}
  <div class="ad-scrim" role="presentation" onclick={() => (revokeTarget = null)}></div>
  <div class="ad-dialog" role="dialog" aria-modal="true">
    <div class="ad-dialog__title">吊销令牌「{revokeTarget.name}」</div>
    <div class="ad-card__hint">吊销后使用该令牌的工具会立即失去访问权限，且无法恢复。</div>
    {#if formError}
      <div class="ad-flash ad-flash--err" role="alert">{formError}</div>
    {/if}
    <div class="ad-dialog__foot">
      <button class="ad-btn" type="button" onclick={() => (revokeTarget = null)}>取消</button>
      <button class="ad-btn ad-btn--primary" type="button" onclick={() => void submitRevoke()}>确认吊销</button>
    </div>
  </div>
{/if}

<style>
  .ad-token-issued {
    border-color: color-mix(in srgb, var(--accent-500) 40%, var(--border));
  }

  .ad-token-issued__head {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    margin-bottom: 6px;
  }

  .ad-token-issued__hint {
    color: var(--text-muted);
    font-size: var(--text-xs);
    margin-bottom: 10px;
  }

  .ad-token-issued__row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-wrap: wrap;
  }

  .ad-token-issued__code {
    flex: 1 1 320px;
    padding: 8px 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--surface-2);
    font-family: var(--font-mono);
    font-size: var(--text-2xs);
    word-break: break-all;
  }

  .ad-token-issued__sample {
    margin: 10px 0 0;
    padding: 10px 12px;
    border-radius: var(--radius-sm);
    background: var(--surface-2);
    color: var(--text-muted);
    font-family: var(--font-mono);
    font-size: var(--text-2xs);
    white-space: pre-wrap;
    word-break: break-all;
  }
</style>
