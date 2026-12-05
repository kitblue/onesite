"""生成显示器屏面的像素级逆向映射表（LUT）。

思路与旧版一致，但四角按新海报重新量测：
  * 屏面在 2048×1152 画布上是一个**圆角四边形**（有透视），不是矩形；
  * 文字纹理（TEX_W × TEX_H）里的每一个像素，要精确落到四边形内的对应像素上；
  * 于是对四边形内每个屏幕像素做**逆向单应性**，解出它在纹理上的 (u, v)。

单应性在屏幕坐标里是「分子线性 / 分母线性」的形式：
    u(x, y) = (a·x + b·y + c) / (g·x + h·y + 1)
固定一行 y 后，分子 (A) 与分母 (C) 都是 x 的一次函数，所以每行只需要存
两个端点的 (A, B, C)，运行时线性插值后再除，即可**精确**还原 (u, v)——
不需要逐像素浮点除法之外的任何三角/矩阵运算。

输出 `web/src/lib/assets/screenLut.ts`，作为 base64 编入前端 JS（产物零图片）。
"""

from __future__ import annotations

import base64
import struct
from pathlib import Path

import numpy as np

# ---------------------------------------------------------------- 几何常量

# 量测自 `C:\Users\ike\Downloads\豆包.png`（2048×1152）的显示器玻璃四角。
# 四条边由逐行/逐列 Sobel 边缘轨迹最小二乘拟合后求交，误差 < 5px。
# 右边界按「亮度跃变」量测，避免压到人物轮廓。
QUAD_MAP = (
    (99.0, 387.0),
    (524.0, 397.6),
    (609.3, 693.3),
    (108.4, 732.0),
)

# 实际可绘制多边形：屏幕右下角被人肩/手臂挡住，按前景遮挡边缘（Hough 直线
# (583,661)-(484,727) 与右边、底边求交）切掉一块，保证不在人物身上写字。
QUAD_CLIP = (
    (99.0, 387.0),
    (524.0, 397.6),
    (597.2, 651.5),
    (526.7, 698.5),
    (108.4, 732.0),
)

# 玻璃四角是圆角，且要保证「滚动的字绝不越出玻璃、不压到人物与杯子」，
# 因此整体向质心内缩一点，得到真正可绘制的四边形。
QUAD_INSET_PX = 4.0

# 文字纹理尺寸：取与屏面近似 1:1 的像素密度，保证字符不糊。
TEX_W = 452
TEX_H = 336

STRIDE = 8
ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "web" / "src" / "lib" / "assets" / "screenLut.ts"
SRC = ROOT / "assets-src" / "donation_poster.png"

# 逐行「亮度跃变」保护：从屏幕内部向右走，第一次出现明显变亮就收边，
# 保证滚动的字符不会画到人物、桌面或显示器边框这些亮部上。
JUMP_DELTA = 22.0
JUMP_MARGIN = 3


def load_gray_smooth() -> np.ndarray:
    """读原图灰度并做 9px 横向均值，压掉高频噪声后再找跃变。"""
    from PIL import Image

    gray = np.asarray(Image.open(SRC).convert("L"), dtype=np.float32)
    kernel = np.ones(9, np.float32) / 9
    return np.apply_along_axis(lambda r: np.convolve(r, kernel, mode="same"), 1, gray)


def inset_quad(quad: tuple[tuple[float, float], ...], px: float):
    """把多边形四角沿「顶点→质心」方向内缩 px 个像素。"""
    c = np.mean(np.array(quad, dtype=np.float64), axis=0)
    out = []
    for p in quad:
        v = c - np.array(p, dtype=np.float64)
        n = np.linalg.norm(v)
        out.append(tuple(np.array(p) + v / n * px))
    return tuple(out)


