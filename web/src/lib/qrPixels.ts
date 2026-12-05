/**
 * 打赏收款码的**运行时合成**：把 `donationQrPixels` 里的两层 WebP 载荷解成位图，
 * 在离屏 canvas 上按「背景层 → 二维码层」叠加，再把合成结果取回 `ImageData`
 * 做贴边羽化，最后由 `paintQrInto` 一次性 `putImageData` 到可见 canvas。
 *
 * 两层策略不同，因为诉求不同：
 * - **背景层**是有损 WebP（q90）：渐变海报的差异只落在 ±20 个色阶内（PSNR 46dB 以上），
 *   显示尺寸下不可辨；
 * - **二维码层**是无损 WebP：码面按 H 级纠错（约 30% 冗余）在构建期重绘，
 *   模块边界是锐利的整数像素，合成时按原位同尺寸贴合，不做任何采样插值，
 *   中心 logo 与码点保持构建期的精确像素，无重编码损失。
 *
 * 位图尺寸恒为构建期的 2048×1152，与 CSS 显示尺寸解耦：屏幕缩放全部交给样式，
 * 任意视口下都不会出现重采样糊边，码点边缘在小尺寸屏上依旧锋利。
 *
 * 唯一改写的像素是**贴边抗锯齿**：源图是左右分屏的成品海报，绿色/深色矩形会直接
 * 顶到画面四条边。`featherEdges` 把四边各 0.25% 宽（位图上 5px）的边缘按 smoothstep
 * 曲线降 alpha，只用于消掉贴边的阶梯锯齿，不构成可见渐变；画面边缘直接贴合页面
 * 背景色，无光晕、无硬白边。羽化只发生在最外侧留白上（二维码主体距最近边缘 12%
 * 以上），不触碰码点。
 *
 * 载荷较大（约 184 KB 压缩字节 / 189 KB base64），调用方应**动态 import** 本模块，
 * 让 Vite 把它切成独立 chunk，避免拖慢首屏。
 */

import { PLATE_BOX, PLATE_FILL } from '$lib/assets/donatePoster';

interface QrPixelsModule {
  QR_WIDTH: number;
  QR_HEIGHT: number;
  QR_CODE_X: number;
  QR_CODE_Y: number;
  QR_CODE_SIZE: number;
  qrBackgroundPayload: () => string;
  qrCodePayload: () => string;
}

/**
 * 四周羽化宽度，按位图宽度的比例取值（0.25%）。
 *
 * 2048px 宽的位图上是 5px，换算到实际显示尺寸（约 240–320 CSS px）只有
 * 0.6–0.8 CSS px，仅够消掉锯齿硬切，不再形成可见的渐变色带。
 * 取比例而非固定像素，是因为位图始终按 CSS 尺寸等比缩放：比例在这里等价于
 * 「柔化宽度与画面宽度同比」，小视口和大屏得到同样的（几乎不可见的）柔化程度。
 */
const EDGE_FEATHER_RATIO = 0.0025;

let cache: ImageData | null = null;
let pending: Promise<ImageData> | null = null;
let feathered: ImageData | null = null;

/* ------------------------------------------------------------------ 解码 */

function base64ToBytes(b64: string): Uint8Array {
  // 载荷是带换行的模板字符串，先剔除所有空白字符
  const bin = atob(b64.replace(/\s+/g, ''));
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i += 1) bytes[i] = bin.charCodeAt(i);
  return bytes;
}

/**
 * 把 base64 载荷解成可直接 drawImage 的位图。
 *
 * 显式关闭预乘 alpha 与色彩空间转换：载荷是我们自己生成的 sRGB WebP，
 * 不需要再做一次 gamma/ICC 往返，保持解码值原样进入合成。
 * 极老的浏览器没有 `createImageBitmap`，退回 `<img>` + blob URL 的同语义路径。
 */
async function decodeBitmap(b64: string): Promise<CanvasImageSource> {
  const bytes = base64ToBytes(b64);
  const blob = new Blob([bytes as BlobPart], { type: 'image/webp' });
  if (typeof createImageBitmap === 'function') {
    return createImageBitmap(blob, { premultiplyAlpha: 'none', colorSpaceConversion: 'none' });
  }
  const url = URL.createObjectURL(blob);
  try {
    const img = new Image();
    img.src = url;
    await img.decode();
    return img;
  } finally {
    URL.revokeObjectURL(url);
  }
}

/**
 * 二维码静区自检：扫码依赖码面四周至少 4 个模块宽的纯白留白。
 *
 * 这里不看整幅图，只看**码面外圈 `QUIET_CHECK_PX` 像素**这一圈环形区域里有多少
 * 非白像素。典型故障是海报底图抹平失败（白板被绿底/装饰压住），表现为静区出现
 * 大片非白像素，此时二维码"被挡一半"、扫不出来——构建期自检能拦住常量错误，
 * 但位图解码、浏览器色域转换等环节仍可能引入意外，所以在**运行期再兜一层**。
 *
 * 阈值取 0.4%：正常合成下静区是 255 的纯白，只会有零星的抗锯齿像素，
 * 一旦被色块压住比例会立刻升到几十个百分点，这个阈值不会误报。
 */
