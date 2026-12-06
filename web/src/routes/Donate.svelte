<script lang="ts">
  /**
   * 独立打赏页（`/donate`）：不依赖门户与后台，可单独访问，也可作为自包含
   * 单文件产物四处分发。
   *
   * 收款码不引用任何图片文件：背景层与二维码层的载荷内置在代码里，经 `$lib/qrPixels`
   * 解码合成后由 canvas 2D 的 `putImageData` 按构建期尺寸写回位图。
   *
   * 呈现节奏：模块一解析就启动像素预热，卡片在像素绘制完成前保持透明。
   * 绘制完成后再与收款码同帧淡入——不会先出现一个空窗口再补图，也不会有
   * 白底闪一下。
   */
  import { onMount } from 'svelte';
  import DonateSceneFx from '$lib/components/DonateSceneFx.svelte';

  // 与首帧渲染并行的预热：动态 import 在此处即开始，解码不占主线程同步段。
  void import('$lib/qrPixels')
    .then((mod) => mod.prewarmQr())
    .catch(() => undefined);

  let qrState = $state<'loading' | 'ready' | 'error'>('loading');
  let retry = $state(0);
  let zoom = $state(false);
  let cardCanvas = $state<HTMLCanvasElement | null>(null);
  let zoomCanvas = $state<HTMLCanvasElement | null>(null);

  /** 只有像素真正落到 canvas 上（或明确失败）才让卡片显形，避免分段感。*/
  const revealed = $derived(qrState !== 'loading');

  onMount(() => {
    document.title = '打赏支持 · OneSite';
  });

  /** 卡片里的收款码：像素解码后由 canvas 2D 绘制。*/
  $effect(() => {
    const canvas = cardCanvas;
    if (!canvas) return;
    void retry; // 重试计数变化时重新绘制
    let cancelled = false;
    qrState = 'loading';
    void (async () => {
      try {
        const { paintQrInto } = await import('$lib/qrPixels');
        await paintQrInto(canvas);
        if (cancelled) return;
        qrState = 'ready';
      } catch (error) {
        // 保留原始错误便于排查
        console.error('[donate] 收款码渲染失败', error);
        if (!cancelled) qrState = 'error';
      }
    })();
    return () => {
      cancelled = true;
    };
  });

  /** 放大层：同一份像素数据再画一遍到全屏 canvas。*/
  $effect(() => {
    const canvas = zoomCanvas;
    if (!zoom || !canvas) return;
    void (async () => {
      try {
        const { paintQrInto } = await import('$lib/qrPixels');
        await paintQrInto(canvas);
      } catch (error) {
        console.error('[donate] 收款码大图渲染失败', error);
        zoom = false;
      }
    })();
  });

  function openZoom(): void {
    if (qrState === 'error') {
      retry += 1;
      return;
    }
    if (qrState === 'ready') zoom = true;
  }

  function onKeydown(event: KeyboardEvent): void {
    if (event.key !== 'Escape' || !zoom) return;
    event.preventDefault();
    zoom = false;
  }
</script>

<svelte:window onkeydown={onKeydown} />

