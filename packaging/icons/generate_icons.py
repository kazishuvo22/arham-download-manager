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

# Geometric "A" with nested downward chevron (normalized [0, 1] icon coordinates).
# Each polygon is strictly convex with a tiny center overlap at x=0.50 to avoid seams.
GLYPH_POLYGONS: tuple[tuple[tuple[float, float], ...], ...] = (
    # A left leg (convex pentagon)
    ((0.435, 0.200), (0.501, 0.200), (0.501, 0.330), (0.295, 0.800), (0.180, 0.800)),
    # A right leg (convex pentagon)
    ((0.499, 0.200), (0.565, 0.200), (0.820, 0.800), (0.705, 0.800), (0.499, 0.330)),
    # Chevron left wing (convex quad)
    ((0.422, 0.610), (0.501, 0.678), (0.501, 0.800), (0.382, 0.698)),
    # Chevron right wing (convex quad)
    ((0.499, 0.678), (0.578, 0.610), (0.618, 0.698), (0.499, 0.800)),
)

# Unified SVG paths in 0..100 viewBox space (scaled x100).
SVG_PATH_A = "M 43.5 20 H 56.5 L 82 80 H 70.5 L 50 33 L 29.5 80 H 18 Z"
SVG_PATH_CHEVRON = "M 42.2 61 L 50 67.8 L 57.8 61 L 61.8 69.8 L 50 80 L 38.2 69.8 Z"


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
    """Renders the obsidian squircle badge + white A-chevron mark with 4x4 supersampling."""
    samples = 4
    inv_samples = 1.0 / (samples * samples)
    border_w = max(1.0 / size, 0.008)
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
                # Deep obsidian vertical gradient: #181C24 -> #0B0D12
                bg_r = 24.0 + (11.0 - 24.0) * t
                bg_g = 28.0 + (13.0 - 28.0) * t
                bg_b = 36.0 + (18.0 - 36.0) * t

                for sx in range(samples):
                    nx = (x + (sx + 0.5) / samples) / size
                    dist = rounded_box_sdf(nx, ny)
                    if dist > 0.0:
                        continue

                    if in_glyph(nx, ny):
                        sr, sg, sb = 255.0, 255.0, 255.0
                    elif dist >= -border_w:
                        # Subtle inner border highlight: rgba(255, 255, 255, 0.14)
                        a = 0.14
                        sr = bg_r * (1.0 - a) + 255.0 * a
                        sg = bg_g * (1.0 - a) + 255.0 * a
                        sb = bg_b * (1.0 - a) + 255.0 * a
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
      <stop offset="0%" stop-color="#181C24"/>
      <stop offset="100%" stop-color="#0B0D12"/>
    </linearGradient>
  </defs>
  <rect x="4" y="4" width="92" height="92" rx="20" ry="20" fill="url(#adm-bg)" stroke="#FFFFFF" stroke-opacity="0.14" stroke-width="1"/>
  <path d="{SVG_PATH_A}" fill="#FFFFFF"/>
  <path d="{SVG_PATH_CHEVRON}" fill="#FFFFFF"/>
</svg>
"""


def logo_svg(mark_color: str, title_color: str, subtitle_color: str, label: str) -> str:
    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 420 104" width="420" height="104" role="img" aria-label="{label}">
  <g transform="translate(8, 2)">
    <path d="{SVG_PATH_A}" fill="{mark_color}"/>
    <path d="{SVG_PATH_CHEVRON}" fill="{mark_color}"/>
  </g>
  <text x="116" y="57" font-family="'Inter', 'Segoe UI', system-ui, -apple-system, sans-serif" font-size="44" font-weight="700" letter-spacing="-1.2" fill="{title_color}">Arham</text>
  <text x="118" y="81" font-family="'Inter', 'Segoe UI', system-ui, -apple-system, sans-serif" font-size="20" font-weight="400" letter-spacing="0.2" fill="{subtitle_color}">Download Manager</text>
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
            subtitle_color="#0B0D12",
            label="Arham Download Manager",
        ),
        assets_dir / "logo-dark.svg": logo_svg(
            mark_color="#F8FAFC",
            title_color="#F8FAFC",
            subtitle_color="#CBD5E1",
            label="Arham Download Manager",
        ),
    }
    for path, content in svg_files.items():
        path.write_text(content, encoding="utf-8")
        print(f"Generated {path.relative_to(repo_root)} ({path.stat().st_size} bytes)")


if __name__ == "__main__":
    main()
