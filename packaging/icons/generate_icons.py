#!/usr/bin/env python3
"""Generates all Arham Download Manager raster and SVG brand assets
using pure Python stdlib (no Pillow required).

Outputs:
  - assets/adm.ico (16, 32, 48, 256 px PNG-in-ICO)
  - assets/icon-256.png
  - assets/icon.svg
  - assets/logo-light.svg
  - assets/logo-dark.svg
  - browser-extension/icons/icon16.png
  - browser-extension/icons/icon48.png
  - browser-extension/icons/icon128.png
"""

from __future__ import annotations

import math
import struct
import zlib
from pathlib import Path

# Exact measured "A" with negative-space downward download arrow (normalized [0, 1] coords).
# Seven strictly convex polygons with 0.001 internal overlap on cutlines to prevent seams.
GLYPH_POLYGONS: tuple[tuple[tuple[float, float], ...], ...] = (
    # Left-Top (triangle)
    ((0.353, 0.314), (0.445, 0.506), (0.260, 0.506)),
    # Left-Bevel (parallelogram)
    ((0.2605, 0.505), (0.4445, 0.505), (0.419, 0.559), (0.234, 0.559)),
    # Left-Mid (trapezoid)
    ((0.2345, 0.558), (0.333, 0.558), (0.466, 0.736), (0.149, 0.736)),
    # Left-Foot (parallelogram)
    ((0.1495, 0.735), (0.334, 0.735), (0.306, 0.795), (0.120, 0.795)),
    # Right-Top (parallelogram)
    ((0.405, 0.205), (0.595, 0.205), (0.766, 0.559), (0.576, 0.559)),
    # Right-Mid (trapezoid)
    ((0.667, 0.558), (0.7655, 0.558), (0.851, 0.736), (0.534, 0.736)),
    # Right-Foot (parallelogram)
    ((0.666, 0.735), (0.8505, 0.735), (0.880, 0.795), (0.694, 0.795)),
)

# Unified 2-path SVG in 0..100 viewBox space (scaled x100).
SVG_PATH_LEFT = "M 35.3 31.4 L 44.5 50.6 L 41.9 55.9 H 33.3 L 46.6 73.6 H 33.4 L 30.6 79.5 H 12 Z"
SVG_PATH_RIGHT = "M 40.5 20.5 H 59.5 L 88 79.5 H 69.4 L 66.6 73.6 H 53.4 L 66.7 55.9 H 57.6 Z"


def clamp_byte(v: float) -> int:
    return max(0, min(255, int(round(v))))


def point_in_convex_polygon(px: float, py: float, poly: tuple[tuple[float, float], ...]) -> bool:
    """Returns True if (px, py) lies inside or on the boundary of a convex polygon."""
    n = len(poly)
    pos = False
    neg = False
    for i in range(n):
        x1, y1 = poly[i]
        x2, y2 = poly[(i + 1) % n]
        cross = (x2 - x1) * (py - y1) - (y2 - y1) * (px - x1)
        if cross > 0.0:
            pos = True
        elif cross < 0.0:
            neg = True
        if pos and neg:
            return False
    return True


def in_glyph(nx: float, ny: float) -> bool:
    for poly in GLYPH_POLYGONS:
        if point_in_convex_polygon(nx, ny, poly):
            return True
    return False


def rounded_box_sdf(nx: float, ny: float) -> float:
    """Signed distance to rounded squircle spanning [0.04, 0.96] with corner radius 0.20."""
    half_box = 0.26  # 0.46 - 0.20
    corner_r = 0.20
    dx = max(0.0, abs(nx - 0.5) - half_box)
    dy = max(0.0, abs(ny - 0.5) - half_box)
    return math.hypot(dx, dy) - corner_r


def render_icon_rgba(size: int) -> bytes:
    """Renders the crisp off-white squircle badge + jet-black A-arrow mark with 4x4 supersampling."""
    samples = 4
    inv_samples = 1.0 / (samples * samples)
    border_w = max(1.0 / size, 0.010)
    out = bytearray(size * size * 4)

    for y in range(size):
        for x in range(size):
            sum_r = 0.0
            sum_g = 0.0
            sum_b = 0.0
            sum_a = 0.0

            for sy in range(samples):
                ny = (y + (sy + 0.5) / samples) / size
                t = max(0.0, min(1.0, (ny - 0.04) / 0.92))
                # Light off-white vertical gradient: #F8FAFC -> #E9EEF4
                bg_r = 248.0 + (233.0 - 248.0) * t
                bg_g = 250.0 + (238.0 - 250.0) * t
                bg_b = 252.0 + (244.0 - 252.0) * t

                for sx in range(samples):
                    nx = (x + (sx + 0.5) / samples) / size
                    dist = rounded_box_sdf(nx, ny)
                    if dist > 0.0:
                        continue

                    if in_glyph(nx, ny):
                        # Jet-black mark: #0B0D12
                        sr, sg, sb = 11.0, 13.0, 18.0
                    elif dist >= -border_w:
                        # Subtle border: #CBD5E1
                        sr, sg, sb = 203.0, 213.0, 225.0
                    else:
                        sr, sg, sb = bg_r, bg_g, bg_b

                    sum_r += sr
                    sum_g += sg
                    sum_b += sb
                    sum_a += 1.0

            if sum_a <= 0.0:
                continue

            alpha = sum_a * inv_samples
            idx = (y * size + x) * 4
            # Un-premultiply RGB so PNG stores straight alpha.
            out[idx] = clamp_byte(sum_r / sum_a)
            out[idx + 1] = clamp_byte(sum_g / sum_a)
            out[idx + 2] = clamp_byte(sum_b / sum_a)
            out[idx + 3] = clamp_byte(alpha * 255.0)

    return bytes(out)


