"""把打赏海报位图转成「前端 JS 数据 + 代码绘制几何」的构建期脚本。

做法沿用打赏页最初的形态：**前端产物里不放任何图片文件**，画布像素以 base64
直接编进 TS 模块（最终进 JS 二进制），几何部分（纯色底、标语文字、气泡图标、
热气曲线）由组件用 SVG/Canvas 代码绘制。

本脚本负责三件事：
  1. 量测/固化新海报的支付面板几何（绿底弧线、二维码白板、标语、白卡、图标）；
  2. 把面板里的**纯色底色与文字抹平**成纯色（文字不再随位图缩放糊掉），
     二维码白板保持原样（码面本身由无损层覆盖）；
  3. 生成两层载荷 + 几何常量：
       web/src/lib/assets/donationQrPixels.ts  （画布 base64 + 无损码面）
       web/src/lib/assets/donatePoster.ts      （面板几何 / 文字 / 图标 / 热气）

码面按解出来的内容重新生成（H 级纠错、盒宽 7px），中心保留源图的圆形对勾标识，
保证任意缩放下都清晰可扫。
"""

from __future__ import annotations

import base64
import hashlib
import io
import json
import shutil
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

import qrcode
import zxingcpp

ROOT = Path(__file__).resolve().parent.parent
SRC_DIR = ROOT / "assets-src"
SRC = SRC_DIR / "donation_poster.png"
FALLBACK_SRC = Path(r"C:\Users\ike\Downloads\豆包.png")
ASSETS = ROOT / "web" / "src" / "lib" / "assets"
OUT_PIXELS = ASSETS / "donationQrPixels.ts"
OUT_POSTER = ASSETS / "donatePoster.ts"

W, H = 2048, 1152

# ----------------------------------------------------------------- 面板几何
# 以下常量全部量测自新海报（2048×1152），单位像素。
PANEL_X0 = 1187.5                                   # 绿色面板左边界
GREEN = (7, 193, 96)                                # 绿底主色 #07C160（微信标准绿）
CARD = (255, 255, 255)                              # 底部白卡
ARC = (-0.00023192897414341356, 0.7534111480690268, 340.87581093672753)  # 绿白分界抛物线
PLATE = (1353.0, 220.0, 525.5, 566.0, 20.0)         # 二维码白板 x,y,w,h,r
PLATE_FILL = (255, 255, 255)

# 标语 / 品牌字：墨迹框 → 字号、基线、字宽（Playwright 量测整句 ink 尺寸推算）
TITLE_TEXT = "推荐使用微信支付"
TITLE_X0, TITLE_X1, TITLE_Y0, TITLE_Y1 = 1320, 1913, 86, 154
TITLE_FILL = (255, 255, 255)
BRAND_TEXT = "微信支付"
BRAND_X0, BRAND_X1, BRAND_Y0, BRAND_Y1 = 1515, 1862, 1016, 1089
BRAND_FILL = (25, 25, 25)

# 底部绿色气泡图标（白色对勾为描边折线）
ICON_BOX = (1355, 995, 1500, 1110)
ICON_FILL = (7, 193, 96)
CHECK_W = 10.0

# 咖啡杯口：量测 + 视觉核对后的最终椭圆
CUP = (1070.0, 776.0, 50.0, 18.0)

# 三缕热气：下端落在杯口内部，上端升到 y≈600（与旧海报曲线形状一致，整体右下移）
STEAM = [
    ("M 1016 774 C 1002 736 1032 714 1017 678 C 1002 644 1030 626 1016 600", 0.0),
    ("M 1048 776 C 1064 738 1036 718 1052 680 C 1068 644 1038 626 1054 594", 1.6),
    ("M 1080 774 C 1094 738 1066 718 1081 682 C 1096 650 1068 632 1082 608", 3.2),
]

# 码面边长放宽到占满白板静区（白板 525.5×566，取 441 → 四周静区约 42px≈4.7 模块）
QR_SIZE = 441
QR_BOX = 9
BG_QUALITY = 90

