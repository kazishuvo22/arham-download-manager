#!/usr/bin/env python3
"""Generates multi-resolution app icons (assets/adm.ico and assets/icon-256.png)
using pure Python stdlib (no Pillow required).
"""

from __future__ import annotations

import math
import struct
import zlib
from pathlib import Path


def clamp_byte(v: float) -> int:
    return max(0, min(255, int(round(v))))


def render_icon_rgba(size: int) -> bytes:
    """Renders the Arham Download Manager rounded-square gradient badge + white arrow."""
    out = bytearray(size * size * 4)
    center = (size - 1) * 0.5
    half_box = size * 0.3125
    corner_r = size * 0.172

    for y in range(size):
        t = y / max(1, size - 1)
        # Cyan (#0EA5E9) -> Deep Cobalt (#0264C7) gradient
        br = 14.0 + (2.0 - 14.0) * t
        bg = 165.0 + (100.0 - 165.0) * t
        bb = 233.0 + (199.0 - 233.0) * t

        for x in range(size):
            px = (x - center)
            py = (y - center)
            dx = max(0.0, abs(px) - half_box)
            dy = max(0.0, abs(py) - half_box)
            dist = math.hypot(dx, dy) - corner_r

            if dist > 0.75:
                continue

            alpha = 1.0 if dist < -0.5 else max(0.0, min(1.0, 0.75 - dist))

            # Subtle inner top highlight sheen
            sheen = max(0.0, (0.35 - t) / 0.35) * 0.14
            r = br + (255.0 - br) * sheen
            g = bg + (255.0 - bg) * sheen
            b = bb + (255.0 - bb) * sheen

            # Normalized coordinates [0, 1] for crisp vector arrow glyph
            nx = (x + 0.5) / size
            ny = (y + 0.5) / size

            # White downward arrow shaft
            in_shaft = (0.405 <= nx <= 0.595) and (0.185 <= ny <= 0.54)
            # Arrow head triangle
            in_head = False
            if 0.49 <= ny <= 0.715:
                progress = (ny - 0.49) / (0.715 - 0.49)
                half_w = 0.22 * (1.0 - progress)
                if abs(nx - 0.5) <= half_w:
                    in_head = True
            # Bottom tray bar
            in_bar = (0.245 <= nx <= 0.755) and (0.76 <= ny <= 0.845)

            if in_shaft or in_head or in_bar:
                r, g, b = 255.0, 255.0, 255.0

            idx = (y * size + x) * 4
            out[idx] = clamp_byte(r)
            out[idx + 1] = clamp_byte(g)
            out[idx + 2] = clamp_byte(b)
            out[idx + 3] = clamp_byte(alpha * 255.0)

    return bytes(out)


def encode_png(size: int, rgba: bytes) -> bytes:
    def chunk(tag: bytes, data: bytes) -> bytes:
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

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


def main() -> None:
    repo_root = Path(__file__).resolve().parents[2]
    assets_dir = repo_root / "assets"
    assets_dir.mkdir(parents=True, exist_ok=True)

    ico_entries: list[tuple[int, bytes]] = []
    for sz in (16, 32, 48, 256):
        png = encode_png(sz, render_icon_rgba(sz))
        ico_entries.append((sz, png))
        if sz == 256:
            (assets_dir / "icon-256.png").write_bytes(png)

    ico_path = assets_dir / "adm.ico"
    ico_path.write_bytes(encode_ico(ico_entries))
    print(f"Generated {ico_path.relative_to(repo_root)} ({ico_path.stat().st_size} bytes)")
    print(f"Generated assets/icon-256.png ({(assets_dir / 'icon-256.png').stat().st_size} bytes)")


if __name__ == "__main__":
    main()
