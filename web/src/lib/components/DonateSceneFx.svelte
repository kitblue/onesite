<script lang="ts">
  /**
   * 打赏海报上的代码叠加层：纯色底、矢量标语、气泡图标、咖啡热气、屏内滚动代码。
   * 不引入任何图片素材，前端产物仍然零图片文件。
   *
   * 位图只负责照片本身；海报里那些「放大就会糊」的元素全部改由代码绘制：
   *
   * 1. **纯色底与文字**（`$lib/assets/donatePoster`，由 `tools/gen_qr_pixels.py` 量测生成）：
   *    位图里的绿色面板、白卡、二维码白板、两句标语、底部气泡图标都已在构建期抹平成纯色，
   *    这里用 SVG 路径与 `<text>` 重绘。文字带 `textLength` 锁定墨迹宽度，
   *    任意缩放都是矢量边缘，不再有位图缩放糊化和绿色的压缩噪点。
   * 2. **热气**：三缕曲线叠在咖啡杯口（`CUP_RIM`）上方，错峰循环上升，暖色渐变 + 模糊，
   *    两端淡出，杯口不留硬边。
   * 3. **屏内滚动代码**：像素级 LUT 逆映射，`tools/gen_screen_lut.py` 按显示器玻璃四角
   *    （内缩 7px）生成逐行逆单应性表，编进 `$lib/assets/screenLut`；运行时把代码画进离屏
   *    纹理，再按表逐像素写入与位图同网格的 canvas，`putImageData` 一次性上屏。
   *    四边形外 alpha 恒为 0，屏面外、人物、杯子、二维码区域一个像素都不会被碰到。
   */
  import {
    BRAND,
    ICON,
    PANEL_CARD,
    PANEL_CARD_D,
    PANEL_GREEN,
    PANEL_GREEN_D,
    PLATE_PATH,
    STEAM_PATHS,
    TITLE,
  } from '$lib/assets/donatePoster';
  import {
    SCREEN_BOX_H,
    SCREEN_BOX_W,
    SCREEN_BOX_X,
    SCREEN_BOX_Y,
    SCREEN_LUT_B64,
    SCREEN_LUT_ROW0,
    SCREEN_LUT_ROWS,
    SCREEN_LUT_STRIDE,
    SCREEN_TEX_H,
    SCREEN_TEX_W,
  } from '$lib/assets/screenLut';

  interface Props {
    /** 位图宽度（像素），默认与构建期画布一致。 */
    width?: number;
    /** 位图高度（像素）。 */
    height?: number;
  }

  let { width = 2048, height = 1152 }: Props = $props();

  /** defs 里的 id 必须唯一：门户弹层、独立页与放大层可能同时挂载多份。 */
  const uid = `fx${Math.random().toString(36).slice(2, 9)}`;

  /** 行高与字号：纹理 1:1 对应屏面像素，所以字号就是最终显示字号。 */
  const LINE_H = 19;
  const FONT_SIZE = 17;
  /** 文字距屏面左边界的内边距。 */
  const CODE_PAD_X = 6;
  /** 滚动一个文本块（BLOCK_H）所需的秒数。 */
  const ROLL_SECONDS = 13;

  /** 屏上滚动的等宽文本：颜色贴屏幕发光色，权重压低，避免抢主体。 */
  const CODE_LINES: readonly { text: string; color: string; alpha: number }[] = [
    { text: 'export function start() {', color: '#ffd479', alpha: 0.74 },
    { text: '  const scene = create();', color: '#8ff5d6', alpha: 0.62 },
    { text: '  const qr = decode(seed);', color: '#8ff5d6', alpha: 0.62 },
    { text: '  scene.paint(qr);', color: '#a8e3ff', alpha: 0.58 },
    { text: '  for (const m of qr) {', color: '#ffd479', alpha: 0.66 },
    { text: '    scene.draw(m);', color: '#a8e3ff', alpha: 0.58 },
    { text: '  }', color: '#8ff5d6', alpha: 0.58 },
    { text: '  return scene.tick();', color: '#8ff5d6', alpha: 0.62 },
    { text: '}', color: '#ffd479', alpha: 0.72 },
    { text: '', color: '#8ff5d6', alpha: 0 },
    { text: '// brew 37.2C thanks', color: '#6f9a8d', alpha: 0.56 },
    { text: 'scene.render(ctx);', color: '#a8e3ff', alpha: 0.58 },
  ];

  /** 一份文本块的高度：滚动位移正好等于它，两份首尾相接即可无缝循环。 */
  const BLOCK_H = LINE_H * CODE_LINES.length;
  const TEX_H = BLOCK_H * 2;

  const FONT_STACK =
    "ui-monospace, SFMono-Regular, Menlo, Consolas, 'Cascadia Mono', monospace";

  /**
   * 全局动画基准：卡片、弹层、放大层会同时挂多份本组件，
   * 时间轴必须共用同一原点，否则点开放大时滚动代码与热气会从头重播，
   * 看起来「和原图不是一回事」。挂在全局对象上，后续实例复用首个实例的原点。
   */
  const FX_T0: number = (() => {
    const g = globalThis as unknown as { __donateFxT0?: number };
    if (typeof g.__donateFxT0 !== 'number') {
      g.__donateFxT0 = typeof performance !== 'undefined' ? performance.now() : 0;
    }
    return g.__donateFxT0;
  })();

  /** 三缕热气的循环时长，必须与 `.steam path:nth-child(n)` 的 animation-duration 一致。 */
  const STEAM_DURS = [3.8, 4.4, 4] as const;

  /**
   * 把每缕热气的动画相位对齐到全局时间轴：负延时 = 当前应处的进度，
   * 任意时刻挂载都直接跳到「此刻本该在的位置」，两个实例永远同帧。
   */
  const STEAM_DELAYS = STEAM_PATHS.map((path, i) => {
    const dur = STEAM_DURS[i] ?? 3.8;
    const nowSec = (performance.now() - FX_T0) / 1000;
    const phase = (((nowSec + path.delay) % dur) + dur) % dur;
    return `-${phase.toFixed(3)}s`;
  });

  /** 标签文字用的中文字体栈：与构建期量测 ink 尺寸时一致。 */
  const CJK_STACK =
    "'Microsoft YaHei', 'PingFang SC', 'HarmonyOS Sans SC', system-ui, sans-serif";

  /** canvas 按百分比贴在位图的屏面位置上，与背景图共用同一套缩放规则。 */
  const boxStyle = $derived(
    [
      `left:${(SCREEN_BOX_X / width) * 100}%`,
      `top:${(SCREEN_BOX_Y / height) * 100}%`,
      `width:${(SCREEN_BOX_W / width) * 100}%`,
      `height:${(SCREEN_BOX_H / height) * 100}%`,
    ].join(';'),
  );

  /** 海报矢量层用 viewBox 铺满整幅画布，配合 preserveAspectRatio="none" 与位图逐像素对齐。 */
  const viewBox = $derived(`0 0 ${width} ${height}`);

  /** base64 → Float32Array（LUT 为小端 float32，与 struct '<f' 一致）。 */
  function decodeLut(encoded: string): Float32Array {
    const bin = atob(encoded);
    const bytes = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i += 1) {
      bytes[i] = bin.charCodeAt(i);
    }
    return new Float32Array(bytes.buffer);
  }

  /** 上下收边：12% / 88% 处淡入淡出，保证滚动块进出屏面时不出现硬切。 */
  function buildFade(h: number): Float32Array {
    const fade = new Float32Array(h);
    const edge = Math.max(1, h * 0.12);
    for (let y = 0; y < h; y += 1) {
      const t = y + 0.5;
      if (t < edge) {
        fade[y] = t / edge;
      } else if (t > h - edge) {
        fade[y] = Math.max(0, (h - t) / edge);
      } else {
        fade[y] = 1;
      }
    }
    return fade;
  }

  interface PixelMap {
    /** 每个屏面像素对应的纹理字节偏移（未含滚动位移）。 */
    base: Int32Array;
    /** 每行在 base 中的起点。 */
    starts: Int32Array;
    /** 每行有效像素个数。 */
    counts: Int32Array;
    /** 每行首个像素在目标 ImageData 中的字节偏移。 */
    dstStarts: Int32Array;
    /** 覆盖的像素总数。 */
    covered: number;
  }

  /**
   * 把行压缩的 LUT 展开成逐像素的纹理索引表，只在挂载时算一次。
   * 屏幕行固定时 U / V / W 都是 x 的线性函数，插值分子分母再相除即可精确还原 (u, v)。
   */
  function buildPixelMap(): PixelMap {
    const lut = decodeLut(SCREEN_LUT_B64);
    const starts = new Int32Array(SCREEN_LUT_ROWS);
    const counts = new Int32Array(SCREEN_LUT_ROWS);
    const dstStarts = new Int32Array(SCREEN_LUT_ROWS);

    let covered = 0;
    for (let r = 0; r < SCREEN_LUT_ROWS; r += 1) {
      const n = lut[r * SCREEN_LUT_STRIDE + 1] | 0;
      counts[r] = n;
      covered += n;
    }

    const base = new Int32Array(covered);
    let p = 0;
    for (let r = 0; r < SCREEN_LUT_ROWS; r += 1) {
      const o = r * SCREEN_LUT_STRIDE;
      const n = counts[r];
      const xL = lut[o] | 0;
      const uL = lut[o + 2];
      const uR = lut[o + 3];
      const vL = lut[o + 4];
      const vR = lut[o + 5];
      const wL = lut[o + 6];
      const wR = lut[o + 7];
      const inv = n > 1 ? 1 / (n - 1) : 0;

      starts[r] = p;
      dstStarts[r] = ((SCREEN_LUT_ROW0 + r) * SCREEN_BOX_W + xL) * 4;

      for (let k = 0; k < n; k += 1) {
        const s = k * inv;
        const w = wL + (wR - wL) * s;
        let u = (uL + (uR - uL) * s) / w;
        let v = (vL + (vR - vL) * s) / w;
        if (u < 0) u = 0;
        else if (u > SCREEN_TEX_W - 1) u = SCREEN_TEX_W - 1;
        if (v < 0) v = 0;
        else if (v > SCREEN_TEX_H - 1) v = SCREEN_TEX_H - 1;
        base[p] = ((v | 0) * SCREEN_TEX_W + (u | 0)) * 4;
        p += 1;
      }
    }

    return { base, starts, counts, dstStarts, covered };
  }

  let canvasEl = $state<HTMLCanvasElement | null>(null);
  let rootEl = $state<HTMLDivElement | null>(null);

  /**
   * 热气相位对齐必须落在「元素已经进 DOM」之后再做：
   * 组件实例化到真正插入渲染之间还隔着一次渲染，按实例化时刻算相位会整体滞后，
   * 放大层就会比卡片上的热气慢半拍。这里在挂载当帧用负延时把进度顶到全局时间轴。
   */
  $effect(() => {
    const root = rootEl;
    if (!root) return;
    const nowSec = (performance.now() - FX_T0) / 1000;
    root.querySelectorAll<SVGPathElement>('.steam path').forEach((el, i) => {
      const idx = i % STEAM_PATHS.length;
      const dur = STEAM_DURS[idx] ?? 3.8;
      const offset = STEAM_PATHS[idx]?.delay ?? 0;
      const phase = (((nowSec + offset) % dur) + dur) % dur;
      el.style.animationDelay = `-${phase.toFixed(3)}s`;
    });
  });

  $effect(() => {
    const canvas = canvasEl;
    if (!canvas) return;

    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    const map = buildPixelMap();
    const fade = buildFade(SCREEN_BOX_H);

    // 离屏纹理：纵向放两份文本块，滚动位移范围 [0, BLOCK_H) 内不需要取模
    const tex = document.createElement('canvas');
    tex.width = SCREEN_TEX_W;
    tex.height = TEX_H;
    const tctx = tex.getContext('2d', { willReadFrequently: true });
    if (!tctx) return;
    const src = tctx.createImageData(SCREEN_TEX_W, TEX_H).data;

    const paintTexture = () => {
      tctx.clearRect(0, 0, SCREEN_TEX_W, TEX_H);
      tctx.font = `${FONT_SIZE}px ${FONT_STACK}`;
      tctx.textBaseline = 'middle';
      for (let pass = 0; pass < 2; pass += 1) {
        for (let i = 0; i < CODE_LINES.length; i += 1) {
          const line = CODE_LINES[i];
          if (!line.text || line.alpha <= 0) continue;
          tctx.globalAlpha = line.alpha;
          tctx.fillStyle = line.color;
          tctx.fillText(line.text, CODE_PAD_X, pass * BLOCK_H + i * LINE_H + LINE_H / 2);
        }
      }
      tctx.globalAlpha = 1;
      src.set(tctx.getImageData(0, 0, SCREEN_TEX_W, TEX_H).data);
    };

    paintTexture();

    const img = ctx.createImageData(SCREEN_BOX_W, SCREEN_BOX_H);
    const dst = img.data;
    const strideBytes = SCREEN_TEX_W * 4;
    const base = map.base;
    const starts = map.starts;
    const counts = map.counts;
    const dstStarts = map.dstStarts;

    const reduceQuery =
      typeof window.matchMedia === 'function'
        ? window.matchMedia('(prefers-reduced-motion: reduce)')
        : null;
    let reduce = reduceQuery?.matches ?? false;

    let raf = 0;

    const draw = (now: number) => {
      raf = requestAnimationFrame(draw);
      // 位移基于全局基准而不是本实例首帧：放大层是后挂载的新实例，
      // 用首帧计时会让代码从第一行重新滚，和卡片上看到的不是同一帧。
      const shift = reduce
        ? 0
        : Math.floor((((now - FX_T0) / 1000) * BLOCK_H) / ROLL_SECONDS) % BLOCK_H;
      const shiftBytes = shift * strideBytes;

      for (let r = 0; r < SCREEN_LUT_ROWS; r += 1) {
        const n = counts[r];
        const a = fade[SCREEN_LUT_ROW0 + r];
        let si = starts[r];
        let di = dstStarts[r];
        for (let k = 0; k < n; k += 1) {
          const p = base[si] + shiftBytes;
          dst[di] = src[p];
          dst[di + 1] = src[p + 1];
          dst[di + 2] = src[p + 2];
          dst[di + 3] = src[p + 3] * a;
          si += 1;
          di += 4;
        }
      }

      ctx.putImageData(img, 0, 0);
    };

    const onMotionChange = () => {
      reduce = reduceQuery?.matches ?? false;
    };

    // 字体就绪后重排一次纹理，避免首帧用到回退字形
    document.fonts?.ready.then(() => {
      paintTexture();
    });

    reduceQuery?.addEventListener('change', onMotionChange);
    raf = requestAnimationFrame(draw);

    return () => {
      cancelAnimationFrame(raf);
      reduceQuery?.removeEventListener('change', onMotionChange);
    };
  });

  /** 热气三缕：宽度略有差异，animation-delay 由几何常量给出。 */
  const STEAM_WIDTHS = [15, 16, 15] as const;
  /** 亮芯层线宽：比雾层细，靠清晰边缘把热气"勾"出来。 */
  const STEAM_CORE_WIDTHS = [4.5, 5, 4.5] as const;
