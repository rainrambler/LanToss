"""Regenerate assets/lantoss.ico, assets/lantoss.icns and store icons.

The artwork mirrors the in-window icon in src/native.rs (dark rounded tile,
crimson ring and dot), so the executable, taskbar, window and macOS app icons
stay in sync. Opaque 1024px PNGs are also written for the iOS asset catalog and
the App Store Connect listing.

Usage: python scripts/make-icon.py
"""

from __future__ import annotations

import math
import shutil
import struct
import subprocess
import tempfile
import zlib
from pathlib import Path

SUPERSAMPLE = 4
SIZES = (16, 24, 32, 48, 64, 128, 256)
ASSETS = Path(__file__).resolve().parent.parent / "assets"
OUTPUT = ASSETS / "lantoss.ico"
ICNS_OUTPUT = ASSETS / "lantoss.icns"
IOS_APPICON_DIR = (
    Path(__file__).resolve().parent.parent
    / "ios/LanToss/Assets.xcassets/AppIcon.appiconset"
)
APPSTORE_ICON_DIR = Path(__file__).resolve().parent.parent / "packaging/app-store"

# macOS icons sit on a grid where the artwork covers ~82% of the canvas, so the
# bundle icon keeps the same optical size as the system and other app icons.
ICNS_PADDING = 0.09
# Finder asks for every slot; duplicates reuse the same bitmap.
ICNS_SLOTS = {
    "icon_16x16.png": 16,
    "icon_16x16@2x.png": 32,
    "icon_32x32.png": 32,
    "icon_32x32@2x.png": 64,
    "icon_128x128.png": 128,
    "icon_128x128@2x.png": 256,
    "icon_256x256.png": 256,
    "icon_256x256@2x.png": 512,
    "icon_512x512.png": 512,
    "icon_512x512@2x.png": 1024,
}
# Slots macOS reads as PNG. The 16/32px slots (icp4-icp6, ic04, ic05) only take
# raw ARGB, so a fallback .icns without iconutil leaves them to downscaling.
ICNS_PNG_TYPES = (
    (b"ic07", 128),
    (b"ic08", 256),
    (b"ic09", 512),
    (b"ic10", 1024),
    (b"ic11", 32),
    (b"ic12", 64),
    (b"ic13", 256),
    (b"ic14", 512),
)


def sample(px: float, py: float) -> tuple[int, int, int] | None:
    """Colour of a point given in the 64x64 design space, or None outside."""
    if not (0.0 <= px <= 64.0 and 0.0 <= py <= 64.0):
        return None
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


