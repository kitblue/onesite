<script lang="ts">
  /** 站点设置：按分组渲染中文表单，所有改动只留在本地，点「保存修改」批量提交。 */
  import { onMount } from 'svelte';
  import { api } from '$lib/api';
  import { pushToast } from '$lib/stores/toast';
  import { errorText } from '$lib/format';
  import { normalizeIcon } from '$lib/image';
  import CategoryIcon from '$lib/components/CategoryIcon.svelte';
  import { ACCENT_PRESETS, applyAccent, type AccentPreset } from '$lib/theme';

  interface Props {
    onchanged?: () => void;
  }

  let { onchanged }: Props = $props();

  type FieldKind =
    | 'text'
    | 'textarea'
    | 'switch'
    | 'select'
    | 'color'
    | 'number'
    | 'image';

  interface FieldDef {
    key: string;
    label: string;
    kind: FieldKind;
    hint?: string;
    placeholder?: string;
    options?: { value: string; label: string }[];
    /** color 字段可选的预置色板，点击后只写入表单，随保存按钮提交。 */
    presets?: AccentPreset[];
  }

  interface GroupDef {
    id: string;
    title: string;
    desc: string;
    fields: FieldDef[];
  }

  /**
   * 设置分组：按「站点 → 外观 → 门户 → 建站 → 安全 → 运维」的顺序排列，
   * 同一分组内按使用频率从高到低排布，资深配置项一律放在末尾。
   * key 与后端设置键一一对应，重组只改变展示的名称与归属，不影响已保存的值。
   */
  const GROUPS: GroupDef[] = [
    {
      id: 'site',
      title: '站点信息',
      desc: '站点的名称、简介、备案与页脚，决定门户与浏览器标签上的对外展示。',
      fields: [
        { key: 'general.site_name', label: '站点名称', kind: 'text', placeholder: '例如 OneSite', hint: '显示在门户顶部与后台标题，留空则用默认名称' },
        { key: 'general.site_description', label: '站点简介', kind: 'textarea', hint: '显示在门户顶部的一行说明，留空不显示' },
        { key: 'general.icp', label: '备案号', kind: 'text', hint: '显示在门户页脚，留空则不展示备案信息' },
        { key: 'general.footer', label: '页脚文案', kind: 'textarea', hint: '仅支持纯文本，留空使用默认页脚' }
      ]
    },
    {
      id: 'appearance',
      title: '外观与品牌',
      desc: '主题模式、品牌主色与站点 Logo，影响门户和后台的整体观感。',
      fields: [
        {
          key: 'appearance.theme',
          label: '主题模式',
          kind: 'select',
          hint: '默认跟随操作系统的浅色 / 深色偏好',
          options: [
            { value: 'auto', label: '跟随系统' },
            { value: 'light', label: '浅色' },
            { value: 'dark', label: '深色' }
          ]
        },
        {
          key: 'appearance.accent',
          label: '品牌主色',
          kind: 'color',
          hint: '点预置色板一键套用，也可填十六进制颜色值，如 #3b82f6',
          presets: ACCENT_PRESETS
        },
        { key: 'appearance.logo', label: '站点 Logo', kind: 'image', hint: '建议用正方形图片，留空则使用默认图标' },
        {
          key: 'appearance.icon_max_kb',
          label: '图标上传上限（KB）',
          kind: 'text',
          placeholder: '512',
          hint: '站点图标 / Logo 单张大小上限，范围 1–16384 KB'
        }
      ]
    },
    {
      id: 'portal',
      title: '门户展示',
      desc: '门户首页的统计信息与卡片布局。',
      fields: [
        { key: 'portal.show_stats', label: '显示统计数量', kind: 'switch', hint: '在门户顶部展示站点数量与访问次数' },
        {
          key: 'portal.default_view',
          label: '默认视图',
          kind: 'select',
          hint: '访客首次打开门户时的默认排列方式',
          options: [
            { value: 'grid', label: '卡片网格' },
            { value: 'list', label: '列表' }
          ]
        }
      ]
    },
    {
      id: 'upload',
      title: '上传与解压',
      desc: '上传 zip 建站时的大小与条目限制，数值越大越占用磁盘与内存。',
      fields: [
        {
          key: 'hosting.max_upload_mb',
          label: 'zip 上传上限（MB）',
          kind: 'text',
          placeholder: '4096',
          hint: '单次上传 zip 的大小上限，填 0 表示不限制；修改后立即生效'
        },
        {
          key: 'hosting.unzip_max_file_mb',
          label: '解压单文件上限（MB）',
          kind: 'text',
          placeholder: '256',
          hint: '压缩包内单个文件解压后的大小上限，填 0 表示不限制'
        },
        {
          key: 'hosting.unzip_max_total_mb',
          label: '解压总大小上限（MB）',
          kind: 'text',
          placeholder: '2048',
          hint: '单个压缩包解压后的总大小上限，填 0 表示不限制'
        },
        {
          key: 'hosting.unzip_max_entries',
          label: '解压文件数上限',
          kind: 'text',
          placeholder: '5000',
          hint: '单个压缩包允许的文件条目数，填 0 表示不限制'
        },
        {
          key: 'hosting.keep_zip',
          label: '保留上传的压缩包',
          kind: 'switch',
          hint: '建站后归档原始 zip，便于回溯与重建站点，会额外占用磁盘'
        }
      ]
    },
    {
      id: 'serving',
      title: '站点访问',
      desc: '站点被访问时的默认首页、单页应用回退与跨域隔离策略。',
      fields: [
        { key: 'hosting.index_file', label: '默认首页文件', kind: 'text', placeholder: 'index.html', hint: '访问站点根路径时返回的文件名' },
        {
          key: 'hosting.spa_fallback',
          label: '单页应用回退',
          kind: 'switch',
          hint: '开启后访问不存在的路径统一回退到默认首页，适配 Vue / React 等前端路由'
        },
        {
          key: 'hosting.cross_origin_isolation',
          label: '跨域隔离（COOP/COEP）',
          kind: 'switch',
          hint: '开启后输出 COOP/COEP 响应头，WASM 多线程仿真才能使用 SharedArrayBuffer；页面若引用站外资源会被同源策略拦截，按需开启'
        }
      ]
    },
    {
      id: 'security',
      title: '安全与访问控制',
      desc: '登录会话与反向代理相关配置；下拉留空即沿用启动配置文件中的取值。',
      fields: [
        {
          key: 'security.session_ttl_hours',
          label: '登录有效期（小时）',
          kind: 'text',
          placeholder: '跟随启动配置',
          hint: '登录会话的保持时长，填 1–87600 的整数；留空沿用启动配置'
        },
        {
          key: 'security.cookie_secure',
          label: 'Cookie Secure 标记',
          kind: 'select',
          options: [
            { value: '', label: '跟随启动配置' },
            { value: 'true', label: '总是开启' },
            { value: 'false', label: '关闭' }
          ],
          hint: 'HTTPS 部署建议开启；纯 HTTP 环境下开启会导致无法登录'
        },
        {
          key: 'security.trust_proxy_headers',
          label: '信任反向代理头',
          kind: 'select',
          options: [
            { value: '', label: '跟随启动配置' },
            { value: 'true', label: '开启' },
            { value: 'false', label: '关闭' }
          ],
          hint: '部署在 Nginx / 隧道等反向代理之后时开启，用于记录真实客户端 IP'
        }
      ]
    },
    {
      id: 'advanced',
      title: '日志与运维',
      desc: '运行日志的滚动策略，排障时才需要调整。',
      fields: [
        {
          key: 'advanced.log_max_mb',
          label: '日志文件上限（MB）',
          kind: 'text',
          placeholder: '8',
          hint: '单个日志文件的大小上限，范围 1–4096 MB，超出后自动轮转'
        }
      ]
    }
  ];

  let loading = $state(true);
  let saving = $state(false);
  let loadError = $state('');
  /** 表单当前值：改动只留在本地，点「保存修改」才落库。 */
  let flat = $state<Record<string, string>>({});
  /** 服务端已保存的值：脏检查基准与「放弃修改」的还原目标。 */
  let saved = $state<Record<string, string>>({});

  function valueOf(field: FieldDef): string {
    return flat[field.key] ?? '';
  }

  function boolOf(field: FieldDef): boolean {
    const value = (flat[field.key] ?? '').toLowerCase();
    return value === 'true' || value === '1' || value === 'yes';
  }

  async function load(): Promise<void> {
    loading = true;
    loadError = '';
    try {
      const payload = await api.getSettings();
      flat = { ...payload.flat };
      saved = { ...payload.flat };
    } catch (err) {
      loadError = errorText(err, '设置读取失败');
    } finally {
      loading = false;
    }
  }

  /** 归一化取值：文本类去首尾空白，开关/下拉按原值比较。 */
  function normalize(field: FieldDef, value: string): string {
    return field.kind === 'switch' || field.kind === 'select' ? value : value.trim();
  }

  /** 待保存的字段：本地值与服务端已保存值不一致的项。 */
  const dirty = $derived.by(() => {
    const patch: Record<string, string> = {};
    for (const group of GROUPS) {
      for (const field of group.fields) {
        const current = flat[field.key];
        if (current === undefined) continue;
        const next = normalize(field, current);
        if (next !== (saved[field.key] ?? '')) patch[field.key] = next;
      }
    }
    return patch;
  });

  const dirtyCount = $derived(Object.keys(dirty).length);

  /** 一次性提交全部改动；后端 PUT /api/settings 支持批量键值写入。 */
  async function saveAll(): Promise<void> {
    const patch = dirty;
    const keys = Object.keys(patch);
    if (keys.length === 0) {
      pushToast('没有需要保存的修改', 'info');
      return;
    }
    saving = true;
    try {
      await api.putSettings(patch);
      saved = { ...saved, ...patch };
      flat = { ...flat, ...patch };
      pushToast(`已保存 ${keys.length} 项设置`, 'success');
      onchanged?.();
    } catch (err) {
      pushToast(`保存失败：${errorText(err, '未知错误')}`, 'error');
    } finally {
      saving = false;
    }
  }

  /** 放弃本地改动，回到服务端已保存的值（主色预览同步还原）。 */
  function revert(): void {
    flat = { ...saved };
    applyAccent(saved['appearance.accent'] ?? '');
    pushToast('已放弃未保存的修改', 'info');
  }

  /** 该分组是否存在待保存的修改。 */
  function isDirty(group: GroupDef): boolean {
    return group.fields.some((field) => {
      const current = flat[field.key];
      if (current === undefined) return false;
      return normalize(field, current) !== (saved[field.key] ?? '');
    });
  }

  function setText(field: FieldDef, value: string): void {
    flat = { ...flat, [field.key]: value };
    previewAccent(field, value);
  }

  /** 主色改动直接作用到 CSS 变量，选完立即能看到效果；落库仍走保存按钮。 */
  function previewAccent(field: FieldDef, value: string): void {
    if (field.key === 'appearance.accent') applyAccent(value);
  }

  /** 点预置色板：只写入表单并预览，等「保存修改」统一提交。 */
  function pickPreset(field: FieldDef, value: string): void {
    flat = { ...flat, [field.key]: value };
    previewAccent(field, value);
  }

  function setSwitch(field: FieldDef): void {
    flat = { ...flat, [field.key]: boolOf(field) ? 'false' : 'true' };
  }

  function setSelect(field: FieldDef, value: string): void {
    flat = { ...flat, [field.key]: value };
  }

  /** 图片类设置（如站点 Logo）：上传进数据库图标库，设置值只记 `/icon-library/<id>`。 */
  let logoInput = $state<HTMLInputElement | null>(null);
  let logoUploading = $state(false);

  async function uploadImage(field: FieldDef, files: FileList | null): Promise<void> {
    const file = files?.[0];
    if (!file) return;
    logoUploading = true;
    try {
      // Logo 也走统一缩放：进库前压到 256px 内，避免原图几十 MB 撑大数据库
      const scaled = await normalizeIcon(file);
      const created = await api.uploadIconLibrary(scaled, scaled.name || 'logo.png');
      setText(field, created.url);
      pushToast('图片已上传，记得点「保存修改」', 'success');
    } catch (err) {
      pushToast(`上传失败：${errorText(err, '未知错误')}`, 'error');
    } finally {
      logoUploading = false;
      if (logoInput) logoInput.value = '';
    }
  }

  const groupCount = $derived(GROUPS.filter((group) => group.fields.some((field) => field.key in flat)).length);

  onMount(() => {
    void load();
    /** 有未保存改动时拦截关闭/刷新，避免直接丢掉刚改的内容。 */
    const guard = (event: BeforeUnloadEvent) => {
      if (dirtyCount === 0) return;
      event.preventDefault();
      event.returnValue = '';
    };
    window.addEventListener('beforeunload', guard);
    return () => window.removeEventListener('beforeunload', guard);
  });