</script>

<div class="fx" aria-hidden="true" bind:this={rootEl}>
  <!-- 海报矢量层：纯色底 + 二维码白板镂空 + 矢量标语 + 气泡图标 + 热气，全代码绘制 -->
  <svg
    class="poster-layer"
    viewBox={viewBox}
    preserveAspectRatio="none"
    aria-hidden="true"
    focusable="false"
  >
    <defs>
      <!-- 热气：底部淡出、中段偏暖、顶部再淡出，两端都不出现截断感 -->
      <linearGradient id={`${uid}-steam`} x1="0" y1="1" x2="0" y2="0">
        <stop offset="0%" stop-color="#ffc07a" stop-opacity="0.12" />
        <stop offset="36%" stop-color="#ffe6c4" stop-opacity="1" />
        <stop offset="100%" stop-color="#fffaf2" stop-opacity="0" />
      </linearGradient>
      <!-- 热气亮芯：比雾层更白、更实，负责把轮廓勾出来 -->
      <linearGradient id={`${uid}-steam-core`} x1="0" y1="1" x2="0" y2="0">
        <stop offset="0%" stop-color="#ffd9a6" stop-opacity="0.2" />
        <stop offset="40%" stop-color="#fff4e2" stop-opacity="0.92" />
        <stop offset="100%" stop-color="#ffffff" stop-opacity="0" />
      </linearGradient>
      <filter id={`${uid}-soft`} x="-70%" y="-70%" width="240%" height="240%">
        <feGaussianBlur stdDeviation="6" />
      </filter>
      <!-- 白板镂空：白底 - 圆角白板 = 只在白板处透出下层无损码面 -->
      <mask id={`${uid}-plate-cut`} maskUnits="userSpaceOnUse" x="0" y="0" width={width} height={height}>
        <rect x="0" y="0" width={width} height={height} fill="#fff" />
        <path d={PLATE_PATH} fill="#000" />
      </mask>
    </defs>

    <!--
      纯色底：绿底 + 弧线以下白卡。二维码白板用 mask 挖空，露出下层 canvas 码面。
      早期用 evenodd 把白板子路径拼进绿底路径，顶点序列自交，浏览器会画成两个
      斜三角，正是“二维码被挡一半”的成因；现改为 mask，几何上不可能再压住码面。
    -->
    <path d={PANEL_GREEN_D} fill={PANEL_GREEN} mask={`url(#${uid}-plate-cut)`} />
    <path d={PANEL_CARD_D} fill={PANEL_CARD} mask={`url(#${uid}-plate-cut)`} />

    <!-- 标语：矢量文字，textLength 锁定墨迹宽度，任意缩放都清晰 -->
    <g class="poster-text" style={`font-family:${CJK_STACK}`}>
      <text
        x={TITLE.x}
        y={TITLE.baseline}
        font-size={TITLE.size}
        fill={TITLE.fill}
        textLength={TITLE.width}
        lengthAdjust="spacingAndGlyphs"
        >{TITLE.text}</text
      >
      <text
        x={BRAND.x}
        y={BRAND.baseline}
        font-size={BRAND.size}
        fill={BRAND.fill}
        textLength={BRAND.width}
        lengthAdjust="spacingAndGlyphs"
        >{BRAND.text}</text
      >
    </g>

    <!-- 底部绿色气泡图标：气泡轮廓 + 白色对勾描边折线 -->
    <path d={ICON.bubble} fill={ICON.fill} />
    <path
      d={ICON.check}
      fill="none"
      stroke={ICON.checkFill}
      stroke-width={ICON.checkWidth}
      stroke-linecap="round"
      stroke-linejoin="round"
    />

    <!--
      杯口热气：每缕画两层——外层模糊雾团负责"体量"，内层亮芯负责"轮廓"。
      只画单层模糊时，缩小到手机宽度后线宽折算不到 2 CSS px，会被高斯模糊彻底摊平，
      视觉上等于没有热气；补一层不模糊的亮芯后，任意缩放都能看清热气在动。
    -->
    <g
      class="steam steam-haze"
      filter={`url(#${uid}-soft)`}
      fill="none"
      stroke={`url(#${uid}-steam)`}
      stroke-linecap="round"
    >
      {#each STEAM_PATHS as path, i (path.d)}
        <path
          d={path.d}
          stroke-width={STEAM_WIDTHS[i] ?? 8}
          style={`animation-delay:${STEAM_DELAYS[i] ?? `-${path.delay}s`}`}
        />
      {/each}
    </g>
    <g class="steam steam-core" fill="none" stroke={`url(#${uid}-steam-core)`} stroke-linecap="round">
      {#each STEAM_PATHS as path, i (path.d)}
        <path
          d={path.d}
          stroke-width={STEAM_CORE_WIDTHS[i] ?? 4}
          style={`animation-delay:${STEAM_DELAYS[i] ?? `-${path.delay}s`}`}
        />
      {/each}
    </g>
  </svg>

  <!-- 屏面字符：像素级写入，四边形外 alpha 恒为 0 -->
  <canvas
    class="px"
    bind:this={canvasEl}
    width={SCREEN_BOX_W}
    height={SCREEN_BOX_H}
    style={boxStyle}
  ></canvas>
</div>

<style>
  .fx {
    position: absolute;
    inset: 0;
    display: block;
    width: 100%;
    height: 100%;
    border-radius: inherit;
    overflow: hidden;
    pointer-events: none;
  }

  /*
   * 矢量层用 viewBox + preserveAspectRatio="none" 铺满画布：容器与位图同为 16:9，
   * 因此矢量与位图逐像素对齐，任何屏幕宽度都不需要 JS 重算位置。
   */
  .poster-layer {
    position: absolute;
    inset: 0;
    display: block;
    width: 100%;
    height: 100%;
    overflow: visible;
  }

  .poster-text text {
    white-space: pre;
    font-weight: 500;
  }

  /* 与背景位图同像素网格：整块 canvas 只是位图上的屏面包围盒，缩放规则完全一致 */
  .px {
    position: absolute;
    display: block;
    image-rendering: auto;
  }

  .steam path {
    transform-box: fill-box;
    transform-origin: 50% 100%;
    animation: fx-steam 3.8s ease-in-out infinite;
    will-change: transform, opacity;
  }

  .steam path:nth-child(2) {
    animation-duration: 4.4s;
  }

  .steam path:nth-child(3) {
    animation-duration: 4s;
  }

  /*
   * 热气抬高后必须始终留在杯口上方：位移幅度收紧，避免尾段钻回杯身被裁掉。
   * 位移一律用百分比（相对这一缕热气自身的包围盒）而不是 px：
   * px 是绝对长度，小卡片上刚好、放大层里等于没动；
   * 换成百分比后，上升幅度随容器等比缩放，放大后看到的还是同一个动作。
   */
  @keyframes fx-steam {
    0% {
      opacity: 0;
      transform: translateY(16%) scale(0.96, 0.62);
    }
    18% {
      opacity: 0.92;
    }
    55% {
      opacity: 0.72;
    }
    85% {
      opacity: 0.4;
    }
    100% {
      opacity: 0;
      transform: translateY(-52%) scale(1.04, 1.12);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .steam path {
      animation: none;
      opacity: 0.62;
    }
  }
</style>
