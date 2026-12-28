#!/usr/bin/env python3
"""Draws background.png, the animated background of the DMG window.

    pip install pillow
    python3 resources/dmg/render.py Inter.ttf

Inter: https://github.com/google/fonts/tree/main/ofl/inter

Finder plays animated PNGs and GIFs behind the icons, but not WebP, SVG, HEIC
or video. The picture is twice the window's size and marked 144 dpi, so it is
sharp on Retina screens. Finder draws the real icons on top at APP and FOLDER;
keep those the same as in create.sh.
"""

import math
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

HERE = Path(__file__).parent
ICON = HERE / "../../src-tauri/icons/icon.png"

W, H = 600, 372  # points; a 600x400 window without its title bar
SCALE = 2
SS = 2  # drawn this much larger, then shrunk, for smooth edges
K = SCALE * SS

APP, FOLDER = (150, 200), (450, 200)
ICON_SIZE = 100
LIFT = 62  # how far the path rises between the two icons

PAPER = (245, 240, 235)
INK = (59, 47, 42)
RUST = (196, 90, 45)
FAINT = (214, 200, 187)

# Finder keeps every frame in memory, unpacked, while the window is open: about
# 3.5 MB each. That is why the loop is short and not smoother than this.
FPS = 20
START, TRAVEL, REST = 0.3, 1.3, 1.6


def mix(a, b, t):
    return tuple(round(x + (y - x) * t) for x, y in zip(a, b))


def clamp(t):
    return max(0.0, min(1.0, t))


def ease(t):
    t = clamp(t)
    return t * t * (3 - 2 * t)


def path(t):
    x = APP[0] + (FOLDER[0] - APP[0]) * t
    return x, APP[1] - LIFT * 4 * t * (1 - t)


def dot(d, x, y, r, fill):
    d.ellipse([(x - r) * K, (y - r) * K, (x + r) * K, (y + r) * K], fill=fill)


def line(d, points, width, fill):
    d.line([(x * K, y * K) for x, y in points], fill=fill, width=round(width * K), joint="curve")
    for x, y in (points[0], points[-1]):
        dot(d, x, y, width / 2, fill)


def draw_trail(d, reached, fade):
    """Dots from one icon to the other, rust-coloured as far as `reached`."""
    n = 11
    for i in range(n):
        t = 0.235 + i * (0.50 / (n - 1))
        lit = clamp((reached - t) / 0.06) * (1 - fade)
        x, y = path(t)
        dot(d, x, y, 2.1 + 0.5 * lit, mix(FAINT, RUST, lit))
    lit = clamp((reached - 0.78) / 0.05) * (1 - fade)
    x, y = path(0.785)
    angle = math.atan2(path(0.79)[1] - path(0.78)[1], path(0.79)[0] - path(0.78)[0])
    wings = [
        (x - 10 * math.cos(angle + s), y - 10 * math.sin(angle + s)) for s in (0.65, -0.65)
    ]
    line(d, [wings[0], (x, y), wings[1]], 3.4, mix(FAINT, RUST, lit))


def draw_task(d, font, done, fade):
    """A markdown task, ticked when the icon lands."""
    text = "Drag RustyNotes into Applications"
    box, gap, cy = 20, 12, 62
    filled = done * (1 - fade)
    width = d.textlength(text, font=font) / K
    x = (W - width - box - gap) / 2
    edges = [x * K, (cy - box / 2) * K, (x + box) * K, (cy + box / 2) * K]
    d.rounded_rectangle(
        edges,
        radius=5 * K,
        fill=mix(PAPER, RUST, filled),
        outline=mix((176, 158, 143), RUST, filled),
        width=round(1.8 * K),
    )
    if filled > 0:
        tick = [(x + 5.2, cy + 0.4), (x + 8.8, cy + 4), (x + 15, cy - 3.8)]
        first = clamp(done / 0.4)
        second = clamp((done - 0.4) / 0.6)
        a, b, c = tick
        points = [a, (a[0] + (b[0] - a[0]) * first, a[1] + (b[1] - a[1]) * first)]
        if second > 0:
            points.append((b[0] + (c[0] - b[0]) * second, b[1] + (c[1] - b[1]) * second))
        line(d, points, 2.4, PAPER)
    d.text(((x + box + gap) * K, cy * K), text, font=font, fill=INK, anchor="lm")


def draw_ripple(img, t):
    if not 0 < t < 1:
        return
    d = ImageDraw.Draw(img)
    x, y = FOLDER
    r = 46 + 38 * (1 - (1 - t) ** 2)
    d.ellipse(
        [(x - r) * K, (y - r) * K, (x + r) * K, (y + r) * K],
        outline=mix(RUST, PAPER, 0.35 + 0.65 * t),
        width=round(3 * (1 - t) * K) + 1,
    )


def draw_ghost(img, icon, t):
    """The copy of the app icon that travels to the folder."""
    if not 0 < t < 1:
        return
    x, y = path(t)
    size = ICON_SIZE * (1 - 0.42 * ease((t - 0.45) / 0.5))
    opacity = 0.9 * ease(t / 0.12) * (1 - ease((t - 0.9) / 0.1))
    px = round(size * K)
    ghost = icon.resize((px, px), Image.LANCZOS)
    ghost.putalpha(ghost.getchannel("A").point(lambda a: round(a * opacity)))
    img.paste(ghost, (round(x * K - px / 2), round(y * K - px / 2)), ghost)


def frame(time, font, icon):
    img = Image.new("RGB", (W * K, H * K), PAPER)
    d = ImageDraw.Draw(img)
    go = ease((time - START) / TRAVEL)
    landed = time - START - TRAVEL * 0.9
    end = START + TRAVEL + REST
    fade = ease((time - (end - 0.5)) / 0.45)
    draw_trail(d, go, fade)
    draw_task(d, font, ease(landed / 0.35), fade)
    draw_ripple(img, landed / 0.7)
    draw_ghost(img, icon, go)
    return img.resize((W * SCALE, H * SCALE), Image.LANCZOS)


def main():
    font = ImageFont.truetype(sys.argv[1], 21 * K)
    font.set_variation_by_axes([21, 600])
    icon = Image.open(ICON).convert("RGBA")

    # Finder shows every frame for as long as the first one, so they must all
    # last the same. Pillow would join equal frames into one long one; an unseen
    # change to the corner pixel, under the window's edge, keeps them apart.
    frames = []
    for i in range(round((START + TRAVEL + REST) * FPS)):
        img = frame(i / FPS, font, icon)
        img.putpixel((W * SCALE - 1, H * SCALE - 1), mix(PAPER, INK, i % 2 / 100))
        frames.append(img)

    out = HERE / "background.png"
    frames[0].save(
        out,
        save_all=True,
        append_images=frames[1:],
        duration=round(1000 / FPS),
        loop=0,
        dpi=(72 * SCALE, 72 * SCALE),
    )
    print(f"{out}: {len(frames)} frames, {out.stat().st_size // 1024} KB")


if __name__ == "__main__":
    main()
