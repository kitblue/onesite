<script lang="ts">
  import Icon from '$lib/components/Icon.svelte';

  interface Props {
    /** 点击回调：由调用方决定打开弹层的方式 */
    onclick?: () => void;
    /** 自动化测试选择器，前台与后台各自保留原有 testid */
    testid?: string;
    /** 文案，默认「打赏」 */
    label?: string;
  }

  let { onclick, testid = 'donate-btn', label = '打赏' }: Props = $props();
</script>

<!-- 前台门户与后台顶栏共用同一个入口按钮，保证位置、尺寸、图标与配色完全一致 -->
<button
  type="button"
  class="donate-btn"
  aria-label="打赏支持"
  title="打赏支持"
  data-testid={testid}
  {onclick}
>
  <Icon name="coffee" size={15} />
  <span class="donate-btn__text">{label}</span>
</button>

<style>
  .donate-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 32px;
    padding: 0 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius-full, 999px);
    background: var(--surface);
    color: var(--text-secondary);
    font-family: inherit;
    font-size: var(--text-xs);
    font-weight: var(--weight-medium);
    line-height: 1;
    white-space: nowrap;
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

  .donate-btn__text {
    display: inline-block;
  }

  @media (max-width: 480px) {
    .donate-btn {
      padding: 0 10px;
    }

    .donate-btn__text {
      display: none;
    }
  }
</style>