def encode_png(size: int, rgba: bytes) -> bytes:
    def chunk(tag: bytes, data: bytes) -> bytes:
        return (
            struct.pack(">I", len(data))
            + tag
            + data
            + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
        )

    ihdr = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    raw = bytearray()
    stride = size * 4
    for y in range(size):
        raw.append(0)
        raw.extend(rgba[y * stride : (y + 1) * stride])
    idat = zlib.compress(bytes(raw), level=9)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", idat) + chunk(b"IEND", b"")


def encode_ico(entries: list[tuple[int, bytes]]) -> bytes:
    """Packs PNG-encoded images into a standard Windows Vista+ .ico container."""
    header = struct.pack("<HHH", 0, 1, len(entries))
    offset = 6 + 16 * len(entries)
    dir_entries = bytearray()
    blobs = bytearray()
    for size, png in entries:
        w = 0 if size >= 256 else size
        h = 0 if size >= 256 else size
        dir_entries.extend(struct.pack("<BBBBHHII", w, h, 0, 0, 1, 32, len(png), offset))
        blobs.extend(png)
        offset += len(png)
    return header + bytes(dir_entries) + bytes(blobs)


def icon_svg() -> str:
    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" width="256" height="256" role="img" aria-label="Arham Download Manager">
  <defs>
    <linearGradient id="adm-bg" x1="0%" y1="0%" x2="0%" y2="100%">
      <stop offset="0%" stop-color="#F8FAFC"/>
      <stop offset="100%" stop-color="#E9EEF4"/>
    </linearGradient>
  </defs>
  <rect x="4" y="4" width="92" height="92" rx="20" ry="20" fill="url(#adm-bg)" stroke="#CBD5E1" stroke-width="1.5"/>
  <path d="{SVG_PATH_LEFT}" fill="#0B0D12"/>
  <path d="{SVG_PATH_RIGHT}" fill="#0B0D12"/>
</svg>
"""


def logo_svg(mark_color: str, title_color: str, label: str) -> str:
    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 620 100" width="620" height="100" role="img" aria-label="{label}">
  <g transform="translate(0, 0)">
    <path d="{SVG_PATH_LEFT}" fill="{mark_color}"/>
    <path d="{SVG_PATH_RIGHT}" fill="{mark_color}"/>
  </g>
  <text x="108" y="52" dominant-baseline="central" font-family="'Inter', 'Segoe UI', system-ui, -apple-system, sans-serif" font-size="34" font-weight="700" letter-spacing="-0.6" fill="{title_color}">Arham Download Manager</text>
</svg>
"""


def main() -> None:
    repo_root = Path(__file__).resolve().parents[2]
    assets_dir = repo_root / "assets"
    ext_icons_dir = repo_root / "browser-extension" / "icons"
    assets_dir.mkdir(parents=True, exist_ok=True)
    ext_icons_dir.mkdir(parents=True, exist_ok=True)

    rendered: dict[int, bytes] = {}
    for sz in (16, 32, 48, 128, 256):
        rendered[sz] = encode_png(sz, render_icon_rgba(sz))

    # Windows multi-resolution icon
    ico_entries = [(sz, rendered[sz]) for sz in (16, 32, 48, 256)]
    ico_path = assets_dir / "adm.ico"
    ico_path.write_bytes(encode_ico(ico_entries))
    print(f"Generated {ico_path.relative_to(repo_root)} ({ico_path.stat().st_size} bytes)")

    # 256px PNG icon
    icon256_path = assets_dir / "icon-256.png"
    icon256_path.write_bytes(rendered[256])
    print(f"Generated {icon256_path.relative_to(repo_root)} ({icon256_path.stat().st_size} bytes)")

    # Browser extension icons
    for sz in (16, 48, 128):
        p = ext_icons_dir / f"icon{sz}.png"
        p.write_bytes(rendered[sz])
        print(f"Generated {p.relative_to(repo_root)} ({p.stat().st_size} bytes)")

    # Vector SVGs
    svg_files = {
        assets_dir / "icon.svg": icon_svg(),
        assets_dir / "logo-light.svg": logo_svg(
            mark_color="#0B0D12",
            title_color="#0B0D12",
            label="Arham Download Manager",
        ),
        assets_dir / "logo-dark.svg": logo_svg(
            mark_color="#F8FAFC",
            title_color="#F8FAFC",
            label="Arham Download Manager",
        ),
    }
    for path, content in svg_files.items():
        path.write_text(content, encoding="utf-8")
        print(f"Generated {path.relative_to(repo_root)} ({path.stat().st_size} bytes)")


if __name__ == "__main__":
    main()
