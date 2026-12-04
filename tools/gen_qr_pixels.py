#!/usr/bin/env python3
"""把打赏收款码源图转成前端可用的「像素数据模块」。

不再把图片资源打进前端产物：源图在构建期被解码成 RGB 像素，
按 PNG 行过滤 + zlib(deflate) 压缩后以 base64 常量的形式写进 TS 模块，
运行时由浏览器 DecompressionStream 解压、反过滤后 putImageData 到 canvas，
不经过任何图片解码器，保证与源图**逐像素一致**。

用法：
    python tools/gen_qr_pixels.py            # 生成模块并自检
    python tools/gen_qr_pixels.py --check    # 只校验现有模块与源图一致
"""

from __future__ import annotations

import argparse
import base64
import hashlib
import json
import sys
import zlib
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "assets-src" / "donation_qr.webp"
OUT = ROOT / "web" / "src" / "lib" / "assets" / "donationQrPixels.ts"

# 与运行时 decoder 约定的过滤策略：逐行在 None/Sub/Up/Average/Paeth 中选
# 「绝对值和最小」的一种，和 PNG 的做法一致。
BPP = 3


def paeth(a: int, b: int, c: int) -> int:
    p = a + b - c
    pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
    if pa <= pb and pa <= pc:
        return a
    if pb <= pc:
        return b
    return c


def filter_row(cur: bytes, prev: bytes, ftype: int) -> bytes:
    out = bytearray(len(cur))
    for i, x in enumerate(cur):
        a = cur[i - BPP] if i >= BPP else 0
        b = prev[i]
        c = prev[i - BPP] if i >= BPP else 0
        if ftype == 0:
            v = x
        elif ftype == 1:
            v = x - a
        elif ftype == 2:
            v = x - b
        elif ftype == 3:
            v = x - ((a + b) >> 1)
        else:
            v = x - paeth(a, b, c)
        out[i] = v & 0xFF
    return bytes(out)


def encode(rgb: bytes, width: int, height: int) -> bytes:
    stride = width * BPP
    prev = bytes(stride)
    raw = bytearray()
    for y in range(height):
        cur = rgb[y * stride:(y + 1) * stride]
        best_type, best = None, None
        for ftype in range(5):
            cand = filter_row(cur, prev, ftype)
            score = sum(abs(v if v < 128 else v - 256) for v in cand)
            if best is None or score < best:
                best_type, best = ftype, score
        raw.append(best_type)  # type: ignore[arg-type]
        raw += filter_row(cur, prev, best_type)  # type: ignore[arg-type]
        prev = cur
    return zlib.compress(bytes(raw), 9)


def decode(payload: bytes, width: int, height: int) -> bytes:
    stride = width * BPP
    raw = zlib.decompress(payload)
    prev = bytes(stride)
    out = bytearray()
    pos = 0
    for _ in range(height):
        ftype = raw[pos]
        pos += 1
        line = bytearray(raw[pos:pos + stride])
        pos += stride
        for i in range(stride):
            a = line[i - BPP] if i >= BPP else 0
            b = prev[i]
            c = prev[i - BPP] if i >= BPP else 0
            if ftype == 1:
                line[i] = (line[i] + a) & 0xFF
            elif ftype == 2:
                line[i] = (line[i] + b) & 0xFF
            elif ftype == 3:
                line[i] = (line[i] + ((a + b) >> 1)) & 0xFF
            elif ftype == 4:
                line[i] = (line[i] + paeth(a, b, c)) & 0xFF
        out += line
        prev = bytes(line)
    return bytes(out)


def source_pixels() -> tuple[int, int, bytes]:
    im = Image.open(SRC).convert("RGB")
    return im.size[0], im.size[1], im.tobytes()


def build_module(width: int, height: int, payload: bytes) -> str:
    b64 = base64.b64encode(payload).decode("ascii")
    digest = hashlib.sha256(payload).hexdigest()
    # 单条模板字符串承载整段 base64：避免上万个 `+` 连接在类型检查时爆栈；
    # 换行只是排版，解码端会先剔除所有空白字符。
    chunks = [b64[i:i + 120] for i in range(0, len(b64), 120)]
    body = "`\n" + "\n".join(chunks) + "\n`"
    return f"""/**
 * 打赏收款码的**像素数据**（构建期由 tools/gen_qr_pixels.py 从 assets-src/donation_qr.webp 生成，请勿手改）。
 *
 * 数据格式：deflate 压缩的逐行过滤 RGB 字节流。
 *   每行 = 1 字节过滤类型(0 None / 1 Sub / 2 Up / 3 Average / 4 Paeth) + width*3 字节像素。
 *   base64 以单条模板字符串承载（换行仅为排版，解码端会先剔除全部空白）。
 *   运行时用 DecompressionStream('deflate') 解压、按过滤类型反算，再 putImageData 到 canvas，
 *   全程不经过图片解码器，因此画出来的像素与源图完全一致。
 *
 * 源图尺寸 {width}x{height}，压缩后 {len(payload)} 字节，base64 {len(b64)} 字符，
 * payload sha256 {digest}。
 */
export const QR_PIXEL_WIDTH = {width};
export const QR_PIXEL_HEIGHT = {height};

const QR_PIXEL_DATA =
{body};

/** 压缩后的像素负载（base64）。 */
export function qrPixelPayload(): string {{
  return QR_PIXEL_DATA;
}}
"""


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--check", action="store_true", help="只校验现有模块与源图逐像素一致")
    args = ap.parse_args()

    width, height, rgb = source_pixels()

    if args.check:
        text = OUT.read_text(encoding="utf-8")
        start = text.index("const QR_PIXEL_DATA =")
        start = text.index("`", start) + 1
        end = text.index("`", start)
        b64 = "".join(text[start:end].split())
        got = decode(base64.b64decode(b64), width, height)
        same = got == rgb
        print(json.dumps({
            "module": str(OUT),
            "width": width,
            "height": height,
            "pixel_equal": same,
            "diff_bytes": sum(1 for a, b in zip(got, rgb) if a != b) if not same else 0,
        }, ensure_ascii=False))
        return 0 if same else 1

    payload = encode(rgb, width, height)
    back = decode(payload, width, height)
    if back != rgb:
        print("自检失败：解码结果与源图像素不一致", file=sys.stderr)
        return 1
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(build_module(width, height, payload), encoding="utf-8", newline="\n")
    print(json.dumps({
        "module": str(OUT),
        "width": width,
        "height": height,
        "source_pixels": len(rgb),
        "payload_bytes": len(payload),
        "base64_chars": len(base64.b64encode(payload)),
        "pixel_equal": True,
    }, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