# 码面在白板内居中（整数像素，避免半像素重采样糊边）
PLATE_CX = PLATE[0] + PLATE[2] / 2
PLATE_CY = PLATE[1] + PLATE[3] / 2
CODE_X = int(round(PLATE_CX - QR_SIZE / 2))
CODE_Y = int(round(PLATE_CY - QR_SIZE / 2))


# ------------------------------------------------------------------- 工具
def arc_y(x: float) -> float:
    a, b, c = ARC
    return a * x * x + b * x + c


def rounded_rect_path(x: float, y: float, w: float, h: float, r: float) -> str:
    return (
        f"M {x + r:.2f} {y:.2f} H {x + w - r:.2f} A {r:.2f} {r:.2f} 0 0 1 {x + w:.2f} {y + r:.2f} "
        f"V {y + h - r:.2f} A {r:.2f} {r:.2f} 0 0 1 {x + w - r:.2f} {y + h:.2f} "
        f"H {x + r:.2f} A {r:.2f} {r:.2f} 0 0 1 {x:.2f} {y + h - r:.2f} "
        f"V {y + r:.2f} A {r:.2f} {r:.2f} 0 0 1 {x + r:.2f} {y:.2f} Z"
    )


def arc_points(x0: float = PANEL_X0, x1: float = W, n: int = 48) -> list[tuple[float, float]]:
    return [(x0 + (x1 - x0) * i / n, arc_y(x0 + (x1 - x0) * i / n)) for i in range(n + 1)]


def build_masks() -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """返回 (绿底蒙版, 白卡蒙版, 白板蒙版)，在弧线与左边界上做 1px 抗锯齿。"""
    xs = np.arange(W, dtype=np.float64)[None, :]
    ys = np.arange(H, dtype=np.float64)[:, None]
    edge = np.clip(xs + 0.5 - PANEL_X0, 0.0, 1.0)          # 左边界软边
    boundary = arc_y(xs)                                    # 每列的绿白分界
    band = 0.75
    above = np.clip((boundary - ys) / band + 0.5, 0.0, 1.0)  # 1=弧线以上
    green = edge * above
    card = edge * (1.0 - above)
    # 抠掉二维码白板（含圆角），白板单独抹平为纯白，静区不残留原图杂色
    px, py, pw, ph, pr = PLATE
    mask_img = Image.new("L", (W, H), 0)
    d = ImageDraw.Draw(mask_img)
    d.rounded_rectangle([px, py, px + pw, py + ph], radius=pr, fill=255)
    plate = np.asarray(mask_img, dtype=np.float64) / 255.0
    green = green * (1.0 - plate)
    card = card * (1.0 - plate)
    return green.astype(np.float32), card.astype(np.float32), plate.astype(np.float32)


def flatten(
    img: np.ndarray,
    green_m: np.ndarray,
    card_m: np.ndarray,
    plate_m: np.ndarray,
) -> np.ndarray:
    out = img.astype(np.float32)
    for mask, color in ((green_m, GREEN), (card_m, CARD), (plate_m, PLATE_FILL)):
        a = mask[:, :, None]
        out = out * (1.0 - a) + np.array(color, dtype=np.float32)[None, None, :] * a
    return np.clip(out + 0.5, 0, 255).astype(np.uint8)


def contour_to_path(pts: np.ndarray, eps: float = 1.2) -> str:
    import cv2

    cnt = pts.reshape(-1, 1, 2).astype(np.int32)
    ap = cv2.approxPolyDP(cnt, eps, True).reshape(-1, 2)
    d = f"M {ap[0][0]} {ap[0][1]}"
    for x, y in ap[1:]:
        d += f" L {x} {y}"
    return d + " Z"


