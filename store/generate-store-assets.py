"""Generate Microsoft Store MSIX logos, Store artwork, and 16:9 Store screenshots for 3D Sonic Viewer."""

from __future__ import annotations

from pathlib import Path
from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = Path(__file__).resolve().parent.parent
LOGO_SRC = ROOT / "assets" / "logo.png"
SHOTS_SRC = ROOT / "docs" / "screenshots"
MSIX_ASSETS_DIR = ROOT / "store" / "assets"
LISTING_ASSETS_DIR = ROOT / "store" / "listing-assets"

# Use clean system Segoe UI Semibold / Regular on Windows
FONT_SEMI = Path(r"C:\Windows\Fonts\seguisb.ttf")
FONT_REG = Path(r"C:\Windows\Fonts\segoeui.ttf")


def load_trimmed_logo() -> Image.Image:
    logo = Image.open(LOGO_SRC).convert("RGBA")
    bbox = logo.getbbox()
    if bbox:
        logo = logo.crop(bbox)
    return logo


def place_centered(logo: Image.Image, width: int, height: int, fill_ratio: float) -> Image.Image:
    canvas = Image.new("RGBA", (width, height), (0, 0, 0, 0))
    max_w = max(1, int(round(width * fill_ratio)))
    max_h = max(1, int(round(height * fill_ratio)))
    scale = min(max_w / logo.width, max_h / logo.height)
    new_w = max(1, int(round(logo.width * scale)))
    new_h = max(1, int(round(logo.height * scale)))
    resized = logo.resize((new_w, new_h), Image.Resampling.LANCZOS)
    x = (width - new_w) // 2
    y = (height - new_h) // 2
    canvas.alpha_composite(resized, (x, y))
    return canvas


def make_studio_bg(width: int, height: int, dark: bool = True) -> Image.Image:
    base = Image.new("RGBA", (width, height))
    px = base.load()
    c1 = (13, 18, 30) if dark else (232, 238, 248)
    c2 = (18, 28, 52) if dark else (242, 246, 252)
    for y in range(height):
        t = y / max(1, height - 1)
        r = int(c1[0] + (c2[0] - c1[0]) * t)
        g = int(c1[1] + (c2[1] - c1[1]) * t)
        b = int(c1[2] + (c2[2] - c1[2]) * t)
        for x in range(width):
            px[x, y] = (r, g, b, 255)

    glow = Image.new("RGBA", (width, height), (0, 0, 0, 0))
    gdraw = ImageDraw.Draw(glow)
    r1 = int(min(width, height) * 0.52)
    cx1, cy1 = int(width * 0.22), int(height * 0.28)
    gdraw.ellipse((cx1 - r1, cy1 - r1, cx1 + r1, cy1 + r1), fill=(37, 99, 235, 90 if dark else 55))
    r2 = int(min(width, height) * 0.45)
    cx2, cy2 = int(width * 0.80), int(height * 0.78)
    gdraw.ellipse((cx2 - r2, cy2 - r2, cx2 + r2, cy2 + r2), fill=(14, 165, 233, 72 if dark else 45))
    glow = glow.filter(ImageFilter.GaussianBlur(radius=max(24, int(min(width, height) * 0.14))))
    base.alpha_composite(glow)
    return base


def make_icon_300(logo: Image.Image) -> Image.Image:
    size = 300
    bg = make_studio_bg(size, size, True)
    glow = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    ImageDraw.Draw(glow).ellipse((45, 45, 255, 255), fill=(56, 130, 255, 115))
    glow = glow.filter(ImageFilter.GaussianBlur(radius=28))
    bg.alpha_composite(glow)
    bg.alpha_composite(place_centered(logo, size, size, 0.78))
    return bg.convert("RGB")


