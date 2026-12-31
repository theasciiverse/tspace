#!/usr/bin/env python3
"""Turns the `look` test's .cells files into PNGs, Braille as round dots.

    python3 tools/look.py target/tmp/look/*.cells [--sheet out.png COLUMNS]
"""
import sys
from PIL import Image, ImageDraw, ImageFont

CW, CH = 12, 24
FONT = ImageFont.truetype("/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf", 19)
BITS = [(0, 0, 1), (0, 1, 2), (0, 2, 4), (1, 0, 8), (1, 1, 16), (1, 2, 32), (0, 3, 64), (1, 3, 128)]


def rgb(h):
    return tuple(int(h[i:i + 2], 16) for i in (0, 2, 4))


def draw(path):
    lines = open(path, encoding="utf-8").read().split("\n")
    w, h = map(int, lines[0].split())
    im = Image.new("RGB", (w * CW, h * CH))
    d = ImageDraw.Draw(im)
    for i in range(w * h):
        fg, bg, ch = rgb(lines[i + 1][:6]), rgb(lines[i + 1][7:13]), lines[i + 1][14:] or " "
        x, y = i % w * CW, i // w * CH
        d.rectangle([x, y, x + CW - 1, y + CH - 1], fill=bg)
        o = ord(ch[0])
        if 0x2800 <= o < 0x2900:
            for dx, dy, b in BITS:
                if (o - 0x2800) & b:
                    d.ellipse([x + dx * 6 + 1, y + dy * 6 + 1, x + dx * 6 + 4.6, y + dy * 6 + 4.6], fill=fg)
        elif ch == "█":
            d.rectangle([x, y, x + CW - 1, y + CH - 1], fill=fg)
        elif ch != " ":
            d.text((x, y), ch, font=FONT, fill=fg)
    return im


if __name__ == "__main__":
    args = sys.argv[1:]
    sheet = None
    if "--sheet" in args:
        k = args.index("--sheet")
        sheet, cols = args[k + 1], int(args[k + 2])
        del args[k:k + 3]
    ims = []
    for p in args:
        im = draw(p)
        ims.append(im)
        if not sheet:
            im.save(p.replace(".cells", ".png"))
    if sheet:
        W, H = 1000, int(1000 * ims[0].height / ims[0].width)
        out = Image.new("RGB", (cols * (W + 6), (len(ims) + cols - 1) // cols * (H + 6)), (90, 0, 90))
        for i, im in enumerate(ims):
            out.paste(im.resize((W, H), Image.LANCZOS), (i % cols * (W + 6), i // cols * (H + 6)))
        out.save(sheet)
