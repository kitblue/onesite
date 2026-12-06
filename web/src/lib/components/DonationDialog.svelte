<script lang="ts">
  /**
   * 打赏弹层：前台门户与后台共用同一套视觉与交互。
   *
   * 收款码**不引用任何图片文件**：背景层与二维码层由构建期脚本
   * `tools/gen_qr_pixels.py` 从源图生成，编成 base64 载荷常量
   * （`$lib/assets/donationQrPixels`），运行时由 `$lib/qrPixels` 解码出两张位图、
   * 在离屏 canvas 上合成，再经 canvas 2D 的 `putImageData` 按构建期尺寸写回位图。
   * 背景层有损（q90）、二维码层无损（H 级纠错重绘，30% 冗余），该模块按需动态加载，
   * 不进入首屏包体。**不读取后台任何配置**，标题与说明也是固定文案；换图需替换
   * `assets-src/donation_qr.webp` 并重新执行 `tools/gen_qr_pixels.py`。
   * 收款码按**原图整幅**展示（不裁切、不改比例）；弹层宽度随客户端显示器尺寸实时
   * 自适应（宽屏最大 1400px，窄屏按视口宽高双向收敛，始终不超出视口），
   * 点击图片进入全屏放大层，Esc / 点击空白关闭。
   */
  import { onMount } from 'svelte';
  import Icon from '$lib/components/Icon.svelte';
  import DonateSceneFx from '$lib/components/DonateSceneFx.svelte';

  interface Props {
    /** 是否显示弹层。 */
    open: boolean;
    /** 关闭回调。 */
    onClose: () => void;
  }

  let { open, onClose }: Props = $props();

  let zoom = $state(false);
  let retry = $state(0);
  let qrState = $state<'loading' | 'ready' | 'error'>('loading');
  let cardCanvas = $state<HTMLCanvasElement | null>(null);
  let zoomCanvas = $state<HTMLCanvasElement | null>(null);

  /**
   * 卡片显形条件：像素已经落到 canvas 上（或明确失败）。
   * `loading` 期间卡片只做透明占位，不显示任何白底或文字状态层，
   * 因此窗口与收款码是同一帧淡入的，不存在“先出窗口再补图”的分段感。
   */
  const revealed = $derived(qrState !== 'loading');

  /**
   * 首屏空闲时把两层载荷预解码、合成并羽化进模块缓存。
   * 只做一次（约 184KB 的压缩载荷按需加载），首次点开打赏时
   * canvas 可以同步落图，窗口与收款码天然同帧，不会出现空窗口等待。
   */
  onMount(() => {
    const warm = () => void import('$lib/qrPixels').then((mod) => mod.prewarmQr()).catch(() => undefined);
    if (typeof window.requestIdleCallback === 'function') {
      const id = window.requestIdleCallback(warm, { timeout: 2500 });
      return () => window.cancelIdleCallback(id);
    }
    const timer = setTimeout(warm, 1200);
    return () => clearTimeout(timer);
  });

  /** 渲染失败时点一下重试。 */
  function zoomIn(): void {
    if (qrState === 'error') {
      retry += 1;
      return;
    }
    if (qrState === 'ready') zoom = true;
  }

  /** 打开时重置状态；像素数据只在首次打开时解码，之后走模块内缓存。 */
  $effect(() => {
    if (open) {
      zoom = false;
      qrState = 'loading';
    }
  });

  /** 把像素数据画到卡片里的 canvas。 */
  $effect(() => {
    const canvas = cardCanvas;
    if (!open || !canvas) return;
    void retry; // 重试计数变化时重新绘制
    let cancelled = false;
    qrState = 'loading';
    void (async () => {
      try {
        const { paintQrInto } = await import('$lib/qrPixels');
        await paintQrInto(canvas);
        if (!cancelled) qrState = 'ready';
      } catch {
        if (!cancelled) qrState = 'error';
      }
    })();
    return () => {
      cancelled = true;
    };
  });

  /** 放大层同样由像素数据直接绘制。 */
  $effect(() => {
    const canvas = zoomCanvas;
    if (!open || !zoom || !canvas) return;
    void (async () => {
      try {
        const { paintQrInto } = await import('$lib/qrPixels');
        await paintQrInto(canvas);
      } catch {
        zoom = false;
      }
    })();
  });

  function onKeydown(event: KeyboardEvent): void {
    if (!open) return;
    if (event.key !== 'Escape') return;
    event.preventDefault();
    if (zoom) {
      zoom = false;
      return;
    }
    onClose();
  }
