<script lang="ts">
  /**
   * 打赏弹层：前台门户与后台共用同一套视觉与交互。
   *
   * 收款码固定为随前端一起打包的内置图片（`$lib/assets/donation_qr.webp`），
   * **不读取后台任何配置**，标题与说明也是固定文案；换图只需替换这张源图并重新构建。
   * 收款码按**原图整幅**展示（不裁切、不改比例），弹窗整体放大到 720px 以内以容纳
   * 完整图片；点击图片进入全屏放大层，Esc / 点击空白关闭。
   */
  import Icon from '$lib/components/Icon.svelte';
  import builtinQr from '$lib/assets/donation_qr.webp';

  interface Props {
    /** 是否显示弹层。 */
    open: boolean;
    /** 关闭回调。 */
    onClose: () => void;
  }

  let { open, onClose }: Props = $props();

  let zoom = $state(false);
  let retry = $state(0);
  let imgState = $state<'loading' | 'ready' | 'error'>('loading');

  /** 内置收款码地址；加载失败时追加重试参数击穿缓存。 */
  const qrSrc = $derived(`${builtinQr}?r=${retry}`);

  /** 图片加载失败时点一下重试（换 r 参数避免命中坏缓存）。 */
  function zoomIn(): void {
    if (imgState === 'error') {
      imgState = 'loading';
      retry += 1;
      return;
    }
    zoom = true;
  }

  /** 打开时重置图片状态。 */
  $effect(() => {
    if (open) {
      zoom = false;
      imgState = 'loading';
    }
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
        <img
          class="pt-donate-card__qr"
          src={qrSrc}
          alt="打赏收款码"
          decoding="async"
          onload={() => (imgState = 'ready')}
          onerror={() => (imgState = 'error')}
        />
        {#if imgState !== 'ready'}
          <span class="pt-donate-card__qrstate" role="status">
            {imgState === 'error' ? '收款码加载失败，点此重试' : '收款码加载中…'}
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
      <img class="pt-donate-zoom__img" src={qrSrc} alt="打赏收款码大图" />
      <p class="pt-donate-zoom__hint">点击任意处或按 Esc 关闭</p>
    </div>
  {/if}
{/if}

<style>
  .pt-donate-mask {
    position: fixed;
    inset: 0;
    z-index: var(--z-modal, 1000);
    display: grid;
    place-items: center;
    padding: var(--space-6);
    background: rgba(15, 23, 42, 0.46);
    backdrop-filter: blur(3px);
    -webkit-backdrop-filter: blur(3px);
  }

  .pt-donate-card {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-3);
    /* 弹窗整体放大：给整幅收款码原图留足空间，不靠裁图凑方形 */
    width: min(720px, 100%);
    max-width: min(720px, 96vw);
    max-height: calc(100dvh - 32px);
    padding: 24px 24px 20px;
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
    /* 图片按原始比例整幅显示，容器不再限定方形或固定宽度 */
    width: 100%;
    max-width: none;
    padding: 0;
    border: 1px solid color-mix(in srgb, var(--text) 10%, var(--border));
    border-radius: var(--radius-md, 10px);
    background: #fff;
    cursor: zoom-in;
    overflow: hidden;
  }

  .pt-donate-card__qrwrap:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 3px;
  }

  .pt-donate-card__qr {
    display: block;
    width: 100%;
    height: auto;
    max-height: calc(100dvh - 210px);
    object-fit: contain;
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
    color: var(--text-muted);
    background: color-mix(in srgb, var(--text) 4%, #fff);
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
    z-index: calc(var(--z-modal, 1000) + 1);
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
    width: auto;
    height: auto;
    max-width: min(1200px, 96vw);
    max-height: min(88dvh, 1100px);
    object-fit: contain;
    border-radius: 12px;
    background: #fff;
    box-shadow: 0 18px 48px rgba(0, 0, 0, 0.38);
  }

  .pt-donate-zoom__hint {
    margin: 0;
    font-size: var(--text-2xs, 11px);
    color: rgba(255, 255, 255, 0.82);
  }

  @media (max-width: 480px) {
    .pt-donate-mask {
      padding: var(--space-3);
    }

    .pt-donate-card {
      width: 100%;
      gap: var(--space-2);
      padding: 22px 16px 16px;
    }

    .pt-donate-card__qr {
      max-height: calc(100dvh - 190px);
    }

    .pt-donate-zoom__img {
      max-width: 94vw;
      max-height: 80dvh;
    }
  }
</style>