def make_poster_or_box(logo: Image.Image, width: int, height: int) -> Image.Image:
    bg = make_studio_bg(width, height, True)
    min_side = min(width, height)
    cx, cy = width // 2, int(height * 0.41)

    glow = Image.new("RGBA", (width, height), (0, 0, 0, 0))
    gr = int(min_side * 0.34)
    ImageDraw.Draw(glow).ellipse((cx - gr, cy - gr, cx + gr, cy + gr), fill=(59, 130, 246, 125))
    glow = glow.filter(ImageFilter.GaussianBlur(radius=max(24, min_side // 10)))
    bg.alpha_composite(glow)

    icon_box = int(min_side * 0.50)
    scale = min(icon_box / logo.width, icon_box / logo.height)
    nw, nh = int(round(logo.width * scale)), int(round(logo.height * scale))
    bg.alpha_composite(logo.resize((nw, nh), Image.Resampling.LANCZOS), (cx - nw // 2, cy - nh // 2))

    draw = ImageDraw.Draw(bg)
    f_title = ImageFont.truetype(str(FONT_SEMI), int(min_side * 0.082))
    f_sub = ImageFont.truetype(str(FONT_REG), int(min_side * 0.034))

    title = "Sonic 3D Viewer"
    tb = draw.textbbox((0, 0), title, font=f_title)
    tx = (width - (tb[2] - tb[0])) // 2
    ty = cy + nh // 2 + int(height * 0.05)
    draw.text((tx, ty), title, font=f_title, fill=(246, 249, 255, 255))

    sub = "Fast native PBR 3D viewer for Windows"
    sb = draw.textbbox((0, 0), sub, font=f_sub)
    sx = (width - (sb[2] - sb[0])) // 2
    sy = ty + (tb[3] - tb[1]) + int(height * 0.032)
    draw.text((sx, sy), sub, font=f_sub, fill=(186, 206, 238, 238))
    return bg.convert("RGB")


def make_hero_banner(logo: Image.Image, width: int = 1920, height: int = 1080) -> Image.Image:
    bg = make_studio_bg(width, height, True)
    frame = Image.new("RGBA", (width, height), (0, 0, 0, 0))
    ImageDraw.Draw(frame).rounded_rectangle((96, 96, width - 96, height - 96), radius=40, outline=(255, 255, 255, 26), width=2)
    bg.alpha_composite(frame)

    cx, cy = int(width * 0.28), height // 2
    glow = Image.new("RGBA", (width, height), (0, 0, 0, 0))
    ImageDraw.Draw(glow).ellipse((cx - 260, cy - 260, cx + 260, cy + 260), fill=(56, 130, 255, 135))
    glow = glow.filter(ImageFilter.GaussianBlur(radius=95))
    bg.alpha_composite(glow)

    icon_size = 440
    scale = min(icon_size / logo.width, icon_size / logo.height)
    nw, nh = int(round(logo.width * scale)), int(round(logo.height * scale))
    bg.alpha_composite(logo.resize((nw, nh), Image.Resampling.LANCZOS), (cx - nw // 2, cy - nh // 2))

    draw = ImageDraw.Draw(bg)
    f_title = ImageFont.truetype(str(FONT_SEMI), 112)
    f_sub = ImageFont.truetype(str(FONT_REG), 42)
    f_meta = ImageFont.truetype(str(FONT_REG), 30)

    tx = int(width * 0.45)
    ty = int(height * 0.34)
    draw.text((tx, ty), "Sonic 3D Viewer", font=f_title, fill=(248, 250, 255, 255))
    draw.text((tx, ty + 148), "Ultra-lightweight Rust PBR 3D viewer", font=f_sub, fill=(196, 214, 245, 245))
    draw.text((tx, ty + 224), "GLB • GLTF • OBJ • STL • PLY • HDR • Built-in AI MCP", font=f_meta, fill=(148, 174, 215, 230))
    return bg.convert("RGB")


def frame_screenshot(src: Path, dst: Path, dark: bool) -> None:
    W, H = 1920, 1080
    bg = make_studio_bg(W, H, dark)
    win = Image.open(src).convert("RGBA")
    scale = min((W * 0.90) / win.width, (H * 0.90) / win.height)
    nw, nh = int(round(win.width * scale)), int(round(win.height * scale))
    resized = win.resize((nw, nh), Image.Resampling.LANCZOS)

    radius = 16
    mask = Image.new("L", (nw, nh), 0)
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, nw - 1, nh - 1), radius=radius, fill=255)
    rwin = Image.new("RGBA", (nw, nh), (0, 0, 0, 0))
    rwin.paste(resized, (0, 0), mask)

    x, y = (W - nw) // 2, (H - nh) // 2
    shadow = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    ImageDraw.Draw(shadow).rounded_rectangle((x, y + 18, x + nw, y + nh + 18), radius=radius, fill=(4, 8, 18, 150 if dark else 75))
    shadow = shadow.filter(ImageFilter.GaussianBlur(radius=32))
    bg.alpha_composite(shadow)
    bg.alpha_composite(rwin, (x, y))

    border = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    ImageDraw.Draw(border).rounded_rectangle((x, y, x + nw - 1, y + nh - 1), radius=radius, outline=(255, 255, 255, 42 if dark else 150), width=2)
    bg.alpha_composite(border)
    bg.convert("RGB").save(dst, format="PNG", optimize=True)


def main() -> None:
    logo = load_trimmed_logo()
    MSIX_ASSETS_DIR.mkdir(parents=True, exist_ok=True)
    LISTING_ASSETS_DIR.mkdir(parents=True, exist_ok=True)

    scaled_specs = [
        ("StoreLogo", 50, 50, 0.86, [100, 200, 400]),
        ("Square44x44Logo", 44, 44, 0.86, [100, 200, 400]),
        ("Square71x71Logo", 71, 71, 0.74, [100, 200]),
        ("Square150x150Logo", 150, 150, 0.68, [100, 200]),
        ("Wide310x150Logo", 310, 150, 0.68, [100, 200]),
        ("Square310x310Logo", 310, 310, 0.62, [100, 200]),
    ]
    for base, bw, bh, ratio, scales in scaled_specs:
        place_centered(logo, bw, bh, ratio).save(MSIX_ASSETS_DIR / f"{base}.png", format="PNG", optimize=True)
        for s in scales:
            w, h = int(round(bw * s / 100)), int(round(bh * s / 100))
            place_centered(logo, w, h, ratio).save(MSIX_ASSETS_DIR / f"{base}.scale-{s}.png", format="PNG", optimize=True)

    for size in (16, 24, 32, 48, 256):
        img = place_centered(logo, size, size, 0.90)
        img.save(MSIX_ASSETS_DIR / f"Square44x44Logo.targetsize-{size}.png", format="PNG", optimize=True)
        img.save(MSIX_ASSETS_DIR / f"Square44x44Logo.targetsize-{size}_altform-unplated.png", format="PNG", optimize=True)

    make_icon_300(logo).save(LISTING_ASSETS_DIR / "AppIcon-300x300.png", format="PNG", optimize=True)
    make_poster_or_box(logo, 1080, 1080).save(LISTING_ASSETS_DIR / "BoxArt-1080x1080.png", format="PNG", optimize=True)
    make_poster_or_box(logo, 720, 1080).save(LISTING_ASSETS_DIR / "PosterArt-720x1080.png", format="PNG", optimize=True)
    make_hero_banner(logo, 1920, 1080).save(LISTING_ASSETS_DIR / "HeroBanner-1920x1080.png", format="PNG", optimize=True)

    shots = [
        ("viewer-dark.png", "Screenshot-1-PBR-Dark-EN.png", True),
        ("viewer-arabic-semilight.png", "Screenshot-2-SemiLight-AR.png", False),
        ("viewer-wireframe.png", "Screenshot-3-Wireframe-Dark.png", True),
        ("welcome-gallery-dark.png", "Screenshot-4-Gallery-Dark-AR.png", True),
        ("welcome-gallery-semilight.png", "Screenshot-5-Gallery-Light-EN.png", False),
    ]
    for src_name, dst_name, is_dark in shots:
        src_path = SHOTS_SRC / src_name
        if src_path.is_file():
            frame_screenshot(src_path, LISTING_ASSETS_DIR / dst_name, is_dark)

    print("Generated all MSIX and Partner Center assets for Sonic 3D Viewer.")


if __name__ == "__main__":
    main()
