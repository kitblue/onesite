<script lang="ts">
  /**
   * 品牌图标：与应用图标（`fnos/ui/images/icon_256.png`）同一套视觉——
   * 深空紫到海蓝的圆角底、白色列表卡片、右下角青色圆形闪电徽标。
   *
   * 用内联 SVG 而不是位图：矢量在任何 DPI 下都锐利，且不产生额外的静态资源
   * 请求（应用图标 PNG 只服务于飞牛应用中心，不进入 web 产物）。
   * 同一页面可能同时出现多个实例，渐变 id 用实例级后缀，避免 id 冲突。
   */
  interface Props {
    /** 边长（px），默认与顶栏品牌标记同尺寸 */
    size?: number;
  }

  let { size = 34 }: Props = $props();

  const uid = Math.random().toString(36).slice(2, 8);
  const bgId = `bm-bg-${uid}`;
  const badgeId = `bm-badge-${uid}`;
</script>

<svg
  class="brand-mark"
  width={size}
  height={size}
  viewBox="0 0 32 32"
  fill="none"
  aria-hidden="true"
  focusable="false"
>
  <defs>
    <linearGradient id={bgId} x1="0.12" y1="0" x2="0.42" y2="1">
      <stop offset="0" stop-color="#12123a" />
      <stop offset="0.5" stop-color="#1b2a66" />
      <stop offset="1" stop-color="#0e6aa6" />
    </linearGradient>
    <linearGradient id={badgeId} x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="#19cdd8" />
      <stop offset="1" stop-color="#0a9ab8" />
    </linearGradient>
  </defs>

  <rect width="32" height="32" rx="7.6" fill={`url(#${bgId})`} />
  <rect x="5.6" y="5.8" width="14.8" height="13.8" rx="2.6" fill="#f7fbff" opacity="0.96" />
  <circle cx="7.9" cy="9.7" r="0.95" fill="#2d70bf" />
  <circle cx="7.9" cy="12.7" r="0.95" fill="#2d70bf" />
  <circle cx="7.9" cy="15.7" r="0.95" fill="#2d70bf" />
  <rect x="9.9" y="8.85" width="8" height="1.7" rx="0.85" fill="#2d70bf" />
  <rect x="9.9" y="11.85" width="8" height="1.7" rx="0.85" fill="#2d70bf" />
  <rect x="9.9" y="14.85" width="5.6" height="1.7" rx="0.85" fill="#2d70bf" />

  <circle
    cx="22.5"
    cy="22.4"
    r="6.5"
    fill={`url(#${badgeId})`}
    stroke="#ffffff"
    stroke-width="1.2"
  />
  <path d="M23.9 18.3 19.7 23.3h2.5l-1 3.5 4.3-5.2h-2.5z" fill="#ffffff" />
</svg>

<style>
  .brand-mark {
    display: block;
    /* 尺寸交给外层容器（顶栏 34px、移动端 26px、后台登录 40px），
       图标只负责填满它，避免各处再维护一套尺寸 */
    width: 100%;
    height: 100%;
    border-radius: inherit;
  }
</style>