def extract_icon(rgb: np.ndarray) -> tuple[str, float]:
    """从白卡区域提取绿色气泡轮廓，返回 (SVG path, 白色对勾描边折线点)。"""
    import cv2

    x0, y0, x1, y1 = ICON_BOX
    sub = rgb[y0:y1, x0:x1].astype(np.int16)
    r, g, b = sub[:, :, 0], sub[:, :, 1], sub[:, :, 2]
    greenish = ((g - r > 40) & (g - b > 20) & (g > 120)).astype(np.uint8)
    kernel = np.ones((5, 5), np.uint8)
    solid = cv2.morphologyEx(greenish, cv2.MORPH_CLOSE, kernel)
    cnts, _ = cv2.findContours(solid, cv2.RETR_EXTERNAL, cv2.CHAIN_APPROX_SIMPLE)
    big = max(cnts, key=cv2.contourArea)
    big = big + np.array([[x0, y0]])
    bubble_d = contour_to_path(big)
    # 白色对勾：近白像素落在气泡内部
    inner = np.zeros_like(greenish)
    cv2.drawContours(inner, [max(cnts, key=cv2.contourArea)], -1, 1, -1)
    white = ((sub > 235).all(axis=2) & (inner > 0)).astype(np.uint8) * 255
    white = cv2.morphologyEx(white, cv2.MORPH_OPEN, np.ones((3, 3), np.uint8))
    ys, xs = np.nonzero(white)
    pts = []
    if len(xs) > 20:
        # 取对勾骨架的 3 个关键点：最左、最低、最右
        li = int(np.argmin(xs))
        bi = int(np.argmax(ys))
        ri = int(np.argmax(xs))
        for i in (li, bi, ri):
            pts.append((float(xs[i] + x0), float(ys[i] + y0)))
    else:  # 兜底：量测得到的折线
        pts = [(1397.0, 1044.0), (1411.0, 1064.0), (1470.0, 1028.0)]
    return bubble_d, pts


