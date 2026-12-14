#!/usr/bin/env python3
"""Square (1080x1080) post picture for the daily vacancy post (UC-30), in the brand look of
render-post.sh, but with Bangla shaped correctly: Pillow + libraqm (HarfBuzz/FriBiDi).
ffmpeg's drawtext in the Docker image does not shape Bangla (vowel signs land in the wrong place).

  render-square.py --photo flat.jpg --badge "টু-লেট" --headline-bn "৪ তলায় ফ্ল্যাট খালি|৳১৫,০০০/মাস" \
      --headline-en "To-Let · Flat 4A" --cta-bn "কল করুন ০১৭১১০০০০০০" --out square.jpg [--content DIR]

"|" in the Bangla headline starts a new line. Colours and fonts come from content/brand.env.
"""
import argparse
import os
import shlex
import sys

from PIL import Image, ImageDraw, ImageFont, features

SIZE = 1080


def brand(content_dir):
    """Reads KEY="value" lines of brand.env (the same file render-post.sh sources)."""
    out = {}
    with open(os.path.join(content_dir, "brand.env"), encoding="utf-8") as f:
        for line in f:
            line = line.strip()
            if not line or line.startswith("#") or "=" not in line:
                continue
            key, value = line.split("=", 1)
            parts = shlex.split(value, comments=True)
            out[key.strip()] = parts[0] if parts else ""
    return out


def color(hex0x, alpha=255):
    h = hex0x.lower().replace("0x", "").replace("#", "")
    return (int(h[0:2], 16), int(h[2:4], 16), int(h[4:6], 16), alpha)


def cover(photo_path):
    img = Image.open(photo_path).convert("RGB")
    scale = max(SIZE / img.width, SIZE / img.height)
    img = img.resize((max(SIZE, round(img.width * scale)), max(SIZE, round(img.height * scale))), Image.LANCZOS)
    left, top = (img.width - SIZE) // 2, (img.height - SIZE) // 2
    return img.crop((left, top, left + SIZE, top + SIZE)).convert("RGBA")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--photo", required=True)
    ap.add_argument("--badge", default="")
    ap.add_argument("--headline-bn", required=True)
    ap.add_argument("--headline-en", default="")
    ap.add_argument("--cta-bn", default="")
    ap.add_argument("--out", required=True)
    ap.add_argument("--content", default=os.environ.get("CONTENT_DIR", os.path.join(os.path.dirname(__file__), "..", "content")))
    a = ap.parse_args()

    if not features.check("raqm"):
        sys.exit("Pillow has no libraqm: Bangla cannot be shaped (install libraqm0)")
    b = brand(a.content)
    fonts = lambda key, size: ImageFont.truetype(os.path.join(a.content, b[key]), size, layout_engine=ImageFont.Layout.RAQM)
    bn_bold, bn = (lambda s: fonts("FONT_BN_BOLD", s)), (lambda s: fonts("FONT_BN", s))
    en = lambda s: fonts("FONT_EN", s)
    forest, lime, mint, ink = color(b["COLOR_FOREST"]), color(b["COLOR_LIME"]), color(b["COLOR_MINT"]), color(b["COLOR_INK"])
    white = (255, 255, 255, 255)

    img = cover(a.photo)
    lines = [l for l in a.headline_bn.split("|") if l.strip()] or [a.headline_bn]
    en_h = 70 if a.headline_en else 0
    block_y = max(420, SIZE - 150 - len(lines) * 112 - en_h)

    shade = Image.new("RGBA", img.size, (0, 0, 0, 0))
    d = ImageDraw.Draw(shade)
    d.rectangle((0, block_y, SIZE, SIZE), fill=forest[:3] + (237,))  # 0.93 opacity
    img = Image.alpha_composite(img, shade)
    d = ImageDraw.Draw(img)
    d.rectangle((0, block_y, SIZE, block_y + 8), fill=lime)

    def boxed(xy, text, font, fg, bg, pad_x, pad_y):
        x, y = xy
        l, t, r, bt = d.textbbox((x, y), text, font=font, anchor="la")
        d.rectangle((l - pad_x, t - pad_y, r + pad_x, bt + pad_y), fill=bg)
        d.text((x, y), text, font=font, fill=fg, anchor="la")

    if a.badge:
        boxed((72, 64), a.badge, bn_bold(40), ink, lime, 28, 18)
    y_head = block_y + 44
    for i, line in enumerate(lines):
        d.text((56, y_head + i * 112), line, font=bn_bold(68), fill=white, anchor="la")
    if a.headline_en:
        d.text((58, y_head + len(lines) * 112 - 6), a.headline_en, font=en(36), fill=mint, anchor="la")
    if a.cta_bn:
        boxed((74, 970), a.cta_bn, bn_bold(34), ink, lime, 22, 14)
    name = b.get("BRAND_NAME_BN", "")
    if name:
        d.text((SIZE - 56, 978), name, font=bn(30), fill=white, anchor="ra")

    os.makedirs(os.path.dirname(os.path.abspath(a.out)), exist_ok=True)
    img.convert("RGB").save(a.out, "JPEG", quality=90)
    print(f"wrote {a.out}")


if __name__ == "__main__":
    main()