const QUIET_CHECK_PX = 6;
const QUIET_DIRTY_RATIO = 0.004;

function quietZoneDirty(
  ctx: CanvasRenderingContext2D,
  code: { x: number; y: number; size: number },
): number {
  const cx = Math.round(code.x);
  const cy = Math.round(code.y);
  const cs = Math.round(code.size);
  const x0 = Math.max(0, cx - QUIET_CHECK_PX);
  const y0 = Math.max(0, cy - QUIET_CHECK_PX);
  const x1 = Math.min(ctx.canvas.width, cx + cs + QUIET_CHECK_PX);
  const y1 = Math.min(ctx.canvas.height, cy + cs + QUIET_CHECK_PX);
  // 只取码面外扩一圈的局部像素，避免整幅 2048×1152 来回拷贝
  const { data, width } = ctx.getImageData(x0, y0, x1 - x0, y1 - y0);
  let dirty = 0;
  let total = 0;
  for (let y = y0; y < y1; y += 1) {
    const row = (y - y0) * width;
    const inCodeRows = y >= cy && y < cy + cs;
    for (let x = x0; x < x1; x += 1) {
      if (inCodeRows && x >= cx && x < cx + cs) continue;
      const i = (row + (x - x0)) * 4;
      total += 1;
      if (data[i] < 236 || data[i + 1] < 236 || data[i + 2] < 236) dirty += 1;
    }
  }
  return total === 0 ? 0 : dirty / total;
}

/** 白板圆角矩形路径：自矫正时按量测框重铺纯白底。 */
function platePath(ctx: CanvasRenderingContext2D, inset = 0): void {
  const x = PLATE_BOX.x + inset;
  const y = PLATE_BOX.y + inset;
  const w = PLATE_BOX.w - inset * 2;
  const h = PLATE_BOX.h - inset * 2;
  const r = Math.max(0, PLATE_BOX.r - inset);
  ctx.beginPath();
  ctx.moveTo(x + r, y);
  ctx.lineTo(x + w - r, y);
  ctx.arcTo(x + w, y, x + w, y + r, r);
  ctx.lineTo(x + w, y + h - r);
  ctx.arcTo(x + w, y + h, x + w - r, y + h, r);
  ctx.lineTo(x + r, y + h);
  ctx.arcTo(x, y + h, x, y + h - r, r);
  ctx.lineTo(x, y + r);
  ctx.arcTo(x, y, x + r, y, r);
  ctx.closePath();
}

/**
 * 自我矫正：静区若不干净，按「重铺白板 → 重贴码层」的顺序自愈，最多两级。
 *
 * 1. 一级：把白板圆角矩形整块填成 `PLATE_FILL`，再把码层按原位贴回。这一步能
 *    修掉底图抹平失败、白板被杂质污染的情况，且不改变二维码位置与尺寸。
 * 2. 二级：一级仍不干净（说明污染落在白板框外，或白板量测已偏），改用
 *    「码面 + 静区」的纯白实心方框覆盖，只保留码面本身。宁可在白板外露出一块
 *    白方块，也不能交出扫不出来的码。
 *
 * 两级都会打 `console.warn`，便于在真机上定位到底是哪一环出了问题。
 */
function repairQuietZone(
  ctx: CanvasRenderingContext2D,
  code: { x: number; y: number; size: number },
  source: CanvasImageSource,
): ImageData {
  const ratio1 = quietZoneDirty(ctx, code);
  if (ratio1 <= QUIET_DIRTY_RATIO) {
    return ctx.getImageData(0, 0, ctx.canvas.width, ctx.canvas.height);
  }

  console.warn(`[donate] 二维码静区异常（脏像素 ${(ratio1 * 100).toFixed(2)}%），执行一级自矫正`);
  ctx.save();
  ctx.fillStyle = PLATE_FILL;
  platePath(ctx);
  ctx.fill();
  ctx.restore();
  ctx.drawImage(source, code.x, code.y, code.size, code.size);
  const ratio2 = quietZoneDirty(ctx, code);
  if (ratio2 <= QUIET_DIRTY_RATIO) {
    return ctx.getImageData(0, 0, ctx.canvas.width, ctx.canvas.height);
  }

  console.warn(`[donate] 一级自矫正未通过（${(ratio2 * 100).toFixed(2)}%），改用码面静区硬保护`);
  ctx.save();
  ctx.fillStyle = PLATE_FILL;
  ctx.fillRect(
    code.x - QUIET_CHECK_PX,
    code.y - QUIET_CHECK_PX,
    code.size + QUIET_CHECK_PX * 2,
    code.size + QUIET_CHECK_PX * 2,
  );
  ctx.restore();
  ctx.drawImage(source, code.x, code.y, code.size, code.size);
  return ctx.getImageData(0, 0, ctx.canvas.width, ctx.canvas.height);
}

