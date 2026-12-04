/**
 * 打赏收款码的**运行时重建**：把 `donationQrPixels` 里的压缩像素数据解压、反过滤，
 * 再交给 GPU 着色器把纹理按 1:1 采样画进 canvas（WebGPU 优先，退化到 WebGL2 / WebGL1，
 * 最后兜底 canvas 2D 的 `putImageData`）。全程不经过任何图片解码器（Image /
 * createImageBitmap / <img> 都不用），因此渲染结果与源图逐像素一致。
 *
 * 逐像素一致的关键约定（三条路径共用）：
 * - 位图尺寸恒等于源图尺寸，片元与纹素一一对应，采样器一律 NEAREST + CLAMP；
 * - 纹理按 RGBA8 原样上传，不做预乘 alpha、不做色彩空间转换，输出到非 sRGB 帧缓冲；
 * - 关掉混合 / 抖动 / 抗锯齿，保证写入值等于采样值。
 *
 * 像素数据体积较大（约 1.4MB 压缩负载），调用方应**动态 import** 本模块，
 * 让 Vite 把它切成独立 chunk，避免拖慢首屏。
 */

export type QrBackend = 'webgpu' | 'webgl2' | 'webgl' | 'canvas2d';

export interface QrPaintResult {
  backend: QrBackend;
  width: number;
  height: number;
}

interface QrPixelsModule {
  QR_PIXEL_WIDTH: number;
  QR_PIXEL_HEIGHT: number;
  qrPixelPayload: () => string;
}

const BPP = 3;

let cache: ImageData | null = null;
let pending: Promise<ImageData> | null = null;

