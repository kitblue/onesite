<script lang="ts">
  import Icon from '$lib/components/Icon.svelte';

  interface Props {
    /** 点击回调：由调用方决定打开弹层的方式 */
    onclick?: () => void;
    /** 自动化测试选择器，前台与后台各自保留原有 testid */
    testid?: string;
    /** 无障碍文案，默认「打赏支持」。按钮不再渲染可见文字，仅保留图标。 */
    label?: string;
  }

  let { onclick, testid = 'donate-btn', label = '打赏支持' }: Props = $props();

  let warmed = false;

  /**
   * 悬停 / 键盘聚焦即预热收款码像素解码。
   * 等到真正点击时缓存已经就绪，弹层就能把窗口和收款码同一帧画出来；
   * 预热带进的是按需 chunk，不增加首屏包体。
   */
  function prewarm(): void {
    if (warmed) return;
    warmed = true;
    void import('$lib/qrPixels')
      .then((mod) => mod.prewarmQr())
      .catch(() => undefined);
  }
</script>

<!-- 前台门户与后台顶栏共用同一个入口按钮：只显示图标，文字仅留在无障碍名称里 -->
<button
  type="button"
  class="donate-btn"
  aria-label={label}
  title={label}
  data-testid={testid}
  onpointerenter={prewarm}
  onfocus={prewarm}
  {onclick}
>
  <Icon name="coffee" size={16} />
</button>

<style>
  .donate-btn {
    display: inline-grid;
    place-items: center;
    flex: none;
    width: 32px;
    height: 32px;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-full, 999px);
    background: var(--surface);
    color: var(--text-secondary);
    line-height: 1;
    cursor: pointer;
    transition:
      background 0.16s ease,
      border-color 0.16s ease,
      color 0.16s ease;
  }

  .donate-btn:hover {
    border-color: var(--accent);
    background: color-mix(in srgb, var(--accent) 12%, transparent);
    color: var(--accent-text);
  }

  .donate-btn:active {
    background: color-mix(in srgb, var(--accent) 18%, transparent);
  }

  .donate-btn:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
</style>
