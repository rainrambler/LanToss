"""Regenerate assets/lantoss.ico.

The artwork mirrors the in-window icon in src/native.rs (dark rounded tile,
crimson ring and dot), so the executable, taskbar and window icon stay in sync.

Usage: python scripts/make-icon.py
"""

from __future__ import annotations

import math
import struct
import zlib
from pathlib import Path

SUPERSAMPLE = 4
SIZES = (16, 24, 32, 48, 64, 128, 256)
OUTPUT = Path(__file__).resolve().parent.parent / "assets" / "lantoss.ico"


def sample(px: float, py: float) -> tuple[int, int, int] | None:
    """Colour of a point given in the 64x64 design space, or None outside."""
    corner_x = min(max(px, 14.0), 50.0)
    corner_y = min(max(py, 14.0), 50.0)
    outside_corner = (px < 14.0 or px > 50.0) and (py < 14.0 or py > 50.0)
    if outside_corner and math.hypot(px - corner_x, py - corner_y) > 14.0:
        return None
    if math.hypot(px - 45.0, py - 19.0) < 4.5:
        return (229, 72, 77)
    if abs(math.hypot(px - 32.0, py - 32.0) - 15.0) < 2.2:
        return (200, 55, 60)
    return (10, 10, 12)


def render(size: int) -> bytes:
    scale = 64.0 / size
    step = 1.0 / SUPERSAMPLE
    pixels = bytearray()
    for y in range(size):
        for x in range(size):
            hits = 0
            red = green = blue = 0
            for sy in range(SUPERSAMPLE):
                for sx in range(SUPERSAMPLE):
                    color = sample((x + (sx + 0.5) * step) * scale, (y + (sy + 0.5) * step) * scale)
                    if color is None:
                        continue
                    hits += 1
                    red += color[0]
                    green += color[1]
                    blue += color[2]
            if hits == 0:
                pixels += b"\x00\x00\x00\x00"
            else:
                pixels += bytes((red // hits, green // hits, blue // hits, hits * 255 // (SUPERSAMPLE**2)))
    return bytes(pixels)


def bmp_entry(size: int, rgba: bytes) -> bytes:
    mask_stride = ((size + 31) // 32) * 4
    header = struct.pack(
        "<IiiHHIIiiII", 40, size, size * 2, 1, 32, 0, size * size * 4 + mask_stride * size, 0, 0, 0, 0
    )
    rows = []
    for y in range(size - 1, -1, -1):
        row = bytearray()
        for x in range(size):
            offset = (y * size + x) * 4
            red, green, blue, alpha = rgba[offset : offset + 4]
            row += bytes((blue, green, red, alpha))
        rows.append(bytes(row))
    return header + b"".join(rows) + bytes(mask_stride * size)


def png_entry(size: int, rgba: bytes) -> bytes:
    def chunk(kind: bytes, payload: bytes) -> bytes:
        return (
            struct.pack(">I", len(payload))
            + kind
            + payload
            + struct.pack(">I", zlib.crc32(kind + payload) & 0xFFFFFFFF)
        )

    stride = size * 4
    raw = b"".join(b"\x00" + rgba[y * stride : (y + 1) * stride] for y in range(size))
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )


def build() -> bytes:
    images = []
    for size in SIZES:
        rgba = render(size)
        # 256px frames are PNG compressed; smaller frames stay as plain bitmaps
        # so every Windows icon view can decode them without PNG support.
        images.append((size, png_entry(size, rgba) if size >= 256 else bmp_entry(size, rgba)))

    offset = 6 + 16 * len(images)
    directory = bytearray(struct.pack("<HHH", 0, 1, len(images)))
    for size, payload in images:
        directory += struct.pack(
            "<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(payload), offset
        )
        offset += len(payload)
    return bytes(directory) + b"".join(payload for _, payload in images)


if __name__ == "__main__":
    data = build()
    OUTPUT.parent.mkdir(parents=True, exist_ok=True)
    OUTPUT.write_bytes(data)
    print(f"wrote {OUTPUT} ({len(data)} bytes)")
