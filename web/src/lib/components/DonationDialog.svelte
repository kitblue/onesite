<script lang="ts">
  /**
   * 打赏弹层：前台门户与后台共用同一套视觉与交互。
   *
   * 收款码**不使用任何图片资源**：源图在构建期被转成像素数据常量
   * （`$lib/assets/donationQrPixels`），运行时由 `$lib/qrPixels` 解压后经
   * WebGPU / WebGL 着色器按 1:1 采样重建（2D `putImageData` 仅作兜底），
   * 逐像素与源图一致；该模块按需动态加载，不进入首屏包体。
   * **不读取后台任何配置**，标题与说明也是固定文案；换图需替换
   * `assets-src/donation_qr.webp` 并重新执行 `tools/gen_qr_pixels.py`。
   * 收款码按**原图整幅**展示（不裁切、不改比例）；弹层宽度随客户端显示器尺寸实时
   * 自适应（宽屏最大 1400px，窄屏按视口宽高双向收敛，始终不超出视口），
   * 点击图片进入全屏放大层，Esc / 点击空白关闭。
   */
  import Icon from '$lib/components/Icon.svelte';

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
    <div class="pt-donate-card" role="dialog" aria-modal="true" aria-labelledby="donate-title">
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
        {#if qrState !== 'ready'}
          <span class="pt-donate-card__qrstate" role="status">
            {qrState === 'error' ? '收款码渲染失败，点此重试' : '收款码加载中…'}
          </span>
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
      <canvas class="pt-donate-zoom__img" bind:this={zoomCanvas} aria-hidden="true"></canvas>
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
  }

  .pt-donate-card {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: clamp(6px, 1.4vh, 12px);
    /* 收款码原图比例（2048×1152）与弹层上下固定占位高度 */
    --donate-qr-ratio: 16 / 9;
    --donate-chrome: 180px;
    /* 宽度随客户端显示器尺寸自适应，三重约束取小：
       1) 宽屏上限 1400px；2) 左右安全边距之内；3) 由可用视口高度按图片比例反推宽度，
       保证整幅收款码完整可见，既不裁切、也不撑出视口。 */
    width: max(
      240px,
      min(
        1400px,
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
    border: 1px solid color-mix(in srgb, var(--text) 10%, var(--border));
    border-radius: var(--radius-md, 10px);
    background: #fff;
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
    background: #fff;
  }

  .pt-donate-card__qrstate {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    padding: 8px;
    font-size: var(--text-2xs, 11px);
    line-height: 1.5;
    /* 状态层盖在白色码面上，用固定深色文字保证明暗两种主题下都清晰 */
    color: #334155;
    background: #fff;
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

  .pt-donate-zoom__img {
    /* canvas 是替换元素：用 aspect-ratio + 单一 width 约束保证等比缩放不变形 */
    width: min(1680px, 95vw, 92dvh * 16 / 9);
    aspect-ratio: 16 / 9;
    height: auto;
    border-radius: 12px;
    background: #fff;
    box-shadow: 0 18px 48px rgba(0, 0, 0, 0.38);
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
      --donate-chrome: 172px;
      gap: 6px;
      width: max(220px, min(100vw - 16px, calc((100dvh - var(--donate-chrome)) * 16 / 9)));
      max-width: calc(100vw - 16px);
      max-height: calc(100dvh - 16px);
      padding: 14px 12px 12px;
    }

    .pt-donate-zoom__img {
      width: min(96vw, 82dvh * 16 / 9);
    }
  }
</style>
