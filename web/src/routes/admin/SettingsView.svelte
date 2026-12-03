<script lang="ts">
  /** 站点设置：按分组渲染中文表单，开关/下拉即时保存，文本输入防抖保存。 */
  import { onMount } from 'svelte';
  import { api } from '$lib/api';
  import { pushToast } from '$lib/stores/toast';
  import { errorText } from '$lib/format';
  import IconPicker from '$lib/components/IconPicker.svelte';
  import { ACCENT_PRESETS, applyAccent, type AccentPreset } from '$lib/theme';

  interface Props {
    onchanged?: () => void;
  }

  let { onchanged }: Props = $props();

  type FieldKind = 'text' | 'textarea' | 'switch' | 'select' | 'color' | 'number' | 'icon';

  interface FieldDef {
    key: string;
    label: string;
    kind: FieldKind;
    hint?: string;
    placeholder?: string;
    options?: { value: string; label: string }[];
    /** color 字段可选的预置色板，点击即写入并立即保存。 */
    presets?: AccentPreset[];
  }

  interface GroupDef {
    id: string;
    title: string;
    desc: string;
    fields: FieldDef[];
  }

  const GROUPS: GroupDef[] = [
    {
      id: 'general',
      title: '基础信息',
      desc: '站点名称、描述与页脚等对外展示的基础文案。',
      fields: [
        { key: 'general.site_name', label: '站点名称', kind: 'text', placeholder: '例如 OneSite' },
        { key: 'general.site_description', label: '站点描述', kind: 'textarea', hint: '显示在门户顶部的一行说明' },
        { key: 'general.icp', label: '备案号', kind: 'text', hint: '留空则不显示备案信息' },
        { key: 'general.footer', label: '页脚文案', kind: 'textarea', hint: '支持纯文本，留空使用默认页脚' }
      ]
    },
    {
      id: 'appearance',
      title: '外观主题',
      desc: '主题模式、主色调与站点 Logo。',
      fields: [
        {
          key: 'appearance.theme',
          label: '主题模式',
          kind: 'select',
          options: [
            { value: 'auto', label: '跟随系统' },
            { value: 'light', label: '浅色' },
            { value: 'dark', label: '深色' }
          ]
        },
        {
          key: 'appearance.accent',
          label: '主题主色',
          kind: 'color',
          hint: '点预置色板一键套用，也可填十六进制颜色值，如 #3b82f6',
          presets: ACCENT_PRESETS
        },
        { key: 'appearance.logo', label: '站点 Logo', kind: 'icon', hint: '留空则使用默认图标' },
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
      id: 'hosting',
      title: '站点托管',
      desc: '托管静态站点时的默认行为与解压限制。',
      fields: [
        {
          key: 'hosting.max_upload_mb',
          label: 'zip 上传上限（MB）',
          kind: 'text',
          placeholder: '4096',
          hint: '上传 zip 建站的单次大小上限，填 0 表示不限制；修改后立即生效，大站点可直接调大'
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
        { key: 'hosting.index_file', label: '默认首页文件', kind: 'text', placeholder: 'index.html' },
        {
          key: 'hosting.spa_fallback',
          label: '单页应用回退',
          kind: 'switch',
          hint: '开启后找不到文件时统一回退到首页文件'
        },
        {
          key: 'hosting.cross_origin_isolation',
          label: '跨域隔离（COOP/COEP）',
          kind: 'switch',
          hint: '开启后输出 COOP/COEP 响应头，WASM 多线程仿真才能使用 SharedArrayBuffer；页面若引用站外资源会被同源策略拦截，按需开启'
        },
        {
          key: 'hosting.keep_zip',
          label: '保留原始压缩包',
          kind: 'switch',
          hint: '建站后归档上传的 zip，便于回溯与重建站点'
        }
      ]
    },
    {
      id: 'portal',
      title: '门户展示',
      desc: '门户首页的统计信息与默认布局。',
      fields: [
        { key: 'portal.show_stats', label: '显示统计数量', kind: 'switch', hint: '在门户顶部展示站点与访问数量' },
        {
          key: 'portal.default_view',
          label: '默认视图',
          kind: 'select',
          options: [
            { value: 'grid', label: '卡片网格' },
            { value: 'list', label: '列表' }
          ]
        }
      ]
    },
    {
      id: 'backup',
      title: '备份与恢复',
      desc: '数据库备份的存放位置与导入限制。',
      fields: [
        {
          key: 'backup.max_import_mb',
          label: '备份导入上限（MB）',
          kind: 'text',
          placeholder: '64',
          hint: '导入备份文件的大小上限，填 0 表示不限制'
        },
        {
          key: 'backup.dir',
          label: '备份目录',
          kind: 'text',
          placeholder: '${APPSHARE}/backups',
          hint: '支持 ${APPSHARE} / ${VOL} 变量；留空使用默认目录，也可在「数据目录」页设置'
        }
      ]
    },
    {
      id: 'security',
      title: '安全与访问',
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
      title: '日志与高级',
      desc: '运行日志的滚动策略。',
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
  let loadError = $state('');
  /** 表单当前值（用户可编辑，随输入即时变化）。 */
  let flat = $state<Record<string, string>>({});
  /** 服务端已确认的值，作为脏检查基准与失败回滚依据。 */
  let saved = $state<Record<string, string>>({});
  let pendingKeys = $state<string[]>([]);
  const timers = new Map<string, ReturnType<typeof setTimeout>>();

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

  /**
   * 提交单个设置项。
   * 脏检查基准是服务端已确认值 saved（而非被提前改写的 flat），
   * 因此每次真实修改都会发出 PUT；失败时把 UI 回滚到 saved 并提示。
   */
  async function save(key: string, value: string): Promise<void> {
    if ((saved[key] ?? '') === value) return;
    pendingKeys = [...new Set([...pendingKeys, key])];
    try {
      await api.putSettings({ [key]: value });
      saved = { ...saved, [key]: value };
      flat = { ...flat, [key]: value };
      pushToast(`已保存：${labelOf(key)}`, 'success');
      onchanged?.();
    } catch (err) {
      flat = { ...flat, [key]: saved[key] ?? '' };
      pushToast(`保存失败：${errorText(err, '未知错误')}`, 'error');
    } finally {
      pendingKeys = pendingKeys.filter((item) => item !== key);
    }
  }

  /** 该分组是否存在尚未落库的修改。 */
  function isDirty(group: GroupDef): boolean {
    return group.fields.some((field) => (flat[field.key] ?? '') !== (saved[field.key] ?? ''));
  }

  function labelOf(key: string): string {
    for (const group of GROUPS) {
      const found = group.fields.find((field) => field.key === key);
      if (found) return found.label;
    }
    return key.split('.').pop() ?? key;
  }

  function schedule(key: string, value: string): void {
    const timer = timers.get(key);
    if (timer) clearTimeout(timer);
    timers.set(
      key,
      setTimeout(() => {
        timers.delete(key);
        void save(key, value);
      }, 700)
    );
  }

  function flush(key: string): void {
    const timer = timers.get(key);
    if (timer) {
      clearTimeout(timer);
      timers.delete(key);
    }
    void save(key, (flat[key] ?? '').trim());
  }

  function setText(field: FieldDef, value: string): void {
    flat = { ...flat, [field.key]: value };
    previewAccent(field, value);
    schedule(field.key, value);
  }

  /** 主色改动直接作用到 CSS 变量，选完立即能看到效果；落库仍走 save。 */
  function previewAccent(field: FieldDef, value: string): void {
    if (field.key === 'appearance.accent') applyAccent(value);
  }

  /** 点预置色板：立即写入并保存，不等输入防抖。 */
  function pickPreset(field: FieldDef, value: string): void {
    flat = { ...flat, [field.key]: value };
    previewAccent(field, value);
    flush(field.key);
  }

  function setSwitch(field: FieldDef): void {
    flat = { ...flat, [field.key]: boolOf(field) ? 'false' : 'true' };
    void save(field.key, flat[field.key]);
  }

  function setSelect(field: FieldDef, value: string): void {
    flat = { ...flat, [field.key]: value };
    void save(field.key, value);
  }

  const groupCount = $derived(GROUPS.filter((group) => group.fields.some((field) => field.key in flat)).length);

  onMount(() => {
    void load();
    return () => {
      for (const timer of timers.values()) clearTimeout(timer);
      timers.clear();
    };
  });
</script>

<section class="ad-view">
  <div class="ad-toolbar">
    <h2 class="ad-toolbar__title">站点设置</h2>
    <span class="ad-card__hint">共 {groupCount} 组 · 修改后自动保存</span>
    <span class="ad-toolbar__spacer"></span>
    <button class="ad-btn ad-btn--sm" type="button" onclick={() => void load()} disabled={loading}>重新读取</button>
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
          {#if group.fields.some((field) => pendingKeys.includes(field.key))}
            <span class="ad-badge ad-badge--warn">保存中…</span>
          {:else if isDirty(group)}
            <span class="ad-badge ad-badge--warn">待保存</span>
          {:else}
            <span class="ad-badge ad-badge--ok">已同步</span>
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
              {:else if field.kind === 'icon'}
                <IconPicker
                  inputId={field.key}
                  value={valueOf(field)}
                  onchange={(next) => {
                    flat = { ...flat, [field.key]: next };
                    schedule(field.key, next);
                  }}
                />
              {:else if field.kind === 'textarea'}
                <textarea
                  id={field.key}
                  class="ad-input ad-textarea"
                  rows="2"
                  placeholder={field.placeholder ?? ''}
                  value={valueOf(field)}
                  oninput={(event) => setText(field, (event.currentTarget as HTMLTextAreaElement).value)}
                  onblur={() => flush(field.key)}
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
                    onblur={() => flush(field.key)}
                  />
                  <input
                    class="ad-input"
                    value={valueOf(field)}
                    placeholder="#3b82f6"
                    oninput={(event) => setText(field, (event.currentTarget as HTMLInputElement).value)}
                    onblur={() => flush(field.key)}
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
                  onblur={() => flush(field.key)}
                />
              {/if}
            </div>
          {/each}
        </div>
      </div>
    {/each}
  {/if}
</section>
