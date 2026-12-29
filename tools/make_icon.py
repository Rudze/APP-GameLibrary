"""Generates assets/AppIcon.icns (needs Pillow and macOS iconutil).

    python3 -m venv /tmp/venv && /tmp/venv/bin/pip install pillow
    /tmp/venv/bin/python tools/make_icon.py
"""
import os, subprocess, tempfile
from PIL import Image, ImageDraw, ImageFilter

N = 1024
ACCENT = (26, 159, 255)


def gradient(w, h, top, bottom):
    im = Image.new("RGB", (w, h))
    d = ImageDraw.Draw(im)
    for y in range(h):
        t = y / max(h - 1, 1)
        d.line([(0, y), (w, y)], fill=tuple(int(a + (b - a) * t) for a, b in zip(top, bottom)))
    return im


def card(w, h, top, bottom, rad):
    im = gradient(w, h, top, bottom).convert("RGBA")
    m = Image.new("L", (w, h), 0)
    ImageDraw.Draw(m).rounded_rectangle([0, 0, w - 1, h - 1], radius=rad, fill=255)
    im.putalpha(m)
    d = ImageDraw.Draw(im)
    # little landscape like the app placeholders
    d.ellipse([w * 0.55, h * 0.12, w * 0.88, h * 0.12 + w * 0.33], fill=(255, 255, 255, 150))
    d.polygon([(0, h * 0.72), (w * 0.35, h * 0.52), (w * 0.6, h * 0.66), (w * 0.85, h * 0.56), (w, h * 0.62), (w, h), (0, h)],
              fill=(0, 0, 0, 90))
    im.putalpha(Image.composite(im.getchannel("A"), Image.new("L", (w, h), 0), m))
    return im


def icon():
    img = Image.new("RGBA", (N, N), (0, 0, 0, 0))
    # macOS icon grid: 824px rounded square centered
    s, off = 824, 100
    bg = gradient(s, s, (30, 42, 58), (10, 14, 20)).convert("RGBA")
    m = Image.new("L", (s, s), 0)
    ImageDraw.Draw(m).rounded_rectangle([0, 0, s - 1, s - 1], radius=185, fill=255)
    shadow = Image.new("RGBA", (N, N), (0, 0, 0, 0))
    ImageDraw.Draw(shadow).rounded_rectangle([off, off + 14, off + s, off + s + 14], radius=185, fill=(0, 0, 0, 140))
    img.alpha_composite(shadow.filter(ImageFilter.GaussianBlur(18)))
    img.paste(bg, (off, off), m)

    cw, ch = 300, 450
    cy = off + (s - ch) // 2 + 10
    cards = [
        (-1, (255, 140, 90), (150, 50, 80)),
        (1, (90, 220, 180), (20, 90, 110)),
    ]
    for side, top, bottom in cards:
        c = card(cw, ch, top, bottom, 34).rotate(-side * 14, resample=Image.BICUBIC, expand=True)
        x = N // 2 - c.width // 2 + side * 170
        img.alpha_composite(c, (x, cy - 10 + 30))
    # center card, highlighted like the selected game in the app
    glow = Image.new("RGBA", (N, N), (0, 0, 0, 0))
    gx, gy = N // 2 - cw // 2, cy - 30
    ImageDraw.Draw(glow).rounded_rectangle([gx - 22, gy - 22, gx + cw + 22, gy + ch + 22], radius=50, fill=ACCENT + (150,))
    img.alpha_composite(glow.filter(ImageFilter.GaussianBlur(20)))
    img.alpha_composite(card(cw, ch, (200, 110, 255), (70, 40, 160), 34), (gx, gy))
    ImageDraw.Draw(img).rounded_rectangle([gx - 6, gy - 6, gx + cw + 6, gy + ch + 6], radius=40, outline=ACCENT, width=14)
    return img


def main():
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    big = icon()
    with tempfile.TemporaryDirectory() as tmp:
        iconset = os.path.join(tmp, "AppIcon.iconset")
        os.makedirs(iconset)
        for size in (16, 32, 128, 256, 512):
            for scale in (1, 2):
                px = size * scale
                name = f"icon_{size}x{size}{'@2x' if scale == 2 else ''}.png"
                big.resize((px, px), Image.LANCZOS).save(os.path.join(iconset, name))
        out = os.path.join(root, "assets", "AppIcon.icns")
        os.makedirs(os.path.dirname(out), exist_ok=True)
        subprocess.run(["iconutil", "-c", "icns", iconset, "-o", out], check=True)
    big.resize((512, 512), Image.LANCZOS).save(os.path.join(root, "assets", "icon.png"))
    # Windows icon (exe + installer)
    big.save(os.path.join(root, "assets", "icon.ico"), sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])
    print("ok", out)


if __name__ == "__main__":
    main()