/** 解码两层载荷并合成整幅位图，取回像素（分层后的第一手结果）。 */
async function composeImageData(): Promise<ImageData> {
  const mod = (await import('$lib/assets/donationQrPixels')) as QrPixelsModule;
  const [background, code] = await Promise.all([
    decodeBitmap(mod.qrBackgroundPayload()),
    decodeBitmap(mod.qrCodePayload()),
  ]);
  try {
    const canvas = document.createElement('canvas');
    canvas.width = mod.QR_WIDTH;
    canvas.height = mod.QR_HEIGHT;
    // 自检要多次 getImageData 回读，显式声明 willReadFrequently 让浏览器走 CPU 后端
    const ctx = canvas.getContext('2d', { willReadFrequently: true });
    if (!ctx) throw new Error('当前环境无法创建 canvas 2D 上下文');
    // 两张源图都不透明，src-over 合成即精确覆盖，无需额外底色
    ctx.drawImage(background, 0, 0);
    ctx.drawImage(code, mod.QR_CODE_X, mod.QR_CODE_Y, mod.QR_CODE_SIZE, mod.QR_CODE_SIZE);
    // 合成后立刻验静区：不干净就自矫正，保证交给页面的位图一定可扫
    return repairQuietZone(
      ctx,
      { x: mod.QR_CODE_X, y: mod.QR_CODE_Y, size: mod.QR_CODE_SIZE },
      code,
    );
  } finally {
    for (const source of [background, code]) {
      if (typeof ImageBitmap !== 'undefined' && source instanceof ImageBitmap) source.close();
    }
  }
}

/** 取得（并缓存）合成后的收款码像素。并发调用共享同一次合成。 */
export function loadQrImageData(): Promise<ImageData> {
  if (cache) return Promise.resolve(cache);
  if (!pending) {
    pending = composeImageData().then(
      (data) => {
        cache = data;
        pending = null;
        return data;
      },
      (error: unknown) => {
        pending = null;
        throw error;
      },
    );
  }
  return pending;
}

/* -------------------------------------------------------------- 边缘羽化 */

/** smoothstep：两端一阶导数为 0，羽化起步与收尾都不会出现可见折线。 */
function smoothstep(t: number): number {
  return t * t * (3 - 2 * t);
}

/**
 * 复制像素并给四周加 alpha 抗锯齿：边缘最外圈全透明，向内 `width * 0.25%`（5px）处恢复不透明。
 * 只动 alpha 通道，RGB 原样保留，码点颜色与对比度不受影响。
 */
function featherEdges(source: ImageData): ImageData {
  const { width, height } = source;
  const out = new Uint8ClampedArray(source.data);
  const feather = Math.max(1, Math.round(width * EDGE_FEATHER_RATIO));
  for (let y = 0; y < height; y += 1) {
    const dy = Math.min(y, height - 1 - y);
    for (let x = 0; x < width; x += 1) {
      const dx = Math.min(x, width - 1 - x);
      const d = dx < dy ? dx : dy;
      if (d >= feather) continue;
      out[(y * width + x) * 4 + 3] = Math.round(255 * smoothstep(d / feather));
    }
  }
  return new ImageData(out, width, height);
}

/** 取得（并缓存）羽化后的像素；与合成像素分开缓存，合成仍只有一次。 */
export async function loadQrFeatheredImageData(): Promise<ImageData> {
  if (feathered) return feathered;
  const raw = await loadQrImageData();
  if (!feathered) feathered = featherEdges(raw);
  return feathered;
}

/**
 * 预热：提前把合成 + 羽化跑完并写进缓存，让「打开打赏弹层 / 打赏页」时
 * 可以直接同步绘制，窗口与收款码同帧出现，不再出现先出空窗口再补图的
 * 分段感。失败不抛出——真正的绘制路径会再报一次错并进入 error 态。
 */
export function prewarmQr(): Promise<void> {
  return loadQrFeatheredImageData().then(
    () => undefined,
    () => undefined,
  );
}

/* ------------------------------------------------------------------ 绘制 */

/**
 * 把收款码按原尺寸画进 canvas（canvas 的 CSS 尺寸由样式控制，位图始终是构建期像素）。
 * 像素只合成、只羽化一次并缓存，重复绘制（放大层）复用同一份 `ImageData`。
 * 边缘为半透明，因此 canvas 自身不应再铺不透明底色，否则羽化会被底色盖住。
 */
export async function paintQrInto(canvas: HTMLCanvasElement): Promise<void> {
  const data = await loadQrFeatheredImageData();
  canvas.width = data.width;
  canvas.height = data.height;
  const ctx = canvas.getContext('2d');
  if (!ctx) throw new Error('当前环境无法创建 canvas 2D 上下文');
  ctx.clearRect(0, 0, data.width, data.height);
  ctx.putImageData(data, 0, 0);
}