def render(size: int, padding: float = 0.0) -> bytes:
    # Large frames need fewer samples: their edges are minified anyway and the
    # 1024px slot would otherwise dominate the runtime.
    samples = SUPERSAMPLE if size <= 256 else 2
    step = 1.0 / samples
    offset = padding * size
    scale = 64.0 / (size - 2.0 * offset)
    pixels = bytearray()
    for y in range(size):
        for x in range(size):
            hits = 0
            red = green = blue = 0
            for sy in range(samples):
                for sx in range(samples):
                    color = sample(
                        (x + (sx + 0.5) * step - offset) * scale,
                        (y + (sy + 0.5) * step - offset) * scale,
                    )
                    if color is None:
                        continue
                    hits += 1
                    red += color[0]
                    green += color[1]
                    blue += color[2]
            if hits == 0:
                pixels += b"\x00\x00\x00\x00"
            else:
                pixels += bytes((red // hits, green // hits, blue // hits, hits * 255 // (samples**2)))
    return bytes(pixels)


def render_opaque(size: int) -> bytes:
    """Opaque RGB square icon: App Store rejects icons with an alpha channel."""
    samples = 2 if size > 256 else SUPERSAMPLE
    step = 1.0 / samples
    scale = 64.0 / size
    corner = (10, 10, 12)
    pixels = bytearray()
    for y in range(size):
        for x in range(size):
            red = green = blue = 0
            for sy in range(samples):
                for sx in range(samples):
                    color = sample(
                        (x + (sx + 0.5) * step) * scale,
                        (y + (sy + 0.5) * step) * scale,
                    )
                    if color is None:
                        color = corner
                    red += color[0]
                    green += color[1]
                    blue += color[2]
            total = samples * samples
            pixels += bytes((red // total, green // total, blue // total))
    return bytes(pixels)


def write_ios_icons() -> bytes:
    """Write the single 1024px iOS app icon used by the Xcode asset catalog."""
    IOS_APPICON_DIR.mkdir(parents=True, exist_ok=True)
    payload = png_rgb_entry(1024, render_opaque(1024))
    (IOS_APPICON_DIR / "icon-1024.png").write_bytes(payload)
    (IOS_APPICON_DIR / "Contents.json").write_text(
        """{
  "images" : [
    {
      "filename" : "icon-1024.png",
      "idiom" : "universal",
      "platform" : "ios",
      "size" : "1024x1024"
    }
  ],
  "info" : {
    "author" : "xcode",
    "version" : 1
  }
}
""",
        encoding="utf-8",
    )
    return payload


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


def png_rgb_entry(size: int, rgb: bytes) -> bytes:
    """PNG with color type 2 (RGB) and no alpha channel."""
    def chunk(kind: bytes, payload: bytes) -> bytes:
        return (
            struct.pack(">I", len(payload))
            + kind
            + payload
            + struct.pack(">I", zlib.crc32(kind + payload) & 0xFFFFFFFF)
        )

    stride = size * 3
    raw = b"".join(b"\x00" + rgb[y * stride : (y + 1) * stride] for y in range(size))
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 2, 0, 0, 0))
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


def build_icns() -> bytes:
    """PNG-only .icns, used when iconutil is unavailable (non-macOS hosts)."""
    bitmaps: dict[int, bytes] = {}
    body = bytearray()
    for kind, size in ICNS_PNG_TYPES:
        if size not in bitmaps:
            bitmaps[size] = png_entry(size, render(size, ICNS_PADDING))
        payload = bitmaps[size]
        body += kind + struct.pack(">I", len(payload) + 8) + payload
    return b"icns" + struct.pack(">I", len(body) + 8) + bytes(body)


def write_icns() -> bool:
    """Write ICNS_OUTPUT from an iconset; returns True when iconutil ran."""
    bitmaps = {
        size: png_entry(size, render(size, ICNS_PADDING))
        for size in sorted(set(ICNS_SLOTS.values()))
    }
    iconutil = shutil.which("iconutil")
    if iconutil:
        with tempfile.TemporaryDirectory(suffix=".iconset") as iconset:
            for name, size in ICNS_SLOTS.items():
                (Path(iconset) / name).write_bytes(bitmaps[size])
            subprocess.run(
                [iconutil, "-c", "icns", "-o", str(ICNS_OUTPUT), iconset],
                check=True,
            )
        return True

    ICNS_OUTPUT.write_bytes(build_icns())
    return False


if __name__ == "__main__":
    data = build()
    OUTPUT.parent.mkdir(parents=True, exist_ok=True)
    OUTPUT.write_bytes(data)
    print(f"wrote {OUTPUT} ({len(data)} bytes)")

    if write_icns():
        print(f"wrote {ICNS_OUTPUT} ({ICNS_OUTPUT.stat().st_size} bytes)")
    else:
        print(
            f"wrote {ICNS_OUTPUT} ({ICNS_OUTPUT.stat().st_size} bytes, "
            "without iconutil; regenerate on macOS for the full icon set)"
        )

    icon_payload = write_ios_icons()
    print(f"wrote {IOS_APPICON_DIR / 'icon-1024.png'} ({len(icon_payload)} bytes)")

    APPSTORE_ICON_DIR.mkdir(parents=True, exist_ok=True)
    appstore_icon = APPSTORE_ICON_DIR / "AppIcon-1024.png"
    appstore_icon.write_bytes(icon_payload)
    print(f"wrote {appstore_icon} ({len(appstore_icon.read_bytes())} bytes)")