/* ------------------------------------------------------------------ 解码 */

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
export function loadQrImageData(): Promise<ImageData> {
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

/* ------------------------------------------------------- WebGPU 最小类型 */

/**
 * 只声明本文件用到的 WebGPU 接口，避免为一张收款码引入 `@webgpu/types` 依赖。
 * 结构按 WebGPU 规范（2024 版）裁剪，字段名与浏览器实现一致。
 */
interface GpuTextureView {
  readonly __gpuTextureView?: never;
}
interface GpuTexture {
  createView(): GpuTextureView;
  destroy(): void;
}
interface GpuQueue {
  writeTexture(
    destination: { texture: GpuTexture },
    data: Uint8Array,
    dataLayout: { bytesPerRow: number; rowsPerImage: number },
    size: [number, number, number],
  ): void;
  submit(commandBuffers: unknown[]): void;
  onSubmittedWorkDone(): Promise<void>;
}
interface GpuRenderPass {
  setPipeline(pipeline: unknown): void;
  setBindGroup(index: number, bindGroup: unknown): void;
  draw(vertexCount: number, instanceCount?: number): void;
  end(): void;
}
interface GpuDevice {
  readonly queue: GpuQueue;
  createTexture(descriptor: Record<string, unknown>): GpuTexture;
  createSampler(descriptor: Record<string, unknown>): unknown;
  createShaderModule(descriptor: { code: string }): unknown;
  createRenderPipeline(descriptor: Record<string, unknown>): unknown;
  createRenderPipelineAsync(descriptor: Record<string, unknown>): Promise<unknown>;
  createBindGroup(descriptor: Record<string, unknown>): unknown;
  createCommandEncoder(): { beginRenderPass(descriptor: Record<string, unknown>): GpuRenderPass; finish(): unknown };
  destroy(): void;
}
interface GpuCanvasContext {
  configure(configuration: Record<string, unknown>): void;
  getCurrentTexture(): GpuTexture;
}
interface GpuAdapter {
  requestDevice(descriptor?: Record<string, unknown>): Promise<GpuDevice>;
}
interface GpuNamespace {
  requestAdapter(options?: Record<string, unknown>): Promise<GpuAdapter | null>;
  getPreferredCanvasFormat(): string;
}

function gpuNamespace(): GpuNamespace | null {
  const nav = navigator as Navigator & { gpu?: GpuNamespace };
  return typeof nav.gpu?.requestAdapter === 'function' ? nav.gpu : null;
}

/* ----------------------------------------------------------- 后端探测 */

const WGSL = /* wgsl */ `
struct VOut {
  @builtin(position) position: vec4<f32>,
  @location(0) uv: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) index: u32) -> VOut {
  var corners = array<vec2<f32>, 6>(
    vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(-1.0, 1.0),
    vec2<f32>(-1.0, 1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0)
  );
  let corner = corners[index];
  var out: VOut;
  out.position = vec4<f32>(corner, 0.0, 1.0);
  // 纹素第一行是图像顶部，clip space y=+1 是屏幕顶部，故 uv.y 取反
  out.uv = vec2<f32>((corner.x + 1.0) * 0.5, (1.0 - corner.y) * 0.5);
  return out;
}

@group(0) @binding(0) var qrTexture: texture_2d<f32>;
@group(0) @binding(1) var qrSampler: sampler;

@fragment
fn fs(input: VOut) -> @location(0) vec4<f32> {
  return textureSample(qrTexture, qrSampler, input.uv);
}
`;

let gpuDevicePromise: Promise<GpuDevice | null> | null = null;
/** 设备探测失败后的冷却截止时间，避免每帧都重新申请适配器。 */
let gpuRetryAfter = 0;
const GPU_RETRY_COOLDOWN = 3_000;

/** 丢掉缓存的设备，让下一次绘制重新探测（设备丢失 / 绘制抛错时使用）。 */
function resetGpuDevice(): void {
  gpuDevicePromise = null;
  gpuRetryAfter = Date.now() + GPU_RETRY_COOLDOWN;
}

/**
 * 探测并缓存 WebGPU 设备。用 `createRenderPipelineAsync` 校验着色器可编译，
 * 避免"设备拿到了但管线建不起来"时才在真实画布上失败（那时无法回退）。
 *
 * 注意：适配器申请在浏览器启动初期（GPU 进程尚未就绪）可能短暂返回 null，
 * 因此这里重试若干次，且失败结果不永久缓存，冷却后允许再次探测。
 */
function ensureGpuDevice(): Promise<GpuDevice | null> {
  if (gpuDevicePromise) return gpuDevicePromise;
  if (Date.now() < gpuRetryAfter) return Promise.resolve(null);

  gpuDevicePromise = (async () => {
    const gpu = gpuNamespace();
    if (!gpu) {
      gpuDevicePromise = null;
      gpuRetryAfter = Date.now() + GPU_RETRY_COOLDOWN;
      return null;
    }

    let device: GpuDevice | null = null;
    try {
      let adapter: GpuAdapter | null = null;
      for (let attempt = 0; attempt < 3 && !adapter; attempt += 1) {
        adapter = await gpu.requestAdapter();
        if (!adapter) await new Promise((resolve) => setTimeout(resolve, 120 * (attempt + 1)));
      }
      if (!adapter) {
        resetGpuDevice();
        return null;
      }
      device = await adapter.requestDevice();
      const module = device.createShaderModule({ code: WGSL });
      await device.createRenderPipelineAsync({
        layout: 'auto',
        vertex: { module, entryPoint: 'vs' },
        fragment: { module, entryPoint: 'fs', targets: [{ format: gpu.getPreferredCanvasFormat() }] },
        primitive: { topology: 'triangle-list' },
      });
      return device;
    } catch {
      device?.destroy();
      resetGpuDevice();
      return null;
    }
  })();

  return gpuDevicePromise;
}

const WEBGL_VERTEX = `
attribute vec2 aPos;
varying vec2 vUv;
void main() {
  vUv = vec2((aPos.x + 1.0) * 0.5, (1.0 - aPos.y) * 0.5);
  gl_Position = vec4(aPos, 0.0, 1.0);
}
`;

const WEBGL_FRAGMENT = `
precision highp float;
uniform sampler2D uTex;
varying vec2 vUv;
void main() {
  gl_FragColor = texture2D(uTex, vUv);
}
`;

let webglVersionPromise: Promise<'webgl2' | 'webgl' | null> | null = null;

/** 用一次性画布探测 WebGL 可用性（含着色器编译与链接），结果缓存。 */
function ensureWebglVersion(): Promise<'webgl2' | 'webgl' | null> {
  if (webglVersionPromise) return webglVersionPromise;
  webglVersionPromise = (async () => {
    for (const version of ['webgl2', 'webgl'] as const) {
      const probe = document.createElement('canvas');
      probe.width = 1;
      probe.height = 1;
      const gl = probe.getContext(version, { alpha: false, antialias: false, depth: false, stencil: false }) as
        | WebGL2RenderingContext
        | WebGLRenderingContext
        | null;
      if (!gl) continue;
      if (compileWebglProgram(gl)) return version;
    }
    return null;
  })();
  return webglVersionPromise;
}

function compileShader(gl: WebGLRenderingContext, type: number, source: string): WebGLShader | null {
  const shader = gl.createShader(type);
  if (!shader) return null;
  gl.shaderSource(shader, source);
  gl.compileShader(shader);
  if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
    gl.deleteShader(shader);
    return null;
  }
  return shader;
}

