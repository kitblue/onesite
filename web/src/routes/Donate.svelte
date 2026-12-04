<script lang="ts">
  /**
   * 独立打赏页（`/donate`）：不依赖门户与后台，可单独访问，也可作为自包含
   * 单文件产物四处分发。
   *
   * 收款码同样不使用图片资源：像素常量经 `$lib/qrPixels` 解压后由
   * WebGPU / WebGL 着色器 1:1 采样重建，逐像素与源图一致。
   */
  import { onMount } from 'svelte';
  import type { QrBackend } from '$lib/qrPixels';

  let qrState = $state<'loading' | 'ready' | 'error'>('loading');
  let backend = $state<QrBackend | null>(null);
  let retry = $state(0);
  let zoom = $state(false);
  let cardCanvas = $state<HTMLCanvasElement | null>(null);
  let zoomCanvas = $state<HTMLCanvasElement | null>(null);

  onMount(() => {
    document.title = '打赏支持 · OneSite';
  });

  /** 卡片里的收款码：像素解码后交给 GPU 着色器绘制。 */
  $effect(() => {
    const canvas = cardCanvas;
    if (!canvas) return;
    void retry; // 重试计数变化时重新绘制
    let cancelled = false;
    qrState = 'loading';
    void (async () => {
      try {
        const { paintQrInto } = await import('$lib/qrPixels');
        const result = await paintQrInto(canvas);
        if (cancelled) return;
        backend = result.backend;
        qrState = 'ready';
      } catch (error) {
        // 保留原始错误便于排查（后端回退链全失败时才会走到这里）
        console.error('[donate] 收款码渲染失败', error);
        if (!cancelled) qrState = 'error';
      }
    })();
    return () => {
      cancelled = true;
    };
  });

  /** 放大层：同一份像素数据再画一遍到全屏 canvas。 */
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
  <section class="dn-card">
    <h1 class="dn-title">打赏支持</h1>
    <p class="dn-desc">如果这个项目帮到了你，欢迎扫码请我喝杯咖啡。</p>

    <button
      type="button"
      class="dn-qrwrap"
      aria-label="查看收款码大图"
      title="点击查看大图"
      onclick={openZoom}
    >
      <canvas class="dn-qr" bind:this={cardCanvas} aria-hidden="true" data-backend={backend ?? ''}></canvas>
      {#if qrState !== 'ready'}
        <span class="dn-state" role="status">
          {qrState === 'error' ? '收款码渲染失败，点此重试' : '收款码加载中…'}
        </span>
      {/if}
    </button>

    <p class="dn-hint">点击图片可放大 · 微信扫一扫，感谢你的支持</p>
    <p class="dn-foot">OneSite · 路由导航核心</p>
  </section>
</main>

{#if zoom}
  <div class="dn-zoom" role="presentation" onclick={() => (zoom = false)}>
    <canvas class="dn-zoom__img" bind:this={zoomCanvas} aria-hidden="true"></canvas>
    <p class="dn-zoom__hint">点击任意处或按 Esc 关闭</p>
  </div>
{/if}

<style>
  .dn-page {
    min-height: 100dvh;
    display: grid;
    place-items: center;
    padding: clamp(16px, 4vh, 48px) clamp(12px, 3vw, 32px);
    background: var(--bg);
    color: var(--text);
  }

  .dn-card {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: clamp(8px, 1.6vh, 16px);
    --donate-qr-ratio: 16 / 9;
    --donate-chrome: 180px;
    width: max(
      240px,
      min(
        1200px,
        calc(100vw - 2 * clamp(12px, 3vw, 32px)),
        calc((100dvh - var(--donate-chrome)) * 16 / 9)
      )
    );
    max-width: calc(100vw - 20px);
    max-height: calc(100dvh - 24px);
    padding: clamp(18px, 3vh, 32px) clamp(14px, 2.4vw, 32px);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg, 16px);
    background: var(--surface);
    box-shadow: var(--shadow-lg, 0 24px 60px rgba(15, 23, 42, 0.24));
    text-align: center;
    overflow-y: auto;
  }

  .dn-title {
    margin: 0;
    font-size: var(--text-xl, 20px);
    font-weight: var(--weight-bold);
    color: var(--text);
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
    border: 1px solid color-mix(in srgb, var(--text) 10%, var(--border));
    border-radius: var(--radius-md, 10px);
    background: #fff;
    cursor: zoom-in;
    overflow: hidden;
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
    background: #fff;
  }

  .dn-state {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    padding: 8px;
    font-size: var(--text-2xs, 12px);
    line-height: 1.5;
    /* 状态层盖在白色码面上，用固定深色文字保证明暗主题下都清晰 */
    color: #334155;
    background: #fff;
  }

  .dn-hint {
    margin: 0;
    font-size: var(--text-2xs, 12px);
    color: var(--text-muted);
  }

  .dn-foot {
    margin: 0;
    font-size: var(--text-2xs, 11px);
    color: var(--text-muted);
    opacity: 0.85;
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

  .dn-zoom__img {
    width: min(1680px, 95vw, 92dvh * 16 / 9);
    aspect-ratio: 16 / 9;
    height: auto;
    border-radius: 12px;
    background: #fff;
    box-shadow: 0 18px 48px rgba(0, 0, 0, 0.38);
  }

  .dn-zoom__hint {
    margin: 0;
    font-size: var(--text-2xs, 12px);
    color: rgba(255, 255, 255, 0.82);
  }

  @media (max-width: 640px) {
    .dn-card {
      --donate-chrome: 172px;
      gap: 8px;
      width: max(220px, min(100vw - 16px, calc((100dvh - var(--donate-chrome)) * 16 / 9)));
      padding: 16px 12px 14px;
    }

    .dn-zoom__img {
      width: min(96vw, 82dvh * 16 / 9);
    }
  }
</style>