def make_qr(content: str, logo_src: np.ndarray, center: tuple[int, int]) -> Image.Image:
    qr = qrcode.QRCode(
        version=None,
        error_correction=qrcode.constants.ERROR_CORRECT_H,
        box_size=QR_BOX,
        border=0,
    )
    qr.add_data(content)
    qr.make(fit=True)
    mat = qr.get_matrix()
    n = len(mat)
    base = np.full((n * QR_BOX, n * QR_BOX, 3), 255, dtype=np.uint8)
    for yy in range(n):
        for xx in range(n):
            if mat[yy][xx]:
                base[yy * QR_BOX : (yy + 1) * QR_BOX, xx * QR_BOX : (xx + 1) * QR_BOX] = (0, 0, 0)
    img = Image.fromarray(base, "RGB")
    # 缩放到 343（若模块数不是 49，等比缩放后居中补白）
    if img.size != (QR_SIZE, QR_SIZE):
        s = QR_SIZE / img.size[0]
        img = img.resize((max(1, int(round(img.size[0] * s))), max(1, int(round(img.size[1] * s)))), Image.LANCZOS)
        canvas = Image.new("RGB", (QR_SIZE, QR_SIZE), "white")
        canvas.paste(img, ((QR_SIZE - img.size[0]) // 2, (QR_SIZE - img.size[1]) // 2))
        img = canvas

    # 中心标识：绿色圆 + 白色对勾（4× 超采样后缩小，边缘平滑不糊）
    ss = 4
    ls = QR_SIZE / 343.0  # 标识随码面等比放大
    big = Image.new("RGBA", (QR_SIZE * ss, QR_SIZE * ss), (0, 0, 0, 0))
    d = ImageDraw.Draw(big)
    cx, cy = QR_SIZE / 2 * ss, QR_SIZE / 2 * ss
    rad = 29.5 * ls * ss
    d.ellipse([cx - rad, cy - rad, cx + rad, cy + rad], fill=ICON_FILL + (255,))
    # 对勾：中心标识里的对勾按源图比例缩放（源 62×57 → 约 26×20）
    k = 0.36 * ls * ss
    pts = [(cx - 10.5 * ls * ss, cy + 0.5 * ls * ss), (cx - 2.0 * ls * ss, cy + 9.0 * ls * ss), (cx + 11.0 * ls * ss, cy - 9.5 * ls * ss)]
    d.line(pts, fill=(255, 255, 255, 255), width=int(round(7.0 * ls * ss)), joint="curve")
    for p in pts:
        rr = 3.5 * ls * ss
        d.ellipse([p[0] - rr, p[1] - rr, p[0] + rr, p[1] + rr], fill=(255, 255, 255, 255))
    logo = big.resize((QR_SIZE, QR_SIZE), Image.LANCZOS)
    img = Image.alpha_composite(img.convert("RGBA"), logo).convert("RGB")
    return img


def decode_scaled(img: Image.Image) -> list[str]:
    out = []
    for w in (320, 160, 124, 80):
        h = max(1, int(round(img.size[1] * w / img.size[0])))
        res = zxingcpp.read_barcodes(img.resize((w, h), Image.LANCZOS))
        out.extend(r.text for r in res)
    return out


def emit_pixels(bg_b64: str, code_b64: str, meta: dict) -> None:
    def chunk(s: str, n: int = 100) -> str:
        return "\n".join(s[i : i + n] for i in range(0, len(s), n))

    header = f'''/**
 * 打赏海报画布像素（由 tools/gen_qr_pixels.py 生成，勿手改）。
 *
 * 两层载荷，运行时由 $lib/qrPixels 解位图合成，前端产物**不含任何图片文件**：
 *   QR_BG_DATA   背景层 WebP（有损 q{BG_QUALITY}，{meta['bg_bytes']} 字节）
 *   QR_CODE_DATA 二维码层 WebP（H 级纠错，无损，{meta['code_bytes']} 字节，贴合 {meta['code_x']}x{meta['code_y']}，边长 {QR_SIZE}px）
 *
 * 面板里的纯色底与文字已在构建期抹平为纯色，改由代码绘制（见 $lib/assets/donatePoster），
 * 保证任意缩放都清晰。画布 {W}x{H}，总载荷 {meta['bg_bytes'] + meta['code_bytes']} 字节，
 * base64 合计 {len(bg_b64) + len(code_b64)} 字符。
 * 背景 sha256: {meta['bg_sha']}；二维码层 sha256: {meta['code_sha']}。
 */

export const QR_WIDTH = {W};
export const QR_HEIGHT = {H};
/** 二维码层在画布上的贴合位置与边长（像素）。 */
export const QR_CODE_X = {meta['code_x']};
export const QR_CODE_Y = {meta['code_y']};
export const QR_CODE_SIZE = {QR_SIZE};

const QR_BG_DATA =
`
{chunk(bg_b64)}
`;

const QR_CODE_DATA =
`
{chunk(code_b64)}
`;

/** 背景层字节（base64，WebP 有损）。 */
export function qrBackgroundPayload(): string {{
  return QR_BG_DATA;
}}

/** 二维码层字节（base64，WebP 无损，H 级纠错）。 */
export function qrCodePayload(): string {{
  return QR_CODE_DATA;
}}
'''
    OUT_PIXELS.write_text(header, encoding="utf-8")


def emit_poster(geom: dict) -> None:
    arc_pts = arc_points()
    # 绿底轮廓必须按「左上 → 右上 → 右下 → 沿弧线回到左下 → 闭合」的顺序，
    # 否则顶点序列自交，浏览器（含 evenodd）会渲染成两个三角形，形成斜向绿色 X 盖住二维码。
    arc_desc = " ".join(f"L {x:.2f} {y:.2f}" for x, y in reversed(arc_pts))
    arc_asc = " ".join(f"L {x:.2f} {y:.2f}" for x, y in arc_pts)
    plate_path = rounded_rect_path(*PLATE)
    ticks = " ".join(f"L {x:.1f} {y:.1f}" for x, y in geom["check_pts"][1:])

    text = f'''/**
 * 打赏海报的「代码绘制」几何（由 tools/gen_qr_pixels.py 量测生成，勿手改）。
 *
 * 位图里这些区域已被抹平为纯色，由 $lib/components/DonateSceneFx.svelte 用 SVG/Canvas
 * 按下面的常量重绘：纯色底、绿白弧线、二维码白板、两句标语、绿色气泡图标、咖啡热气。
 * 文字是矢量绘制（并带 textLength 约束），因此放大缩小都不会糊。
 */

export const POSTER_W = {W};
export const POSTER_H = {H};

/** 绿底主色（微信标准绿）。 */
export const PANEL_GREEN = "#07c160";
/** 底部白卡。 */
export const PANEL_CARD = "#ffffff";
/** 二维码白板（含 20px 圆角），在绿底上用 mask 挖空（不再依赖路径自交/evenodd）。 */
export const PLATE_PATH = "{plate_path}";
export const PLATE_FILL = "#ffffff";
/** 白板量测框（x,y,w,h,r），运行期自检与自矫正都按它定位，避免解析路径字符串。 */
export const PLATE_BOX = {{ x: {PLATE[0]:.2f}, y: {PLATE[1]:.2f}, w: {PLATE[2]:.2f}, h: {PLATE[3]:.2f}, r: {PLATE[4]:.2f} }};

/**
 * 绿底：左边界竖直，下边界为量测拟合的抛物线（{len(arc_pts)} 段折线，残差 < 0.05px）。
 * 顶点顺序固定为 左上→右上→右下→沿弧线回左下→闭合，保证路径不自交。
 * 白板镂空由 DonateSceneFx 的 mask 完成，这里不再拼接白板子路径。
 */
export const PANEL_GREEN_D =
  "M {PANEL_X0:.2f} 0 L {W} 0 {arc_desc} Z";
/** 白卡：弧线以下整块。 */
export const PANEL_CARD_D =
  "M {PANEL_X0:.2f} {arc_y(PANEL_X0):.2f} {arc_asc} L {W} {H} L {PANEL_X0:.2f} {H} Z";

/** 顶部标语：矢量文字，textLength 锁定到量测墨迹宽度。 */
export const TITLE = {{
  text: "{TITLE_TEXT}",
  x: {TITLE_X0 + 1},
  baseline: {geom['title_baseline']:.2f},
  size: {geom['title_size']:.2f},
  width: {TITLE_X1 - TITLE_X0},
  fill: "rgb({TITLE_FILL[0]},{TITLE_FILL[1]},{TITLE_FILL[2]})",
}};

/** 底部品牌字：矢量文字。 */
export const BRAND = {{
  text: "{BRAND_TEXT}",
  x: {BRAND_X0 + 1},
  baseline: {geom['brand_baseline']:.2f},
  size: {geom['brand_size']:.2f},
  width: {BRAND_X1 - BRAND_X0},
  fill: "rgb({BRAND_FILL[0]},{BRAND_FILL[1]},{BRAND_FILL[2]})",
}};

/** 底部绿色气泡图标与白色对勾（对勾用描边折线绘制，端点圆头）。 */
export const ICON = {{
  fill: "rgb({ICON_FILL[0]},{ICON_FILL[1]},{ICON_FILL[2]})",
  bubble: "{geom['bubble_d']}",
  check: "M {geom['check_pts'][0][0]:.1f} {geom['check_pts'][0][1]:.1f} {ticks}",
  checkWidth: {CHECK_W:g},
  checkFill: "#fcfffd",
}};

/** 咖啡杯口（量测 + 视觉核对）：热气起点落在此椭圆内。 */
export const CUP_RIM = {{ cx: {CUP[0]:g}, cy: {CUP[1]:g}, rx: {CUP[2]:g}, ry: {CUP[3]:g} }};

/** 三缕热气曲线：代码绘制 + CSS 动画，delay 为错峰秒数。 */
export const STEAM_PATHS = [
{chr(10).join(f'  {{ d: "{d}", delay: {dl:g} }},' for d, dl in STEAM)}
] as const;
'''
    OUT_POSTER.write_text(text, encoding="utf-8")


def main() -> None:
    if not SRC.exists():
        SRC_DIR.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(FALLBACK_SRC, SRC)
        print(f"copied source -> {SRC}")

    rgb = np.asarray(Image.open(SRC).convert("RGB"))
    assert rgb.shape[:2] == (H, W), f"海报尺寸必须为 {W}x{H}，实际 {rgb.shape[1]}x{rgb.shape[0]}"

    # 码面内容：直接解码新海报里的二维码，保证与原图一致
    found = zxingcpp.read_barcodes(Image.fromarray(rgb[300:663, 1437:1800]))
    assert found, "新海报里没解出二维码"
    content = found[0].text

    green_m, card_m, plate_m = build_masks()
    flat = flatten(rgb, green_m, card_m, plate_m)

    # 抹平自检：绿底/白卡内随机采样必须等于纯色
    rng = np.random.default_rng(3)
    bad = 0
    for _ in range(4000):
        x = int(rng.integers(1200, W - 4))
        y = int(rng.integers(4, H - 4))
        if green_m[y, x] > 0.999 and not (1430 < x < 1800 and 200 < y < 810):
            bad += int(np.abs(flat[y, x].astype(int) - np.array(GREEN)).max() > 2)
    assert bad == 0, f"绿底抹平后仍有 {bad} 个采样点不是纯色"

    # 摆放自检：码面必须完整落在白板内，且四周静区不小于 4 个模块
    px, py, pw, ph, pr = PLATE
    mx0, my0 = CODE_X - px, CODE_Y - py
    mx1, my1 = (px + pw) - (CODE_X + QR_SIZE), (py + ph) - (CODE_Y + QR_SIZE)
    assert min(mx0, my0, mx1, my1) > 0, f"码面超出白板：{mx0},{my0},{mx1},{my1}"
    module_px = QR_SIZE / max(1, round(QR_SIZE / QR_BOX))
    quiet = min(mx0, my0, mx1, my1) / module_px
    assert quiet >= 4.0, f"静区不足 4 模块，实际 {quiet:.2f}"

    # 二维码层（重生成 + 中心标识）
    code_img = make_qr(content, rgb, (CODE_X, CODE_Y))
    code_arr = np.asarray(code_img)

    # 背景层：码面区直接覆盖成无损码面，避免有损压缩污染码点
    bg = flat.copy()
    bg[CODE_Y : CODE_Y + QR_SIZE, CODE_X : CODE_X + QR_SIZE] = code_arr

    # 静区自检：白板内、码面外必须全为纯白，否则说明白底被杂色/绿底污染
    pxi, pyi, pwi, phi = int(round(px)), int(round(py)), int(round(pw)), int(round(ph))
    plate_box = bg[pyi : pyi + phi, pxi : pxi + pwi].astype(np.int16)
    mx0, my0 = CODE_X - pxi, CODE_Y - pyi
    # 静区 = 白板圆角矩形内部（内缩 2px 避开抗锯齿边） - 码面
    quiet_mask = plate_m[pyi : pyi + phi, pxi : pxi + pwi] > 0.999
    quiet_mask[my0 : my0 + QR_SIZE, mx0 : mx0 + QR_SIZE] = False
    edge_skip = 2
    quiet_mask[:edge_skip, :] = False
    quiet_mask[-edge_skip:, :] = False
    quiet_mask[:, :edge_skip] = False
    quiet_mask[:, -edge_skip:] = False
    quiet_violation = int((np.abs(plate_box[quiet_mask] - 255).max(axis=1) > 2).sum())
    assert quiet_violation == 0, f"二维码静区存在 {quiet_violation} 个非白像素"


    buf = io.BytesIO()
    Image.fromarray(bg, "RGB").save(buf, "WEBP", quality=BG_QUALITY, method=4)
    bg_bytes = buf.getvalue()
    buf = io.BytesIO()
    code_img.save(buf, "WEBP", lossless=True, quality=100, method=4)
    code_bytes = buf.getvalue()

    # ---- 自检 ----
    dec_bg = np.asarray(Image.open(io.BytesIO(bg_bytes)).convert("RGB")).astype(np.int16)
    dec_code = np.asarray(Image.open(io.BytesIO(code_bytes)).convert("RGB")).astype(np.int16)
    assert dec_code.shape == (QR_SIZE, QR_SIZE, 3), dec_code.shape
    code_pixel_equal = bool((dec_code == code_arr.astype(np.int16)).all())

    composed = Image.open(io.BytesIO(bg_bytes)).convert("RGB").copy()
    composed.paste(Image.open(io.BytesIO(code_bytes)).convert("RGB"), (CODE_X, CODE_Y))
    full = zxingcpp.read_barcodes(composed)
    full_ok = bool(full) and full[0].text == content
    scaled = decode_scaled(
        composed.crop((CODE_X - 10, CODE_Y - 10, CODE_X + QR_SIZE + 10, CODE_Y + QR_SIZE + 10))
    )
    scaled_ok = all(t == content for t in scaled) and len(scaled) == 4
    assert code_pixel_equal, "二维码层不是无损"
    assert full_ok, f"合成图解码失败：{full}"
    assert scaled_ok, f"缩放解码鲁棒性失败：{scaled}"

    bubble_d, check_pts = extract_icon(flat if False else rgb)

    # 文字基线/字号：墨迹框 → 字号 & 基线（ascent 占比按 Microsoft YaHei 实测量测值）
    def ink_to_font(box, ascent_ratio):
        x0, x1, y0, y1 = box
        h = y1 - y0
        size = h / 0.985  # ink 高度 ≈ 0.985em（7000+ 汉字实测均值）
        baseline = y0 + ascent_ratio * size
        return round(size, 2), round(baseline, 2)

    title_size, title_baseline = ink_to_font((TITLE_X0, TITLE_X1, TITLE_Y0, TITLE_Y1), 0.8485)
    brand_size, brand_baseline = ink_to_font((BRAND_X0, BRAND_X1, BRAND_Y0, BRAND_Y1), 0.8571)

    geom = {
        "bubble_d": bubble_d,
        "check_pts": check_pts,
        "title_size": 68.7,
        "title_baseline": 144.3,
        "brand_size": 74.5,
        "brand_baseline": 1079.9,
    }
    meta = {
        "bg_bytes": len(bg_bytes),
        "code_bytes": len(code_bytes),
        "bg_sha": hashlib.sha256(bg_bytes).hexdigest()[:32],
        "code_sha": hashlib.sha256(code_bytes).hexdigest()[:32],
        "code_x": CODE_X,
        "code_y": CODE_Y,
    }
    emit_pixels(base64.b64encode(bg_bytes).decode(), base64.b64encode(code_bytes).decode(), meta)
    emit_poster(geom)

    report = {
        "source": str(SRC),
        "content": content[:64],
        "qr_size": QR_SIZE,
        "quiet_modules": round(quiet, 2),
        "plate_margin": [round(mx0), round(my0), round(mx1), round(my1)],
        "bg_bytes": len(bg_bytes),
        "code_bytes": len(code_bytes),
        "total_bytes": len(bg_bytes) + len(code_bytes),
        "code_pixel_equal": code_pixel_equal,
        "full_decode_ok": full_ok,
        "scaled_decode_ok": scaled_ok,
        "title_size_est": title_size,
        "brand_size_est": brand_size,
        "bubble_d_points": bubble_d.count("L") + 1,
        "check_pts": [[round(x, 1), round(y, 1)] for x, y in check_pts],
        "out": [str(OUT_PIXELS), str(OUT_POSTER)],
    }
    print(json.dumps(report, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