/** 编译并链接一次，成功返回 program；任何一步失败返回 null。 */
function compileWebglProgram(gl: WebGLRenderingContext): WebGLProgram | null {
  const vs = compileShader(gl, gl.VERTEX_SHADER, WEBGL_VERTEX);
  const fs = compileShader(gl, gl.FRAGMENT_SHADER, WEBGL_FRAGMENT);
  if (!vs || !fs) {
    if (vs) gl.deleteShader(vs);
    if (fs) gl.deleteShader(fs);
    return null;
  }
  const program = gl.createProgram();
  if (!program) {
    gl.deleteShader(vs);
    gl.deleteShader(fs);
    return null;
  }
  gl.attachShader(program, vs);
  gl.attachShader(program, fs);
  gl.linkProgram(program);
  gl.deleteShader(vs);
  gl.deleteShader(fs);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
    gl.deleteProgram(program);
    return null;
  }
  return program;
}

/* --------------------------------------------------------------- 绘制 */

function paintWithCanvas2d(canvas: HTMLCanvasElement, data: ImageData): QrPaintResult {
  const ctx = canvas.getContext('2d');
  if (!ctx) throw new Error('无法获取 canvas 2d 上下文');
  ctx.putImageData(data, 0, 0);
  return { backend: 'canvas2d', width: data.width, height: data.height };
}

function paintWithWebgl(canvas: HTMLCanvasElement, data: ImageData, version: 'webgl2' | 'webgl'): QrPaintResult {
  canvas.width = data.width;
  canvas.height = data.height;
  const attributes: WebGLContextAttributes = {
    alpha: false,
    antialias: false,
    depth: false,
    stencil: false,
    premultipliedAlpha: false,
    preserveDrawingBuffer: true,
  };
  const gl = canvas.getContext(version, attributes) as WebGLRenderingContext | null;
  if (!gl) throw new Error(`无法获取 ${version} 上下文`);

  const program = compileWebglProgram(gl);
  if (!program) throw new Error('着色器编译失败');

  gl.disable(gl.BLEND);
  gl.disable(gl.DEPTH_TEST);
  gl.disable(gl.STENCIL_TEST);
  gl.disable(gl.DITHER);
  gl.viewport(0, 0, data.width, data.height);

  const texture = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, texture);
  // 上传参数全部按"原样字节"设置，避免任何 alpha 预乘或色彩空间转换
  gl.pixelStorei(gl.UNPACK_ALIGNMENT, 4);
  gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, false);
  gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, false);
  gl.pixelStorei(gl.UNPACK_COLORSPACE_CONVERSION_WEBGL, gl.NONE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, data.width, data.height, 0, gl.RGBA, gl.UNSIGNED_BYTE, data.data);

  const buffer = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), gl.STATIC_DRAW);
  const location = gl.getAttribLocation(program, 'aPos');
  gl.enableVertexAttribArray(location);
  gl.vertexAttribPointer(location, 2, gl.FLOAT, false, 0, 0);

  gl.useProgram(program);
  gl.activeTexture(gl.TEXTURE0);
  gl.bindTexture(gl.TEXTURE_2D, texture);
  gl.uniform1i(gl.getUniformLocation(program, 'uTex'), 0);
  gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
  gl.flush();

  return { backend: version, width: data.width, height: data.height };
}

