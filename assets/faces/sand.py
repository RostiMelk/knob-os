#!/usr/bin/env python3
"""Draws the sand of the clock with that name: smooth, raked, and with each
hour pressed into it. Lit from the upper left, in 16 shades. Needs numpy, OpenCV
and Pillow. Run `cargo run -p bake` afterwards."""

from pathlib import Path

import cv2
import numpy as np
from PIL import Image, ImageDraw, ImageFont

HERE = Path(__file__).parent
W = 360
# Worked out this many times as large, in px of that.
BY = 3
N = W * BY
# Where the hours are, and how large a piece each takes.
FAR, PIECE = 138, 64
# How far apart the rake's teeth are, and the innermost and outermost.
GAP, FIRST, LAST = 11.0, 50, 178

rng = np.random.default_rng(5)


def blur(a, px):
    return cv2.GaussianBlur(a, (0, 0), px * BY, borderType=cv2.BORDER_REFLECT)


def noise(px):
    """Soft bumps about that large, one deep."""
    a = blur(rng.standard_normal((N, N)).astype(np.float32), px)
    return a / a.std()


y, x = (np.mgrid[0:N, 0:N].astype(np.float32) + 0.5) / BY - W / 2
r = np.hypot(x, y)

# Grains lie in clumps, and someone smoothed it by hand.
grains = np.repeat(np.repeat(rng.standard_normal((W, W)).astype(np.float32), BY, 0), BY, 1)
ground = 0.06 * noise(0.5) + 0.045 * noise(1.1) + 0.08 * noise(3.2) + 0.95 * noise(20)
ground += 0.13 * np.sin((x * 0.55 + y * 0.84) / 2.9 + 1.5 * noise(24)) * np.clip(0.35 + 0.7 * noise(34), 0, 1.2)
crumbs = np.clip(noise(0.55) - 1.25, 0, None)


def light(height, rough=1.0):
    """How bright each place is, flat ground being 0."""
    dy, dx = np.gradient(height, 1 / BY)
    low = 0.62
    normal = 1 / np.sqrt(1 + dx * dx + dy * dy)
    lit = ((dx + dy) * np.sqrt(0.5) * np.cos(low) + np.sin(low)) * normal
    # What stands up keeps the light from what's behind it.
    shade = np.zeros_like(height)
    for far in np.arange(1, 7 * BY, 1):
        there = np.roll(height, (far, far), (0, 1))
        over = there - far * np.sqrt(2) / BY * np.tan(low) - height
        shade = np.maximum(shade, np.clip(over * 1.6, 0, 1))
    deep = np.clip(blur(height, 3.5) - height, 0, None)
    return (lit - np.sin(low)) * 1.0 - 0.34 * blur(shade, 0.35) - 0.10 * deep


def shades(height, dark=0):
    """`dark` is where it was packed tight."""
    lit = light(height) - dark
    lit = cv2.resize(lit, (W, W), interpolation=cv2.INTER_AREA)
    # Each grain has a tone of its own, and a few catch the light.
    lit += 0.075 * tone
    lit += np.where(spark > 0.991, 0.26, 0) - np.where(spark < 0.012, 0.2, 0)
    yy, xx = np.mgrid[0:W, 0:W] / W - 0.5
    lit -= (xx + yy) * 0.17 + np.clip(np.hypot(xx, yy) - 0.36, 0, 1) * 0.5
    v = np.clip(8.6 + lit * 11.5, 0, 15)
    return np.clip(np.floor(v + dither), 0, 15).astype(np.uint8)


tone = rng.standard_normal((W, W))
spark = rng.random((W, W))
dither = rng.random((W, W)) * 0.8 + 0.1


def pressed(mask, deep):
    """What a stamp leaves: a floor, soft sides, and what it pushed out."""
    inside = blur(mask, 0.75)
    rim = np.clip(blur(mask, 2.6) - inside * 1.1, 0, None)
    return -deep * inside + deep * 0.85 * rim + crumbs * rim * 1.8


def hour(i):
    font = ImageFont.truetype(str(HERE / "../fonts/GoogleSansFlex-Title.ttf"), 51 * BY)
    side = PIECE * 2 * BY
    one = Image.new("L", (side, side))
    ImageDraw.Draw(one).text((side / 2, side / 2), str(i), 255, font, "mm", stroke_width=BY // 2)
    one = one.rotate(-i * 30, Image.BICUBIC)
    out = np.zeros((N, N), np.float32)
    cx, cy = (W / 2 + FAR * np.sin(i * np.pi / 6)) * BY, (W / 2 - FAR * np.cos(i * np.pi / 6)) * BY
    x0, y0 = int(round(cx - side / 2)), int(round(cy - side / 2))
    a = np.asarray(one, np.float32) / 255
    sx, sy = max(0, -x0), max(0, -y0)
    ex, ey = min(side, N - x0), min(side, N - y0)
    out[y0 + sy : y0 + ey, x0 + sx : x0 + ex] = a[sy:ey, sx:ex]
    return out


# Where the rake goes.
tilled = np.clip((r - FIRST + 5) / 3, 0, 1) * np.clip((LAST + 6 - r) / 3, 0, 1)


def raked():
    # No hand is that steady, and teeth drag crumbs along.
    way = np.arctan2(y, x)
    wobble = 0.35 * noise(9) + 0.25 * np.sin(way * 5 + r / 30)
    at = (r + wobble - FIRST) / GAP
    tooth = np.abs(at - np.round(at)) * GAP
    groove = -1.9 * np.exp(-((tooth / 1.9) ** 2)) + 1.15 * np.exp(-(((tooth - 3.9) / 1.35) ** 2))
    return (groove + crumbs * 0.5 * np.exp(-(((tooth - 3.9) / 1.6) ** 2))) * tilled


def save(name, a):
    Image.fromarray(a * 17).save(HERE / f"{name}.png", optimize=True)


plain = shades(ground)
save("sand", plain)
save("sand-raked", shades(ground * (1 - 0.3 * tilled) + raked()))
stamps = sum(hour(i) for i in range(1, 13))
all_hours = shades(ground + pressed(stamps, 3.1), 0.2 * blur(stamps, 0.8))
save("sand-hours", all_hours)
