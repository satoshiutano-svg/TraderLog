#!/usr/bin/env python3
"""Generate the TraderLog brand icon.

Outputs (all derived from the same geometry):
  assets/icons/traderlog-{16,24,32,48,64,128,256,512,1024}.png  raster icons
  assets/icons/traderlog-128.rgba                               raw RGBA for the window icon
  assets/icons/traderlog.svg                                    scalable icon

Geometry is authored on a 1024x1024 grid and rendered at 2x supersampling
with Pillow + numpy, then downsampled with Lanczos.
"""
from __future__ import annotations

import argparse
import io
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

ROOT = Path(__file__).resolve().parent.parent
OUT_DIR = ROOT / "assets" / "icons"

# ---------- geometry (1024 grid) ----------
BASE = 1024
SS = 2
N = BASE * SS

TILE = (32, 32, 992, 992)
TILE_R = 224

# "T" monogram: horizontal bar + vertical stem, rounded corners.
BAR = (256, 192, 768, 310)
BAR_R = 38
STEM = (454, 192, 570, 588)
STEM_R = 38

# Rising equity line with a marker dot on the last point.
LINE = [(200, 804), (334, 738), (446, 780), (592, 700), (702, 732), (832, 656)]
LINE_W = 46
DOT = (832, 656, 46)

# ---------- colours ----------
BG_STOPS = [(0.0, (112, 190, 255)), (0.5, (45, 124, 246)), (1.0, (20, 76, 196))]
T_TOP = (255, 255, 255)
T_BOTTOM = (228, 241, 255)
LINE_LEFT = (207, 251, 224)
LINE_RIGHT = (111, 230, 162)
SHADOW = (6, 30, 84)

SIZES = [16, 24, 32, 48, 64, 128, 256, 512, 1024]


def _hex(rgb: tuple[int, int, int]) -> str:
    return "#%02x%02x%02x" % rgb


def _s(v: float) -> int:
    return int(round(v * SS))


def _scale_points(points: list[tuple[float, float]]) -> list[tuple[int, int]]:
    return [(_s(x), _s(y)) for x, y in points]


def background() -> Image.Image:
    """Diagonal 3-stop blue gradient + soft top-left glow (RGB float -> RGBA)."""
    y, x = np.mgrid[0:N, 0:N].astype(np.float32) / (N - 1)
    t = np.clip((x + y) * 0.5, 0.0, 1.0)

    # Exact piecewise interpolation (3 stops).
    t0, c0 = BG_STOPS[0]
    t1, c1 = BG_STOPS[1]
    t2, c2 = BG_STOPS[2]
    c0a, c1a, c2a = (np.array(c, dtype=np.float32) for c in (c0, c1, c2))
    lo = np.clip(t / (t1 - t0), 0.0, 1.0)[..., None]
    hi = np.clip((t - t1) / (t2 - t1), 0.0, 1.0)[..., None]
    rgb = np.where((t <= t1)[..., None], c0a + (c1a - c0a) * lo, c1a + (c2a - c1a) * hi)

    # Soft radial glow behind the monogram, top-left.
    gx, gy = 0.32, 0.21
    d = np.sqrt((x - gx) ** 2 + (y - gy) ** 2)
    glow = np.clip(1.0 - d / 0.62, 0.0, 1.0) ** 2.0
    ga = (glow * 0.20)[..., None]
    rgb = rgb * (1.0 - ga) + 255.0 * ga

    # Gentle darkening toward the bottom-right corner for depth.
    v = np.clip((x + y - 1.0), 0.0, 1.0)[..., None]
    rgb = rgb * (1.0 - 0.10 * v)

    rgba = np.empty((N, N, 4), dtype=np.uint8)
    rgba[..., :3] = np.clip(rgb + 0.5, 0, 255).astype(np.uint8)
    rgba[..., 3] = 255
    return Image.fromarray(rgba, "RGBA")


def rounded_mask(box: tuple[int, int, int, int], radius: float) -> Image.Image:
    mask = Image.new("L", (N, N), 0)
    x0, y0, x1, y1 = box
    ImageDraw.Draw(mask).rounded_rectangle(
        [_s(x0), _s(y0), _s(x1), _s(y1)], radius=_s(radius), fill=255
    )
    return mask