</script>

<section class="ad-view">
  <div class="ad-toolbar">
    <h2 class="ad-toolbar__title">站点设置</h2>
    <span class="ad-card__hint">
      {#if dirtyCount > 0}共 {groupCount} 组 · 已修改 {dirtyCount} 项，点「保存修改」后生效{:else}共 {groupCount} 组 · 修改需手动保存{/if}
    </span>
    <span class="ad-toolbar__spacer"></span>
    <button
      class="ad-btn ad-btn--sm"
      type="button"
      onclick={revert}
      disabled={loading || saving || dirtyCount === 0}>放弃修改</button
    >
    <button class="ad-btn ad-btn--sm" type="button" onclick={() => void load()} disabled={loading || saving}
      >重新读取</button
    >
    <button
      class="ad-btn ad-btn--sm ad-btn--primary"
      type="button"
      onclick={() => void saveAll()}
      disabled={loading || saving || dirtyCount === 0}
    >
      {saving ? '保存中…' : '保存修改'}
    </button>
  </div>

  {#if loadError}
    <div class="ad-flash ad-flash--err" role="alert">{loadError}</div>
  {/if}

  {#if loading}
    <div class="ad-card"><div class="ad-empty">正在加载设置…</div></div>
  {:else}
    {#each GROUPS as group (group.id)}
      <div class="ad-card ad-settings-group">
        <div class="ad-card__head">
          <div>
            <div class="ad-card__title">{group.title}</div>
            <div class="ad-card__hint">{group.desc}</div>
          </div>
          {#if isDirty(group)}
            <span class="ad-badge ad-badge--warn">未保存</span>
          {:else}
            <span class="ad-badge ad-badge--ok">已保存</span>
          {/if}
        </div>
        <div class="ad-form ad-form--settings">
          {#each group.fields as field (field.key)}
            <div class="ad-form__row ad-form__row--wide">
              <label class="ad-form__label" for={field.key}>
                {field.label}
                {#if field.hint}<span class="ad-form__hint">{field.hint}</span>{/if}
              </label>
              {#if field.kind === 'switch'}
                <button
                  class="ad-switch"
                  type="button"
                  role="switch"
                  aria-checked={boolOf(field)}
                  aria-label={field.label}
                  onclick={() => setSwitch(field)}
                ></button>
              {:else if field.kind === 'select'}
                <select
                  id={field.key}
                  class="ad-select"
                  value={valueOf(field)}
                  onchange={(event) => setSelect(field, (event.currentTarget as HTMLSelectElement).value)}
                >
                  {#each field.options ?? [] as option (option.value)}
                    <option value={option.value}>{option.label}</option>
                  {/each}
                </select>
              {:else if field.kind === 'image'}
                <div style="display:flex;gap:10px;align-items:center;width:100%">
                  <span
                    style="display:inline-flex;align-items:center;justify-content:center;width:40px;height:40px;border-radius:8px;border:1px solid rgba(127,127,127,.28);flex:none;overflow:hidden"
                  >
                    {#if valueOf(field)}
                      <img
                        src={valueOf(field)}
                        alt=""
                        width="36"
                        height="36"
                        style="object-fit:contain"
                      />
                    {:else}
                      <CategoryIcon icon="star" size={20} />
                    {/if}
                  </span>
                  <input
                    id={field.key}
                    class="ad-input"
                    readonly
                    value={valueOf(field)}
                    placeholder="未设置"
                    title={valueOf(field)}
                  />
                  <div style="display:flex;gap:6px;flex:none">
                    <button class="ad-btn ad-btn--sm" type="button" onclick={() => logoInput?.click()} disabled={logoUploading}
                      >{logoUploading ? '上传中…' : '上传图片'}</button
                    >
                    {#if valueOf(field)}
                      <button class="ad-btn ad-btn--sm" type="button" onclick={() => setText(field, '')}>清除</button>
                    {/if}
                  </div>
                  <input
                    bind:this={logoInput}
                    type="file"
                    style="display:none"
                    accept="image/png,image/jpeg,image/gif,image/webp,image/x-icon,image/svg+xml"
                    onchange={(event) => void uploadImage(field, (event.currentTarget as HTMLInputElement).files)}
                  />
                </div>
                <div class="ad-form__hint" style="margin-top:6px">
                  图片直接存进数据库文件，数据目录里不会多出图片；{field.hint ?? ''}
                </div>
              {:else if field.kind === 'textarea'}
                <textarea
                  id={field.key}
                  class="ad-input ad-textarea"
                  rows="2"
                  placeholder={field.placeholder ?? ''}
                  value={valueOf(field)}
                  oninput={(event) => setText(field, (event.currentTarget as HTMLTextAreaElement).value)}
                ></textarea>
              {:else if field.kind === 'color'}
                <div class="ad-color-row">
                  <input
                    id={field.key}
                    class="ad-input"
                    type="color"
                    style="width:56px;padding:2px"
                    value={valueOf(field) || '#3b82f6'}
                    oninput={(event) => setText(field, (event.currentTarget as HTMLInputElement).value)}
                  />
                  <input
                    class="ad-input"
                    value={valueOf(field)}
                    placeholder="#3b82f6"
                    oninput={(event) => setText(field, (event.currentTarget as HTMLInputElement).value)}
                  />
                </div>
                {#if field.presets?.length}
                  <div class="ad-swatches" role="group" aria-label={`${field.label}：预置色板`}>
                    {#each field.presets as preset (preset.value)}
                      <button
                        type="button"
                        class="ad-swatch"
                        class:is-active={(valueOf(field) || '').toLowerCase() === preset.value}
                        style={`--swatch:${preset.value}`}
                        title={`${preset.label} ${preset.value}`}
                        aria-label={`${preset.label} ${preset.value}`}
                        aria-pressed={(valueOf(field) || '').toLowerCase() === preset.value}
                        onclick={() => pickPreset(field, preset.value)}
                      >
                        <span class="ad-swatch__dot"></span>
                        <span class="ad-swatch__name">{preset.label}</span>
                      </button>
                    {/each}
                  </div>
                {/if}
              {:else}
                <input
                  id={field.key}
                  class="ad-input"
                  placeholder={field.placeholder ?? ''}
                  value={valueOf(field)}
                  oninput={(event) => setText(field, (event.currentTarget as HTMLInputElement).value)}
                />
              {/if}
            </div>
          {/each}
        </div>
      </div>
    {/each}
  {/if}
</section>