def homography(src, dst) -> np.ndarray:
    """求把 src 四点映射到 dst 四点的单应矩阵（3×3）。"""
    a = []
    for (x, y), (u, v) in zip(src, dst):
        a.append([x, y, 1, 0, 0, 0, -u * x, -u * y, -u])
        a.append([0, 0, 0, x, y, 1, -v * x, -v * y, -v])
    _, _, vt = np.linalg.svd(np.array(a, dtype=np.float64))
    h = vt[-1].reshape(3, 3)
    return h / h[2, 2]


def point_in_quad(poly, x: float, y: float) -> bool:
    inside = False
    n = len(poly)
    j = n - 1
    for i in range(n):
        xi, yi = poly[i]
        xj, yj = poly[j]
        if (yi > y) != (yj > y) and x < (xj - xi) * (y - yi) / (yj - yi + 1e-12) + xi:
            inside = not inside
        j = i
    return inside


def main() -> None:
    quad = inset_quad(QUAD_MAP, QUAD_INSET_PX)
    clip = inset_quad(QUAD_CLIP, QUAD_INSET_PX)
    # 纹理四角（TL/TR/BR/BL）→ 屏面四边形四角，先求正向，再取逆。
    tex_corners = ((0.0, 0.0), (TEX_W, 0.0), (TEX_W, TEX_H), (0.0, TEX_H))
    h_fwd = homography(tex_corners, quad)
    h_inv = np.linalg.inv(h_fwd)

    xs = [p[0] for p in quad]
    ys = [p[1] for p in quad]
    box_x0 = int(np.floor(min(xs)))
    box_y0 = int(np.floor(min(ys)))
    box_x1 = int(np.ceil(max(xs)))
    box_y1 = int(np.ceil(max(ys)))
    box_w = box_x1 - box_x0
    box_h = box_y1 - box_y0

    raw_rows: list[tuple[int, int, float, float, float, float, float, float]] = []
    covered = 0
    smooth = load_gray_smooth()
    for y in range(box_y0, box_y1):
        py = y + 0.5
        x_in = [x for x in range(box_x0, box_x1) if point_in_quad(clip, x + 0.5, py)]
        if not x_in:
            raw_rows.append((0, 0, 1.0, 1.0, 0.0, 0.0, 1.0, 1.0))
            continue
        x_first, x_last = x_in[0], x_in[-1]
        # 亮度跃变保护：右端遇到亮部（人物 / 桌面 / 边框）就提前收边。
        for x in range(x_first + 8, x_last - 1):
            if smooth[y, x + 6] - smooth[y, x - 2] > JUMP_DELTA:
                x_last = min(x_last, x - JUMP_MARGIN)
                break
        if x_last - x_first < 12:
            raw_rows.append((0, 0, 1.0, 1.0, 0.0, 0.0, 1.0, 1.0))
            continue
        # 同一行的 (A, B, C) 都是 x 的一次函数：只存首末两点的值。
        p0 = h_inv @ np.array([x_first + 0.5, py, 1.0])
        p1 = h_inv @ np.array([x_last + 0.5, py, 1.0])
        n = x_last - x_first + 1
        covered += n
        raw_rows.append(
            (
                x_first - box_x0,
                n,
                float(p0[0]),
                float(p1[0]),
                float(p0[1]),
                float(p1[1]),
                float(p0[2]),
                float(p1[2]),
            )
        )

    # 只保留首末有效行之间的连续区间（运行时按 ROW0 + 行号 定位）。
    idx = [i for i, r in enumerate(raw_rows) if r[1] > 0]
    first, last = idx[0], idx[-1]
    rows = raw_rows[first : last + 1]
    row0 = box_y0 + first
    n_rows = len(rows)

    payload = b"".join(struct.pack(f"<{STRIDE}f", *r) for r in rows)
    b64 = base64.b64encode(payload).decode("ascii")
    b64_lines = [b64[i : i + 96] for i in range(0, len(b64), 96)]

    # ---- 自检：用 LUT 的插值语义还原任意像素，与直接求逆的结果对齐 ----
    def lut_uv(gy: int, gx: int) -> tuple[float, float] | None:
        r = gy - row0
        if not (0 <= r < n_rows):
            return None
        xl, n, al, ar, bl, br, cl, cr = rows[r]
        if n <= 0:
            return None
        dx = gx - box_x0 - xl
        if not (0 <= dx < n):
            return None
        s = dx / (n - 1) if n > 1 else 0.0
        a = al + (ar - al) * s
        b = bl + (br - bl) * s
        c = cl + (cr - cl) * s
        return a / c, b / c

    err = 0.0
    checked = 0
    rng = np.random.default_rng(7)
    for _ in range(4000):
        gx = int(rng.integers(box_x0, box_x1))
        gy = int(rng.integers(row0, row0 + n_rows))
        uv = lut_uv(gy, gx)
        if uv is None:
            continue
        a, b, c = h_inv @ np.array([gx + 0.5, gy + 0.5, 1.0])
        err = max(err, abs(a / c - uv[0]), abs(b / c - uv[1]))
        checked += 1

    header = f'''/**
 * 打赏海报「显示器屏面」的像素级逆向映射表（由 tools/gen_screen_lut.py 生成，勿手改）。
 *
 * 屏面是 2048×1152 画布上的一个透视四边形（玻璃四角已按新海报重新量测，
 * 并向质心内缩 {QUAD_INSET_PX:g}px，保证滚动的字绝不越出玻璃）：
 *   TL({quad[0][0]:.1f}, {quad[0][1]:.1f})  TR({quad[1][0]:.1f}, {quad[1][1]:.1f})
 *   BR({quad[2][0]:.1f}, {quad[2][1]:.1f})  BL({quad[3][0]:.1f}, {quad[3][1]:.1f})
 *
 * 表结构：{n_rows} 行 × {STRIDE} × float32 = {len(payload)} B，
 * 每行 [xL, n, A0, A1, B0, B1, C0, C1]：
 *   u = lerp(A0, A1, s) / lerp(C0, C1, s)，v 同理，s = (x - xL) / (n - 1)
 * 覆盖屏面像素 {covered} 个；四边形以外的像素一律不写，屏面外零改动。
 */

export const SCREEN_TEX_W = {TEX_W};
export const SCREEN_TEX_H = {TEX_H};
export const SCREEN_BOX_X = {box_x0};
export const SCREEN_BOX_Y = {row0};
export const SCREEN_BOX_W = {box_w};
export const SCREEN_BOX_H = {n_rows};
export const SCREEN_LUT_ROW0 = {row0 - box_y0};
export const SCREEN_LUT_ROWS = {n_rows};
export const SCREEN_LUT_STRIDE = {STRIDE};

export const SCREEN_LUT_B64 = ['''

    body = "".join(f'\n  "{ln}",' for ln in b64_lines)
    footer = f'''
].join("");

/** 屏面四角（测试与文档用）。 */
export const SCREEN_QUAD = [
  [{quad[0][0]:.2f}, {quad[0][1]:.2f}],
  [{quad[1][0]:.2f}, {quad[1][1]:.2f}],
  [{quad[2][0]:.2f}, {quad[2][1]:.2f}],
  [{quad[3][0]:.2f}, {quad[3][1]:.2f}],
] as const;
'''

    OUT.write_text(header + body + footer, encoding="utf-8")
    print(
        {
            "quad": [[round(v, 2) for v in p] for p in quad],
            "tex": [TEX_W, TEX_H],
            "box": [box_x0, row0, box_w, n_rows],
            "rows": n_rows,
            "covered": covered,
            "payload_bytes": len(payload),
            "b64_chars": len(b64),
            "selfcheck_samples": checked,
            "selfcheck_max_err": round(err, 6),
            "out": str(OUT),
        }
    )


if __name__ == "__main__":
    main()