def t_mask() -> Image.Image:
    mask = Image.new("L", (N, N), 0)
    d = ImageDraw.Draw(mask)
    d.rounded_rectangle([_s(v) for v in STEM], radius=_s(STEM_R), fill=255)
    d.rounded_rectangle([_s(v) for v in BAR], radius=_s(BAR_R), fill=255)
    return mask


def line_mask(include_dot: bool = True) -> Image.Image:
    mask = Image.new("L", (N, N), 0)
    d = ImageDraw.Draw(mask)
    pts = _scale_points(LINE)
    w = _s(LINE_W)
    d.line(pts, fill=255, width=w, joint="curve")
    r = w // 2
    for px, py in pts:
        d.ellipse([px - r, py - r, px + r, py + r], fill=255)
    if include_dot:
        cx, cy, cr = DOT
        d.ellipse([_s(cx - cr), _s(cy - cr), _s(cx + cr), _s(cy + cr)], fill=255)
    return mask


def shifted(mask: Image.Image, dx: float, dy: float) -> Image.Image:
    out = Image.new("L", (N, N), 0)
    out.paste(mask, (_s(dx), _s(dy)))
    return out


def shadow_layer(mask: Image.Image, dx: float, dy: float, blur: float, strength: float) -> Image.Image:
    sh = shifted(mask, dx, dy).filter(ImageFilter.GaussianBlur(_s(blur)))
    alpha = sh.point(lambda v: int(round(v * strength)))
    layer = Image.new("RGBA", (N, N), SHADOW + (255,))
    layer.putalpha(alpha)
    return layer


def vertical_gradient(top: tuple[int, int, int], bottom: tuple[int, int, int], y0: float, y1: float) -> Image.Image:
    ys = np.arange(N, dtype=np.float32)
    t = np.clip((ys - _s(y0)) / max(1.0, _s(y1) - _s(y0)), 0.0, 1.0)[:, None]
    top_a = np.array(top, dtype=np.float32)
    bot_a = np.array(bottom, dtype=np.float32)
    col = top_a + (bot_a - top_a) * t
    arr = np.repeat(col[:, None, :], N, axis=1)
    rgba = np.empty((N, N, 4), dtype=np.uint8)
    rgba[..., :3] = np.clip(arr + 0.5, 0, 255).astype(np.uint8)
    rgba[..., 3] = 255
    return Image.fromarray(rgba, "RGBA")


def horizontal_gradient(left: tuple[int, int, int], right: tuple[int, int, int], x0: float, x1: float) -> Image.Image:
    xs = np.arange(N, dtype=np.float32)
    t = np.clip((xs - _s(x0)) / max(1.0, _s(x1) - _s(x0)), 0.0, 1.0)[:, None]
    l_a = np.array(left, dtype=np.float32)
    r_a = np.array(right, dtype=np.float32)
    row = l_a + (r_a - l_a) * t
    arr = np.repeat(row[None, :, :], N, axis=0)
    rgba = np.empty((N, N, 4), dtype=np.uint8)
    rgba[..., :3] = np.clip(arr + 0.5, 0, 255).astype(np.uint8)
    rgba[..., 3] = 255
    return Image.fromarray(rgba, "RGBA")


def masked(gradient: Image.Image, mask: Image.Image, strength: float = 1.0) -> Image.Image:
    out = gradient.copy()
    a = mask if strength == 1.0 else mask.point(lambda v: int(round(v * strength)))
    out.putalpha(a)
    return out


