"""Soft, blurry colors for the sounds of Ambiance: python3 assets/sounds/draw.py"""

from pathlib import Path

import numpy as np
from PIL import Image

N = 480
SAVED = 240

# Seed, colors from dark to light, how stretched it is each way, and turned how far.
SOUNDS = {
    "0-rain": (3, "0b1626 1f3a5a 5f86a8 c9d6df", (1.2, 0.5), 0.2),
    "1-waves": (8, "062a3a 0c5f73 3fb0b0 f2e3c6", (0.4, 1.6), 0.3),
    "2-surf": (17, "0a1420 23405c 7fa0b4 f1f4ef", (0.6, 1.4), -0.4),
    "3-stream": (5, "0d1f17 245140 6fa27c dfe8c8", (1.4, 0.7), 0.9),
    "4-wind": (12, "3c4a52 8b9a92 d6cfae f6efd9", (0.5, 1.3), -0.5),
    "5-fire": (21, "1a0508 7a1712 e65a1c ffc766", (0.9, 1.0), 0.1),
    "6-noise": (30, "140d0a 3e2618 8a5a3a d3a67c", (0.6, 1.1), 0.6),
}


def lumps(random, cells):
    few = random.standard_normal((cells + 3, cells + 3)).astype("f4")
    return np.asarray(Image.fromarray(few).resize((N, N), Image.BICUBIC))


def draw(seed, colors, stretch, turn):
    random = np.random.default_rng(seed)
    y, x = np.mgrid[0:N, 0:N] / N - 0.5
    c, s = np.cos(turn), np.sin(turn)
    u = (x * c + y * s) * stretch[0] + 0.1225 * lumps(random, 3)
    v = (-x * s + y * c) * stretch[1] + 0.1225 * lumps(random, 3)
    f = np.sin(u * 3.1 + lumps(random, 2) * 0.5) + np.cos(v * 4.3 + u * 1.7) + 0.35 * np.sin((u + v) * 5)
    f = (f - f.min()) / (f.max() - f.min())
    colors = np.array([list(bytes.fromhex(c)) for c in colors.split()]) / 255
    steps = np.linspace(0, 1, len(colors))
    image = np.stack([np.interp(f, steps, channel) for channel in colors.T], -1)
    image += random.standard_normal((N, N, 1)) * 0.022
    return Image.fromarray((image.clip(0, 1) * 255).astype("u1"))


for name, how in SOUNDS.items():
    small = draw(*how).resize((SAVED, SAVED), Image.LANCZOS)
    small.save(Path(__file__).with_name(f"{name}.png"), optimize=True)
