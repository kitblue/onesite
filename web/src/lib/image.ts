/**
 * 图标归一化：把用户上传的位图缩放到「合适大小」。
 *
 * 站点图标、分类图标库都直接入库并原样输出，浏览器按 20~64px 渲染；
 * 用户常常上传 2000px 的照片或 16px 的截图，前者浪费空间与带宽，
 * 后者被放大后糊成一片。这里在**上传前**用 canvas 统一处理：
 * 长边超过上限就缩小，长边小于下限就适当放大，宽高比保持不变。
 *
 * SVG（矢量）、ICO（多尺寸）、GIF（动画）不做处理，原样上传。
 */

/** 可直接解码重绘的位图类型；其余（svg/ico/gif）原样保留。 */
const RASTER_TYPES = new Set([
  'image/png',
  'image/jpeg',
  'image/jpg',
  'image/webp',
  'image/bmp',
  'image/avif',
]);

/** 归一化参数：长边上限、长边下限（避免小图被拉伸显示）。 */
export interface NormalizeIconOptions {
  /** 长边上限，默认 256（卡片按 64px 显示，2 倍图足够）。 */
  max?: number;
  /** 长边下限，默认 64；低于该值的图标会被放大到 64。 */
  min?: number;
}

/** 把 Blob 解码成可绘制的图像，优先用 createImageBitmap。 */
async function decode(blob: Blob): Promise<ImageBitmap | HTMLImageElement> {
  if (typeof createImageBitmap === 'function') {
    return await createImageBitmap(blob);
  }
  const url = URL.createObjectURL(blob);
  try {
    const img = new Image();
    img.decoding = 'sync';
    await new Promise<void>((resolve, reject) => {
      img.onload = () => resolve();
      img.onerror = () => reject(new Error('图片解码失败'));
      img.src = url;
    });
    return img;
  } finally {
    // 交给浏览器在图片加载完成后回收
    setTimeout(() => URL.revokeObjectURL(url), 10_000);
  }
}

/** 输出格式：png 保透明，其余统一转 webp 省体积。 */
function outputType(blob: Blob): string {
  return blob.type === 'image/png' ? 'image/png' : 'image/webp';
}

/** 按输出格式修正文件名后缀，避免“png 后缀 + webp 内容”的错配。 */
function renameFor(blob: Blob, name: string): string {
  const base = name.replace(/\.[^./\\]+$/, '') || 'icon';
  if (blob.type === 'image/webp') return `${base}.webp`;
  if (blob.type === 'image/png') return `${base}.png`;
  return name;
}

/**
 * 归一化图标：返回处理后的 File（保留原名主体，后缀随输出格式）。
 * 处理失败时原样返回，绝不因为缩放失败而阻断上传。
 */
export async function normalizeIcon(file: File, options: NormalizeIconOptions = {}): Promise<File> {
  const max = options.max ?? 256;
  const min = options.min ?? 64;
  if (!RASTER_TYPES.has(file.type)) return file;
  if (file.size === 0) return file;

  let source: ImageBitmap | HTMLImageElement | null = null;
  try {
    source = await decode(file);
    const width = source.width;
    const height = source.height;
    if (!width || !height) return file;

    const longest = Math.max(width, height);
    let scale = 1;
    if (longest > max) {
      scale = max / longest;
    } else if (longest < min) {
      scale = min / longest;
    }
    // 尺寸已经合适：仅统一格式（顺带压掉超大体积），不做重采样
    const targetWidth = Math.max(1, Math.round(width * scale));
    const targetHeight = Math.max(1, Math.round(height * scale));

    const canvas = document.createElement('canvas');
    canvas.width = targetWidth;
    canvas.height = targetHeight;
    const ctx = canvas.getContext('2d');
    if (!ctx) return file;
    ctx.imageSmoothingEnabled = true;
    ctx.imageSmoothingQuality = 'high';
    // 透明图标转 webp 时也保留 alpha，这里不铺底色
    ctx.drawImage(source as CanvasImageSource, 0, 0, targetWidth, targetHeight);

    const type = outputType(file);
    const quality = type === 'image/webp' ? 0.92 : undefined;
    const out = await new Promise<Blob | null>((resolve) => {
      canvas.toBlob((blob) => resolve(blob), type, quality);
    });
    if (!out) return file;
    // 处理结果反而更大（小图重编码常见）：保留原图
    if (out.size >= file.size && scale === 1) return file;
    return new File([out], renameFor(out, file.name), { type: out.type, lastModified: Date.now() });
  } catch {
    return file;
  } finally {
    if (source && 'close' in source && typeof source.close === 'function') {
      source.close();
    }
  }
}

/** 说明性文案：给界面展示“已自动缩放到 Npx 以内”。 */
export const ICON_MAX_EDGE = 256;