def render_master() -> Image.Image:
    canvas = background()
    tile_mask = rounded_mask(TILE, TILE_R)

    tm = t_mask()
    lm = line_mask(include_dot=False)
    dm = rounded_mask((DOT[0] - DOT[2], DOT[1] - DOT[2], DOT[0] + DOT[2], DOT[1] + DOT[2]), DOT[2])

    # Soft layered shadows (one for the T, one for the line + endpoint dot).
    canvas = Image.alpha_composite(canvas, shadow_layer(tm, 0, 16, 22, 0.42))
    line_and_dot = Image.new("L", (N, N), 0)
    line_and_dot.paste(lm, (0, 0))
    line_and_dot.paste(dm, (0, 0), dm)
    canvas = Image.alpha_composite(canvas, shadow_layer(line_and_dot, 0, 10, 16, 0.34))

    # Monogram.
    t_fill = vertical_gradient(T_TOP, T_BOTTOM, BAR[1], STEM[3])
    canvas = Image.alpha_composite(canvas, masked(t_fill, tm))

    # Equity line.
    l_fill = horizontal_gradient(LINE_LEFT, LINE_RIGHT, LINE[0][0], LINE[-1][0])
    canvas = Image.alpha_composite(canvas, masked(l_fill, lm))

    # Endpoint marker: crisp white dot with a subtle ice gradient.
    d_fill = vertical_gradient((255, 255, 255), (232, 244, 255), DOT[1] - DOT[2], DOT[1] + DOT[2])
    canvas = Image.alpha_composite(canvas, masked(d_fill, dm))

    # Inner rim highlight around the tile edge.
    rim = Image.new("RGBA", (N, N), (0, 0, 0, 0))
    inset = 2.0
    rd = ImageDraw.Draw(rim)
    x0, y0, x1, y1 = TILE
    rd.rounded_rectangle(
        [_s(x0 + inset), _s(y0 + inset), _s(x1 - inset), _s(y1 - inset)],
        radius=_s(TILE_R - inset),
        outline=(255, 255, 255, 46),
        width=_s(3),
    )
    canvas = Image.alpha_composite(canvas, rim)

    # Clip everything to the rounded tile.
    a = np.array(canvas.getchannel("A"), dtype=np.uint16)
    m = np.array(tile_mask, dtype=np.uint16)
    canvas.putalpha(Image.fromarray(((a * m + 127) // 255).astype(np.uint8), "L"))
    return canvas


def downscale(img: Image.Image, size: int) -> Image.Image:
    cur = img
    while cur.width // 2 >= size:
        cur = cur.resize((cur.width // 2, cur.height // 2), Image.LANCZOS)
    if cur.width != size:
        cur = cur.resize((size, size), Image.LANCZOS)
    return cur


def svg() -> str:
    bx0, by0, bx1, by1 = BAR
    sx0, sy0, sx1, sy1 = STEM
    br, sr = BAR_R, STEM_R
    pts = " ".join(f"{x},{y}" for x, y in LINE)
    dcx, dcy, dr = DOT
    bg_stops = "".join(
        f'\n      <stop offset="{off}" stop-color="{_hex(col)}"/>' for off, col in BG_STOPS
    )
    return f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="1024" height="1024">
  <title>TraderLog</title>
  <defs>
    <linearGradient id="bg" x1="0" y1="0" x2="1" y2="1">{bg_stops}
    </linearGradient>
    <radialGradient id="glow" cx="0.32" cy="0.21" r="0.62">
      <stop offset="0" stop-color="#ffffff" stop-opacity="0.20"/>
      <stop offset="1" stop-color="#ffffff" stop-opacity="0"/>
    </radialGradient>
    <linearGradient id="tfill" x1="0" y1="{by0}" x2="0" y2="{sy1}" gradientUnits="userSpaceOnUse">
      <stop offset="0" stop-color="{_hex(T_TOP)}"/>
      <stop offset="1" stop-color="{_hex(T_BOTTOM)}"/>
    </linearGradient>
    <linearGradient id="lfill" x1="{LINE[0][0]}" y1="0" x2="{LINE[-1][0]}" y2="0" gradientUnits="userSpaceOnUse">
      <stop offset="0" stop-color="{_hex(LINE_LEFT)}"/>
      <stop offset="1" stop-color="{_hex(LINE_RIGHT)}"/>
    </linearGradient>
    <linearGradient id="dfill" x1="0" y1="{dcy - dr}" x2="0" y2="{dcy + dr}" gradientUnits="userSpaceOnUse">
      <stop offset="0" stop-color="#ffffff"/>
      <stop offset="1" stop-color="#e8f4ff"/>
    </linearGradient>
    <clipPath id="tile">
      <rect x="{TILE[0]}" y="{TILE[1]}" width="{TILE[2] - TILE[0]}" height="{TILE[3] - TILE[1]}" rx="{TILE_R}"/>
    </clipPath>
    <filter id="soft" x="-20%" y="-20%" width="140%" height="140%">
      <feGaussianBlur in="SourceAlpha" stdDeviation="18" result="blur"/>
      <feOffset in="blur" dx="0" dy="14" result="offset"/>
      <feColorMatrix in="offset" type="matrix"
        values="0 0 0 0 0.024  0 0 0 0 0.118  0 0 0 0 0.329  0 0 0 0.40 0" result="shadow"/>
      <feMerge>
        <feMergeNode in="shadow"/>
        <feMergeNode in="SourceGraphic"/>
      </feMerge>
    </filter>
    <filter id="softSmall" x="-20%" y="-20%" width="140%" height="140%">
      <feGaussianBlur in="SourceAlpha" stdDeviation="11" result="blur"/>
      <feOffset in="blur" dx="0" dy="9" result="offset"/>
      <feColorMatrix in="offset" type="matrix"
        values="0 0 0 0 0.024  0 0 0 0 0.118  0 0 0 0 0.329  0 0 0 0.34 0" result="shadow"/>
      <feMerge>
        <feMergeNode in="shadow"/>
        <feMergeNode in="SourceGraphic"/>
      </feMerge>
    </filter>
  </defs>
  <g clip-path="url(#tile)">
    <rect x="{TILE[0]}" y="{TILE[1]}" width="{TILE[2] - TILE[0]}" height="{TILE[3] - TILE[1]}" fill="url(#bg)"/>
    <rect x="{TILE[0]}" y="{TILE[1]}" width="{TILE[2] - TILE[0]}" height="{TILE[3] - TILE[1]}" fill="url(#glow)"/>
    <path filter="url(#soft)" fill="url(#tfill)" d="
      M {bx0 + br},{by0}
      H {bx1 - br} A {br},{br} 0 0 1 {bx1},{by0 + br}
      V {by1 - br} A {br},{br} 0 0 1 {bx1 - br},{by1}
      H {sx1} V {sy1 - sr} A {sr},{sr} 0 0 1 {sx1 - sr},{sy1}
      H {sx0 + sr} A {sr},{sr} 0 0 1 {sx0},{sy1 - sr}
      V {by1} H {bx0 + br} A {br},{br} 0 0 1 {bx0},{by1 - br}
      V {by0 + br} A {br},{br} 0 0 1 {bx0 + br},{by0} Z"/>
    <g filter="url(#softSmall)">
      <polyline points="{pts}" fill="none" stroke="url(#lfill)" stroke-width="{LINE_W}"
        stroke-linecap="round" stroke-linejoin="round"/>
      <circle cx="{dcx}" cy="{dcy}" r="{dr}" fill="url(#dfill)"/>
    </g>
    <rect x="{TILE[0] + 2}" y="{TILE[1] + 2}" width="{TILE[2] - TILE[0] - 4}"
      height="{TILE[3] - TILE[1] - 4}" rx="{TILE_R - 2}" fill="none"
      stroke="#ffffff" stroke-opacity="0.18" stroke-width="3"/>
  </g>
</svg>
'''


def png_bytes(img: Image.Image) -> bytes:
    buf = io.BytesIO()
    img.save(buf, "PNG", optimize=True)
    return buf.getvalue()


def write_if_changed(path: Path, data: bytes) -> None:
    if path.exists() and path.read_bytes() == data:
        return
    path.write_bytes(data)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=OUT_DIR, help="output directory")
    args = parser.parse_args()
    out: Path = args.out
    out.mkdir(parents=True, exist_ok=True)

    master = render_master()
    for size in SIZES:
        img = downscale(master, size)
        write_if_changed(out / f"traderlog-{size}.png", png_bytes(img))

    # Raw RGBA (straight/unmultiplied alpha) for the app's window + sidebar icons.
    # Written only when the bytes change so `cargo` does not rebuild for nothing.
    for size in (64, 128):
        icon = downscale(master, size).convert("RGBA")
        write_if_changed(out / f"traderlog-{size}.rgba", icon.tobytes())

    write_if_changed(out / "traderlog.svg", svg().encode("utf-8"))

    for size in SIZES:
        p = out / f"traderlog-{size}.png"
        print(f"icon  {size:>4}x{size:<4} {p.relative_to(ROOT)}  {p.stat().st_size / 1024:.1f} KB")
    print(f"icon  rgba     { (out / 'traderlog-128.rgba').relative_to(ROOT) }")
    print(f"icon  svg      { (out / 'traderlog.svg').relative_to(ROOT) }")


if __name__ == "__main__":
    main()
