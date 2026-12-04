/**
 * 打赏收款码的**运行时重建**：把 `donationQrPixels` 里的压缩像素数据解压、反过滤，
 * 直接 `putImageData` 到 canvas。全程不经过任何图片解码器（Image / createImageBitmap /
 * <img> 都不用），因此渲染结果与源图逐像素一致。
 *
 * 像素数据体积较大（约 1.4MB 压缩负载），调用方应**动态 import** 本模块，
 * 让 Vite 把它切成独立 chunk，避免拖慢首屏。
 */

interface QrPixelsModule {
  QR_PIXEL_WIDTH: number;
  QR_PIXEL_HEIGHT: number;
  qrPixelPayload: () => string;
}

const BPP = 3;

let cache: ImageData | null = null;
let pending: Promise<ImageData> | null = null;

function base64ToBytes(b64: string): Uint8Array {
  // 像素数据的 base64 是带换行的模板字符串，先剔除所有空白字符
  const bin = atob(b64.replace(/\s+/g, ''));
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i += 1) bytes[i] = bin.charCodeAt(i);
  return bytes;
}

function paeth(a: number, b: number, c: number): number {
  const p = a + b - c;
  const pa = Math.abs(p - a);
  const pb = Math.abs(p - b);
  const pc = Math.abs(p - c);
  if (pa <= pb && pa <= pc) return a;
  if (pb <= pc) return b;
  return c;
}

/** 解压并反过滤成 RGBA（alpha 全不透明）。 */
async function decodeToImageData(): Promise<ImageData> {
  const mod = (await import('$lib/assets/donationQrPixels')) as QrPixelsModule;
  const width = mod.QR_PIXEL_WIDTH;
  const height = mod.QR_PIXEL_HEIGHT;
  if (typeof DecompressionStream === 'undefined') {
    throw new Error('当前浏览器不支持 DecompressionStream');
  }
  const packed = base64ToBytes(mod.qrPixelPayload());
  const stream = new Blob([packed as BlobPart]).stream().pipeThrough(new DecompressionStream('deflate'));
  const raw = new Uint8Array(await new Response(stream).arrayBuffer());

  const stride = width * BPP;
  const rgba = new Uint8ClampedArray(width * height * 4);
  let prev = new Uint8Array(stride);
  let pos = 0;
  for (let y = 0; y < height; y += 1) {
    const filter = raw[pos];
    pos += 1;
    const cur = raw.subarray(pos, pos + stride);
    pos += stride;
    for (let i = 0; i < stride; i += 1) {
      const a = i >= BPP ? cur[i - BPP] : 0;
      const b = prev[i];
      const c = i >= BPP ? prev[i - BPP] : 0;
      if (filter === 1) cur[i] = (cur[i] + a) & 0xff;
      else if (filter === 2) cur[i] = (cur[i] + b) & 0xff;
      else if (filter === 3) cur[i] = (cur[i] + ((a + b) >> 1)) & 0xff;
      else if (filter === 4) cur[i] = (cur[i] + paeth(a, b, c)) & 0xff;
    }
    const base = y * width * 4;
    for (let x = 0; x < width; x += 1) {
      const s = x * BPP;
      const d = base + x * 4;
      rgba[d] = cur[s];
      rgba[d + 1] = cur[s + 1];
      rgba[d + 2] = cur[s + 2];
      rgba[d + 3] = 255;
    }
    prev = cur;
  }
  return new ImageData(rgba, width, height);
}

/** 取得（并缓存）收款码像素。并发调用共享同一次解码。 */
function loadQrImageData(): Promise<ImageData> {
  if (cache) return Promise.resolve(cache);
  if (!pending) {
    pending = decodeToImageData().then(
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

/** 把收款码按原尺寸画进 canvas（canvas 的 CSS 尺寸由样式控制，位图始终是原图像素）。 */
export async function paintQrInto(canvas: HTMLCanvasElement): Promise<void> {
  const data = await loadQrImageData();
  canvas.width = data.width;
  canvas.height = data.height;
  const ctx = canvas.getContext('2d');
  if (!ctx) throw new Error('无法获取 canvas 2d 上下文');
  ctx.putImageData(data, 0, 0);
}