function paintWithWebgpu(canvas: HTMLCanvasElement, data: ImageData, device: GpuDevice, format: string): QrPaintResult {
  canvas.width = data.width;
  canvas.height = data.height;
  const context = canvas.getContext('webgpu') as unknown as GpuCanvasContext | null;
  if (!context) throw new Error('无法获取 webgpu 上下文');
  context.configure({ device, format, alphaMode: 'opaque' });

  const bytesPerRow = data.width * 4;
  const texture = device.createTexture({
    size: [data.width, data.height, 1],
    format: 'rgba8unorm',
    usage: 0x04 | 0x02, // TEXTURE_BINDING | COPY_DST
  });
  device.queue.writeTexture(
    { texture },
    new Uint8Array(data.data.buffer, data.data.byteOffset, data.data.byteLength),
    { bytesPerRow, rowsPerImage: data.height },
    [data.width, data.height, 1],
  );

  const module = device.createShaderModule({ code: WGSL });
  const pipeline = device.createRenderPipeline({
    layout: 'auto',
    vertex: { module, entryPoint: 'vs' },
    fragment: { module, entryPoint: 'fs', targets: [{ format }] },
    primitive: { topology: 'triangle-list' },
  });
  const bindGroup = device.createBindGroup({
    layout: (pipeline as { getBindGroupLayout(index: number): unknown }).getBindGroupLayout(0),
    entries: [
      { binding: 0, resource: texture.createView() },
      { binding: 1, resource: device.createSampler({ magFilter: 'nearest', minFilter: 'nearest' }) },
    ],
  });

  const encoder = device.createCommandEncoder();
  const pass = encoder.beginRenderPass({
    colorAttachments: [
      {
        view: context.getCurrentTexture().createView(),
        clearValue: { r: 0, g: 0, b: 0, a: 1 },
        loadOp: 'clear',
        storeOp: 'store',
      },
    ],
  });
  pass.setPipeline(pipeline);
  pass.setBindGroup(0, bindGroup);
  pass.draw(6, 1);
  pass.end();
  device.queue.submit([encoder.finish()]);
  texture.destroy();

  return { backend: 'webgpu', width: data.width, height: data.height };
}

/**
 * 把收款码按原尺寸画进 canvas（canvas 的 CSS 尺寸由样式控制，位图始终是原图像素）。
 * 优先 WebGPU，其次 WebGL2 / WebGL1，全部不可用时退到 canvas 2D 的 `putImageData`。
 */
export async function paintQrInto(canvas: HTMLCanvasElement): Promise<QrPaintResult> {
  const data = await loadQrImageData();

  const device = await ensureGpuDevice();
  if (device) {
    try {
      const format = gpuNamespace()?.getPreferredCanvasFormat() ?? 'bgra8unorm';
      return paintWithWebgpu(canvas, data, device, format);
    } catch (error) {
      // 设备可能在运行期丢失，丢掉缓存后继续往下走 WebGL / 2D
      resetGpuDevice();
      console.warn('[qrPixels] WebGPU 渲染失败，回退 WebGL', error);
    }
  }

  const version = await ensureWebglVersion();
  if (version) {
    try {
      return paintWithWebgl(canvas, data, version);
    } catch (error) {
      // 同上：某种环境下 WebGL 初始化可能失败，交给 2D 兜底
      console.warn('[qrPixels] WebGL 渲染失败，回退 2D', error);
    }
  }

  canvas.width = data.width;
  canvas.height = data.height;
  return paintWithCanvas2d(canvas, data);
}
