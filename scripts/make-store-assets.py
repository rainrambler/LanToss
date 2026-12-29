"""Generate Microsoft Store / MSIX PNG assets from the LanToss icon design.

The source artwork lives in scripts/make-icon.py so the executable icon, macOS
.icns and Microsoft Store tiles all stay in sync.

Usage:
    python scripts/make-store-assets.py
"""

from __future__ import annotations

import importlib.util
import os
from io import BytesIO
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = Path(__file__).resolve().parent.parent
ASSETS_DIR = ROOT / "packaging" / "windows-store" / "Assets"
LISTING_DIR = ROOT / "packaging" / "windows-store" / "Listing"
TILE_PADDING = 0.08


def load_icon_module():
    path = ROOT / "scripts" / "make-icon.py"
    spec = importlib.util.spec_from_file_location("lantoss_icon", path)
    module = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    spec.loader.exec_module(module)
    return module


def square_png(icon, size: int, padding: float = TILE_PADDING) -> bytes:
    return icon.png_entry(size, icon.render(size, padding))


def centered_png(icon, width: int, height: int, icon_size: int, padding: float = TILE_PADDING) -> bytes:
    canvas = Image.new("RGBA", (width, height), (0, 0, 0, 0))
    tile = Image.frombytes("RGBA", (icon_size, icon_size), icon.render(icon_size, padding))
    canvas.alpha_composite(tile, ((width - icon_size) // 2, (height - icon_size) // 2))
    out = BytesIO()
    canvas.save(out, format="PNG", optimize=True)
    return out.getvalue()


def load_font(names: tuple[str, ...], size: int) -> ImageFont.FreeTypeFont:
    fonts_dir = Path(os.environ.get("WINDIR", r"C:\Windows")) / "Fonts"
    for name in names:
        path = fonts_dir / name
        if path.exists():
            return ImageFont.truetype(str(path), size)
    try:
        return ImageFont.load_default(size=size)
    except TypeError:
        return ImageFont.load_default()


def splash_png(icon) -> bytes:
    """620x300 Store splash: LanToss tile -> encrypted LAN transfer diagram.

    Drawn at 3x and downsampled for crisp edges. The composition matches the
    app's dark/crimson visual language and shows two LAN peers exchanging files
    through a post-quantum encrypted link.
    """
    scale = 3
    width, height = 620 * scale, 300 * scale

    def px(value: float) -> int:
        return int(round(value * scale))

    def box(x0: float, y0: float, x1: float, y1: float) -> tuple[int, int, int, int]:
        return (px(x0), px(y0), px(x1), px(y1))

    canvas = Image.new("RGBA", (width, height), (10, 10, 12, 255))

    # Subtle dot grid.
    grid = Image.new("RGBA", (width, height), (0, 0, 0, 0))
    gdraw = ImageDraw.Draw(grid)
    for gx in range(18, 620, 34):
        for gy in range(18, 300, 34):
            r = px(1.1)
            gdraw.ellipse((px(gx) - r, px(gy) - r, px(gx) + r, px(gy) + r), fill=(255, 255, 255, 12))
    canvas.alpha_composite(grid)

    # Soft crimson glows behind the tile and the transfer diagram.
    glow = Image.new("RGBA", (width, height), (0, 0, 0, 0))
    gl = ImageDraw.Draw(glow)
    gl.ellipse(box(20, 52, 232, 264), fill=(229, 72, 77, 64))
    gl.ellipse(box(278, 118, 600, 270), fill=(229, 72, 77, 36))
    glow = glow.filter(ImageFilter.GaussianBlur(radius=px(42)))
    canvas.alpha_composite(glow)

    draw = ImageDraw.Draw(canvas)

    # Left: app tile on a slightly raised rounded card with a faint border.
    draw.rounded_rectangle(box(28, 56, 214, 242), radius=px(46), fill=(18, 18, 22, 255), outline=(255, 255, 255, 22), width=px(1.5))
    tile_size = px(170)
    tile = Image.frombytes("RGBA", (tile_size, tile_size), icon.render(tile_size, 0.02))
    canvas.alpha_composite(tile, (px(36), px(64)))
    draw = ImageDraw.Draw(canvas)

    # Right: wordmark + localized-free tagline.
    title_font = load_font(("seguisb.ttf", "segoeuib.ttf"), px(50))
    tagline_font = load_font(("segoeui.ttf",), px(19))
    title = "LanToss"
    tagline = "Private, post-quantum LAN file transfer"
    draw.text((px(240), px(30) - title_font.getbbox(title)[1]), title, font=title_font, fill=(244, 244, 245, 255))
    draw.text((px(240), px(102) - tagline_font.getbbox(tagline)[1]), tagline, font=tagline_font, fill=(161, 161, 170, 255))

    line_color = (113, 113, 122, 255)
    accent = (229, 72, 77, 255)
    surface = (18, 18, 23, 255)
    screen = (13, 13, 17, 255)

    # Laptop (sender) on the left of the diagram.
    draw.rounded_rectangle(box(258, 160, 342, 220), radius=px(8), fill=surface, outline=line_color, width=px(2.6))
    draw.rounded_rectangle(box(264, 166, 336, 214), radius=px(4), fill=screen)
    # Miniature favicon motif: two diagonal toss trails and a red dot.
    draw.line([(px(284), px(201)), (px(302), px(185))], fill=accent, width=px(3))
    for cap_x, cap_y in ((284, 201), (302, 185)):
        draw.ellipse(box(cap_x - 1.5, cap_y - 1.5, cap_x + 1.5, cap_y + 1.5), fill=accent)
    draw.line([(px(287), px(207)), (px(298), px(198))], fill=(132, 45, 50, 255), width=px(2))
    dot_r = 3.4
    draw.ellipse(box(310 - dot_r, 178 - dot_r, 310 + dot_r, 178 + dot_r), fill=accent)
    draw.rounded_rectangle(box(246, 222, 354, 231), radius=px(4), fill=(63, 63, 70, 255))
    draw.line(box(288, 225, 312, 225), fill=(82, 82, 91, 255), width=px(1.6))

    # Phone (receiver) on the right.
    draw.rounded_rectangle(box(536, 152, 588, 242), radius=px(12), fill=surface, outline=line_color, width=px(2.6))
    draw.rounded_rectangle(box(542, 161, 582, 233), radius=px(6), fill=screen)
    draw.line(box(555, 156.5, 569, 156.5), fill=line_color, width=px(2))
    draw.line(box(556, 237.5, 568, 237.5), fill=line_color, width=px(2))
    draw.line([(px(562), px(181)), (px(562), px(201))], fill=accent, width=px(3))
    draw.line([(px(554), px(193)), (px(562), px(202)), (px(570), px(193))], fill=accent, width=px(3), joint="curve")

    # Dotted transfer path with arrowhead.
    x = 360.0
    while x < 518.0:
        seg_end = min(x + 8.0, 518.0)
        draw.line([(px(x), px(194)), (px(seg_end), px(194))], fill=accent, width=px(2.8))
        x += 13.0
    draw.polygon([(px(518), px(185)), (px(530), px(194)), (px(518), px(203))], fill=accent)

    # Two encrypted file cards moving along the link.
    def file_card(x0: float, y0: float) -> None:
        x1, y1 = x0 + 26, y0 + 38
        draw.rounded_rectangle(box(x0, y0, x1, y1), radius=px(5), fill=(21, 21, 26, 255), outline=accent, width=px(2))
        draw.polygon([(px(x1 - 9), px(y0)), (px(x1), px(y0 + 9)), (px(x1 - 9), px(y0 + 9))], fill=accent)
        draw.line([(px(x0 + 6), px(y0 + 19)), (px(x1 - 6), px(y0 + 19))], fill=(113, 113, 122, 255), width=px(1.6))
        draw.line([(px(x0 + 6), px(y0 + 26)), (px(x1 - 10), px(y0 + 26))], fill=(113, 113, 122, 255), width=px(1.6))

    file_card(373, 175)
    file_card(453, 175)

    # Padlock badge at the center of the link.
    lock_cx, lock_cy, lock_r = 426, 194, 18
    draw.ellipse(box(lock_cx - lock_r, lock_cy - lock_r, lock_cx + lock_r, lock_cy + lock_r), fill=(10, 10, 12, 255), outline=accent, width=px(2.5))
    draw.arc(box(lock_cx - 5.5, lock_cy - 10, lock_cx + 5.5, lock_cy + 1), 180, 360, fill=accent, width=px(2.5))
    draw.rounded_rectangle(box(lock_cx - 8, lock_cy - 1, lock_cx + 8, lock_cy + 11.5), radius=px(2.5), fill=accent)

    out_image = canvas.resize((620, 300), Image.Resampling.LANCZOS)
    out = BytesIO()
    out_image.save(out, format="PNG", optimize=True)
    return out.getvalue()


def main() -> None:
    icon = load_icon_module()
    ASSETS_DIR.mkdir(parents=True, exist_ok=True)
    LISTING_DIR.mkdir(parents=True, exist_ok=True)

    squares = {
        "Square44x44Logo.png": 44,
        "Square71x71Logo.png": 71,
        "Square150x150Logo.png": 150,
        "Square310x310Logo.png": 310,
        "StoreLogo.png": 50,
    }
    for name, size in squares.items():
        path = ASSETS_DIR / name
        path.write_bytes(square_png(icon, size))

    (ASSETS_DIR / "Wide310x150Logo.png").write_bytes(centered_png(icon, 310, 150, 150))
    (ASSETS_DIR / "SplashScreen.png").write_bytes(splash_png(icon))

    # Store listing tile icon (300x300), uploaded in Partner Center.
    (LISTING_DIR / "AppTileIcon300x300.png").write_bytes(square_png(icon, 300))

    for path in sorted([*ASSETS_DIR.glob("*.png"), *LISTING_DIR.glob("*.png")]):
        with Image.open(path) as image:
            print(f"wrote {path.relative_to(ROOT)} ({image.width}x{image.height})")


if __name__ == "__main__":
    main()
