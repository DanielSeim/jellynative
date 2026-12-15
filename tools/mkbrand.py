#!/usr/bin/env python3
"""Build JellyNative's launcher and splash masters, plus the website icons.

Run this before tools/mkicons.py to propagate changes to assets/jellynative-mark.png.
"""
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parents[1]
BG = (9, 8, 16, 255)
INK = (244, 242, 250, 255)


def fit_mark(mark, side):
    """Scale the artwork so its longest side occupies the requested space."""
    scale = side / max(mark.size)
    size = tuple(round(dimension * scale) for dimension in mark.size)
    return mark.resize(size, Image.Resampling.LANCZOS)


def tile(mark, side, ink_fraction, background):
    image = Image.new("RGBA", (side, side), background)
    artwork = fit_mark(mark, round(side * ink_fraction))
    image.alpha_composite(artwork, ((side - artwork.width) // 2, (side - artwork.height) // 2))
    return image


def splash(mark):
    image = Image.new("RGBA", (1920, 1080), BG)
    artwork = fit_mark(mark, 270)
    image.alpha_composite(artwork, ((image.width - artwork.width) // 2, 315))
    font = ImageFont.truetype(str(ROOT / "pkg/appfont-bold.ttf"), 94)
    ImageDraw.Draw(image).text((image.width // 2, 643), "JellyNative",
                               font=font, fill=INK, anchor="mt")
    return image


def main():
    assets = ROOT / "assets"
    with Image.open(assets / "jellynative-mark.png") as original:
        mark = original.convert("RGBA")
    mark = mark.crop(mark.getchannel("A").point(lambda value: 255 if value >= 128 else 0).getbbox())
    tile(mark, 1254, 0.62, BG).convert("RGB").save(assets / "logo-master.png", optimize=True)
    splash(mark).convert("RGB").save(assets / "splash-master.png", optimize=True)
    site = ROOT / "site/icons"
    site.mkdir(parents=True, exist_ok=True)
    for name, size in (("favicon-32.png", 32), ("favicon-48.png", 48),
                       ("apple-touch-icon.png", 180)):
        tile(mark, size, 0.78, BG).convert("RGB").save(site / name, optimize=True)
    tile(mark, 88, 0.92, (0, 0, 0, 0)).save(site / "brand-mark.png", optimize=True)


if __name__ == "__main__":
    main()
