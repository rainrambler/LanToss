"""Regenerate assets/lantoss.ico, assets/lantoss.icns and store icons.

The artwork mirrors the Web favicon in src/web/favicon.svg (dark rounded
gradient tile, crimson outline, two diagonal toss trails and a glowing red
dot), so the executable, taskbar, tray, window, macOS bundle and Store tile
icons stay in sync with the Favicon.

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

# Palette and geometry from src/web/favicon.svg (64x64 design space).
BG_START = (20.0, 20.0, 22.0)  # #141416
BG_END = (8.0, 8.0, 10.0)  # #08080a
CRIMSON = (229.0, 72.0, 77.0)  # #e5484d
CRIMSON_LIGHT = (255.0, 138.0, 142.0)  # #ff8a8e


def _mix(a: tuple[float, ...], b: tuple[float, ...], t: float) -> tuple[float, ...]:
    return tuple(x + (y - x) * t for x, y in zip(a, b))


def _rounded_rect_distance(
    px: float, py: float, cx: float, cy: float, half: float, radius: float
) -> float:
    """Signed distance to a rounded square (negative inside)."""
    qx = abs(px - cx) - (half - radius)
    qy = abs(py - cy) - (half - radius)
    return math.hypot(max(qx, 0.0), max(qy, 0.0)) + min(max(qx, qy), 0.0) - radius


def _segment_distance(
    px: float, py: float, ax: float, ay: float, bx: float, by: float
) -> float:
    """Distance from a point to a line segment (round caps)."""
    vx, vy = bx - ax, by - ay
    t = ((px - ax) * vx + (py - ay) * vy) / (vx * vx + vy * vy)
    t = min(1.0, max(0.0, t))
    return math.hypot(px - (ax + vx * t), py - (ay + vy * t))


def _over(dst: tuple[float, float, float, float], rgb: tuple[float, ...], alpha: float) -> tuple[float, float, float, float]:
    """Source-over compositing with straight (non-premultiplied) colours."""
    sr, sg, sb = rgb
    dr, dg, db, da = dst
    out_a = alpha + da * (1.0 - alpha)
    if out_a <= 0.0:
        return (0.0, 0.0, 0.0, 0.0)
    existing = da * (1.0 - alpha)
    return (
        (sr * alpha + dr * existing) / out_a,
        (sg * alpha + dg * existing) / out_a,
        (sb * alpha + db * existing) / out_a,
        out_a,
    )


def sample(px: float, py: float) -> tuple[float, float, float, float] | None:
    """Straight RGBA of a point in the 64x64 favicon design space, or None."""
    # Rounded tile: rect 64x64 rx=16.
    if _rounded_rect_distance(px, py, 32.0, 32.0, 32.0, 16.0) > 0.0:
        return None

    # Diagonal gradient from top-left #141416 to bottom-right #08080a.
    t = min(1.0, max(0.0, (px + py) / 128.0))
    color = (*_mix(BG_START, BG_END, t), 1.0)

    # Inset outline: rect x/y=0.75, w/h=62.5, rx=15.25, stroke 1, 45% opacity.
    if abs(_rounded_rect_distance(px, py, 32.0, 32.0, 31.25, 15.25)) <= 0.5:
        color = _over(color, CRIMSON, 0.45)

    # Main toss trail: (13,41) -> (39,21), stroke 2.2, round caps, horizontal
    # gradient fading from transparent crimson to opaque #ff8a8e.
    if _segment_distance(px, py, 13.0, 41.0, 39.0, 21.0) <= 1.1:
        t = min(1.0, max(0.0, (px - 13.0) / 26.0))
        color = _over(color, _mix(CRIMSON, CRIMSON_LIGHT, t), t)

    # Secondary trail: (15,49) -> (33,35), stroke 1.5, 55% opacity.
    if _segment_distance(px, py, 15.0, 49.0, 33.0, 35.0) <= 0.75:
        color = _over(color, CRIMSON, 0.55)

    # Red dot at (45,19) r=5 with a 16% halo r=8.5.
    dot = math.hypot(px - 45.0, py - 19.0)
    if dot <= 5.0:
        color = _over(color, CRIMSON, 1.0)
    if dot <= 8.5:
        color = _over(color, CRIMSON, 0.16)

    return color


def render(size: int, padding: float = 0.0) -> bytes:
    # Large frames need fewer samples: their edges are minified anyway and the
    # 1024px slot would otherwise dominate the runtime.
    samples = SUPERSAMPLE if size <= 256 else 2
    step = 1.0 / samples
    offset = padding * size
    scale = 64.0 / (size - 2.0 * offset)
    total = samples * samples
    pixels = bytearray()
    for y in range(size):
        for x in range(size):
            red = green = blue = alpha = 0.0
            for sy in range(samples):
                for sx in range(samples):
                    color = sample(
                        (x + (sx + 0.5) * step - offset) * scale,
                        (y + (sy + 0.5) * step - offset) * scale,
                    )
                    if color is None:
                        continue
                    red += color[0] * color[3]
                    green += color[1] * color[3]
                    blue += color[2] * color[3]
                    alpha += color[3]
            if alpha == 0.0:
                pixels += b"\x00\x00\x00\x00"
            else:
                pixels += bytes(
                    (
                        min(255, max(0, round(red / alpha))),
                        min(255, max(0, round(green / alpha))),
                        min(255, max(0, round(blue / alpha))),
                        min(255, max(0, round(alpha * 255.0 / total))),
                    )
                )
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