</script>

<svelte:window onkeydown={onKeydown} />

{#if open}
  <div
    class="pt-donate-mask"
    role="presentation"
    onclick={(event) => {
      if (event.target === event.currentTarget) onClose();
    }}
  >
    <div
      class="pt-donate-card"
      class:is-shown={revealed}
      role="dialog"
      aria-modal="true"
      aria-labelledby="donate-title"
    >
      <button type="button" class="pt-donate-card__close" aria-label="关闭" onclick={onClose}>
        <Icon name="close" size={16} />
      </button>
      <h2 class="pt-donate-card__title" id="donate-title">打赏支持</h2>
      <p class="pt-donate-card__desc">如果这个项目帮到了你，欢迎扫码请我喝杯咖啡。</p>
      <button
        type="button"
        class="pt-donate-card__qrwrap"
        aria-label="查看收款码大图"
        title="点击查看大图"
        onclick={zoomIn}
      >
        <canvas class="pt-donate-card__qr" bind:this={cardCanvas} aria-hidden="true"></canvas>
        <DonateSceneFx />
        {#if qrState === 'error'}
          <span class="pt-donate-card__qrstate" role="status">收款码渲染失败，点此重试</span>
        {/if}
      </button>
      <p class="pt-donate-card__hint">点击图片可放大 · 微信扫一扫，感谢你的支持</p>
    </div>
  </div>
  {#if zoom}
    <div
      class="pt-donate-zoom"
      role="presentation"
      onclick={() => (zoom = false)}
      ondblclick={() => (zoom = false)}
    >
      <div class="pt-donate-zoom__frame">
        <canvas class="pt-donate-zoom__img" bind:this={zoomCanvas} aria-hidden="true"></canvas>
        <!-- 放大层同样挂叠加层：屏内滚动代码与热气跟着一起放大，动画独立继续跑 -->
        <DonateSceneFx />
      </div>
      <p class="pt-donate-zoom__hint">点击任意处或按 Esc 关闭</p>
    </div>
  {/if}
{/if}

<style>
  .pt-donate-mask {
    position: fixed;
    inset: 0;
    z-index: var(--z-dialog);
    display: grid;
    place-items: center;
    padding: clamp(10px, 2.2vh, 28px) clamp(10px, 1.6vw, 24px);
    background: rgba(15, 23, 42, 0.46);
    backdrop-filter: blur(3px);
    -webkit-backdrop-filter: blur(3px);
    animation: pt-donate-mask-in 0.14s ease-out;
  }

  @keyframes pt-donate-mask-in {
    from {
      opacity: 0;
    }
    to {
      opacity: 1;
    }
  }

  .pt-donate-card {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: clamp(6px, 1.4vh, 12px);
    /* 收款码原图比例（2048×1152）与弹层上下固定占位高度 */
    --donate-qr-ratio: 16 / 9;
    /* 标题/说明/提示与内边距的固定占位（热气叠在图片上，不再占版面高度） */
    --donate-chrome: 176px;
    /* 宽度随客户端显示器尺寸自适应，三重约束取小：
       1) 宽屏上限 1400px；2) 左右安全边距之内；3) 由可用视口高度按图片比例反推宽度，
       保证整幅收款码完整可见，既不裁切、也不撑出视口。 */
    width: max(
      240px,
      min(
        1200px,
        calc(100vw - 2 * clamp(10px, 1.6vw, 24px)),
        calc((100dvh - var(--donate-chrome)) * 16 / 9)
      )
    );
    max-width: calc(100vw - 20px);
    max-height: calc(100dvh - 20px);
    padding: clamp(16px, 2.4vh, 24px) clamp(14px, 2vw, 26px) clamp(12px, 2vh, 20px);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg, 16px);
    background: var(--surface);
    box-shadow: var(--shadow-lg, 0 24px 60px rgba(15, 23, 42, 0.24));
    text-align: center;
    overflow-y: auto;
    /* 只改合成层属性，尺寸不变，所以显形时不会有位置跳动 */
    opacity: 0;
    transform: translateY(4px) scale(0.994);
    transition:
      opacity 0.18s ease,
      transform 0.18s ease;
  }

  .pt-donate-card.is-shown {
    opacity: 1;
    transform: none;
  }

  .pt-donate-card__close {
    position: absolute;
    top: 10px;
    right: 10px;
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    border: none;
    border-radius: 50%;
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
  }

  .pt-donate-card__close:hover {
    background: color-mix(in srgb, var(--text) 8%, transparent);
    color: var(--text);
  }

  .pt-donate-card__title {
    margin: 0;
    font-size: var(--text-lg, 17px);
    font-weight: var(--weight-bold);
    color: var(--text);
  }

  .pt-donate-card__desc {
    margin: 0;
    font-size: var(--text-xs);
    line-height: 1.6;
    color: var(--text-secondary);
  }

  .pt-donate-card__qrwrap {
    position: relative;
    display: grid;
    place-items: center;
    /* 容器与图片同比例：宽度由卡片决定，高度按比例推导，确保整幅图片可见 */
    width: 100%;
    max-width: none;
    aspect-ratio: var(--donate-qr-ratio);
    padding: 0;
    /* 不描边、不铺底色：位图四周只做逐像素贴边抗锯齿，白底会重新压出硬边 */
    border: 0;
    border-radius: clamp(14px, 1.5vw, 18px);
    background: transparent;
    cursor: zoom-in;
    overflow: hidden;
  }

  .pt-donate-card__qrwrap:focus-visible {
    outline: 2px solid var(--accent-500);
    outline-offset: 3px;
  }

  .pt-donate-card__qr {
    display: block;
    width: 100%;
    height: 100%;
    border-radius: inherit;
    /* 透明背景是贴边抗锯齿生效的前提 */
    background: transparent;
  }

  .pt-donate-card__qrstate {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    padding: 8px;
    font-size: var(--text-2xs, 11px);
    line-height: 1.5;
    color: var(--text-secondary);
    background: color-mix(in srgb, var(--surface) 92%, transparent);
    border-radius: inherit;
  }

  .pt-donate-card__hint {
    margin: 0;
    font-size: var(--text-2xs, 11px);
    color: var(--text-muted);
  }

  /* 点开的大图：整幅原图等比放在视口内 */
  .pt-donate-zoom {
    position: fixed;
    inset: 0;
    z-index: calc(var(--z-dialog) + 1);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 12px;
    padding: 16px;
    background: rgba(15, 23, 42, 0.86);
    backdrop-filter: blur(2px);
    -webkit-backdrop-filter: blur(2px);
    cursor: zoom-out;
  }

  .pt-donate-zoom__frame {
    /* 放大层的框：宽度与等比由它决定，位图与矢量叠加层都铺满它，圆角裁剪与卡片一致 */
    position: relative;
    width: min(1920px, 96vw, 94dvh * 16 / 9);
    aspect-ratio: 16 / 9;
    overflow: hidden;
    border-radius: clamp(16px, 1.4vw, 24px);
    animation: pt-donate-zoom-in 0.18s ease-out;
  }

  @keyframes pt-donate-zoom-in {
    from {
      opacity: 0;
      transform: scale(0.94);
    }
    to {
      opacity: 1;
      transform: none;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .pt-donate-zoom__frame {
      animation: none;
    }
  }

  .pt-donate-zoom__img {
    display: block;
    width: 100%;
    height: 100%;
    border-radius: inherit;
    /* 边缘由像素贴边过渡到遮罩，不需要白底和投影 */
    background: transparent;
  }

  .pt-donate-zoom__hint {
    margin: 0;
    font-size: var(--text-2xs, 11px);
    color: rgba(255, 255, 255, 0.82);
  }

  /* 窄屏：上下文案占位更小，弹层继续铺满可用宽度，仍然不溢出视口 */
  @media (max-width: 640px) {
    .pt-donate-mask {
      padding: 8px;
    }

    .pt-donate-card {
      --donate-chrome: 162px;
      gap: 6px;
      width: max(220px, min(100vw - 16px, calc((100dvh - var(--donate-chrome)) * 16 / 9)));
      max-width: calc(100vw - 16px);
      max-height: calc(100dvh - 16px);
      padding: 14px 12px 12px;
    }

    .pt-donate-zoom__frame {
      width: min(96vw, 88dvh * 16 / 9);
    }
  }
</style>