<main class="dn-page">
  <section class="dn-card" class:is-shown={revealed}>
    <p class="dn-desc">如果这个项目帮到了你，欢迎扫码请我喝杯咖啡。</p>

    <button
      type="button"
      class="dn-qrwrap"
      class:is-pending={!revealed}
      aria-label="查看收款码大图"
      title="点击查看大图"
      onclick={openZoom}
    >
      <canvas class="dn-qr" bind:this={cardCanvas} aria-hidden="true"></canvas>
      <DonateSceneFx />
      {#if qrState === 'error'}
        <span class="dn-state" role="status">收款码渲染失败，点此重试</span>
      {/if}
    </button>

  </section>
</main>

{#if zoom}
  <div class="dn-zoom" role="presentation" onclick={() => (zoom = false)}>
    <div class="dn-zoom__frame">
      <canvas class="dn-zoom__img" bind:this={zoomCanvas} aria-hidden="true"></canvas>
      <!-- 放大层同样挂叠加层：位图里文字与纯色已在构建期抹平，由矢量层重绘，放大不糊 -->
      <DonateSceneFx />
    </div>
    <p class="dn-zoom__hint">点击任意处或按 Esc 关闭</p>
  </div>
{/if}

<style>
  .dn-page {
    /* 内外边距都在这里统一定义，卡片宽度计算才能扣掉它们，避免算出来超出视口 */
    --donate-pad-y: clamp(16px, 4vh, 48px);
    --donate-pad-x: clamp(12px, 3vw, 32px);
    min-height: 100dvh;
    display: grid;
    place-items: center;
    padding: var(--donate-pad-y) var(--donate-pad-x);
    background: var(--bg);
    color: var(--text);
  }

  .dn-card {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: clamp(8px, 1.4vh, 14px);
    --donate-qr-ratio: 16 / 9;
    /* 标题/说明/提示/页脚与内边距的固定占位（热气压在图片上，不再占版面高度） */
    --donate-chrome: 196px;
    width: max(
      240px,
      min(
        1040px,
        calc(100vw - 2 * var(--donate-pad-x)),
        calc((100dvh - 2 * var(--donate-pad-y) - var(--donate-chrome)) * 16 / 9)
      )
    );
    max-width: calc(100vw - 20px);
    max-height: calc(100dvh - 2 * var(--donate-pad-y));
    padding: clamp(18px, 3vh, 32px) clamp(14px, 2.4vw, 32px);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg, 16px);
    background: var(--surface);
    box-shadow: var(--shadow-lg, 0 24px 60px rgba(15, 23, 42, 0.24));
    text-align: center;
    overflow-y: auto;
    /* 显形前的隐藏只动合成层属性，布局尺寸不变，所以出现时不会有跳动 */
    opacity: 0;
    transform: translateY(4px) scale(0.994);
    transition:
      opacity 0.2s ease,
      transform 0.2s ease;
  }

  .dn-card.is-shown {
    opacity: 1;
    transform: none;
  }

  .dn-desc {
    margin: 0;
    font-size: var(--text-sm, 13px);
    line-height: 1.6;
    color: var(--text-secondary);
  }

  .dn-qrwrap {
    position: relative;
    display: grid;
    place-items: center;
    width: 100%;
    aspect-ratio: var(--donate-qr-ratio);
    padding: 0;
    /* 不描边、不铺底色：收款码四周只做像素级贴边抗锯齿，边缘直接贴合卡片表面 */
    border: 0;
    border-radius: clamp(14px, 1.6vw, 20px);
    background: transparent;
    cursor: zoom-in;
    overflow: hidden;
    transition: opacity 0.2s ease;
  }

  /* 卡片整体已经承担了「未就绪」的隐藏，这里只兜底防止空白被看见 */
  .dn-qrwrap.is-pending {
    opacity: 0;
  }

  .dn-qrwrap:focus-visible {
    outline: 2px solid var(--accent-500);
    outline-offset: 3px;
  }

  .dn-qr {
    display: block;
    width: 100%;
    height: 100%;
    border-radius: inherit;
    /* 必须透明：位图最外圈带 alpha，底色会重新压出硬边 */
    background: transparent;
  }

  .dn-state {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    padding: 8px;
    font-size: var(--text-2xs, 12px);
    line-height: 1.5;
    color: var(--text-secondary);
    background: color-mix(in srgb, var(--surface) 92%, transparent);
    border-radius: inherit;
  }

  .dn-zoom {
    position: fixed;
    inset: 0;
    z-index: var(--z-dialog, 1100);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 12px;
    padding: 16px;
    background: rgba(2, 8, 7, 0.86);
    backdrop-filter: blur(2px);
    -webkit-backdrop-filter: blur(2px);
    cursor: zoom-out;
  }

  /* 放大层的框：给矢量叠加层提供定位上下文，圆角裁剪与卡片一致 */
  .dn-zoom__frame {
    position: relative;
    /* 尽量铺满可用视口：点开就是实打实的大图，而不是只比卡片大一圈 */
    width: min(1920px, 96vw, 94dvh * 16 / 9);
    aspect-ratio: 16 / 9;
    border-radius: clamp(16px, 1.4vw, 24px);
    overflow: hidden;
    animation: dn-zoom-in 0.18s ease-out;
  }

  @keyframes dn-zoom-in {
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
    .dn-zoom__frame {
      animation: none;
    }
  }

  .dn-zoom__img {
    display: block;
    width: 100%;
    height: 100%;
    border-radius: inherit;
    /* 边缘由像素贴边过渡到遮罩，不需要再铺白底和投影 */
    background: transparent;
  }

  .dn-zoom__hint {
    margin: 0;
    font-size: var(--text-2xs, 12px);
    color: rgba(255, 255, 255, 0.82);
  }

  @media (max-width: 640px) {
    .dn-page {
      --donate-pad-y: 10px;
      --donate-pad-x: 8px;
    }

    .dn-card {
      --donate-chrome: 178px;
      gap: 8px;
      width: max(
        220px,
        min(
          100vw - 2 * var(--donate-pad-x),
          calc((100dvh - 2 * var(--donate-pad-y) - var(--donate-chrome)) * 16 / 9)
        )
      );
      padding: 16px 12px 14px;
    }

    .dn-zoom__frame {
      width: min(96vw, 88dvh * 16 / 9);
    }
  }
</style>
