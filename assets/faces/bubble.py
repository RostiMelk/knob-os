#!/usr/bin/env python3
"""Draws the four fat numerals of Bubble, each where it is on the screen and
with room for the ones in front of it. Needs numpy, OpenCV and Pillow. Run
`cargo run -p bake` afterwards."""

from pathlib import Path

import cv2
import numpy as np
from PIL import Image, ImageDraw, ImageFont

HERE = Path(__file__).parent
W = 360
BY = 8
# How much is between two of them.
GAP = 7.5

font = ImageFont.truetype(str(HERE / "../fonts/GoogleSansFlex-Bubble.ttf"), 188 * BY)


def drawn(text, x, y, tight=0):
    """Around `x`, standing on `y`."""
    image = Image.new("L", (W * BY, W * BY))
    wide = [font.getlength(c) - tight * BY for c in text]
    at = x * BY - sum(wide) / 2
    for c, w in zip(text, wide):
        ImageDraw.Draw(image).text((at, y * BY), c, 255, font, "ls")
        at += w
    return np.asarray(image)


def grown(mask):
    r = int(GAP * BY)
    return cv2.dilate(mask, cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (2 * r + 1, 2 * r + 1)))


twelve = drawn("12", 178, 146, 12)
three, six, nine = drawn("3", 287, 241), drawn("6", 180, 342), drawn("9", 73, 241)
# It's behind the other two.
twelve = np.minimum(twelve, 255 - np.maximum(grown(three), grown(nine)))
# Nothing of it shows through the 3, and no thin ends are left.
twelve[129 * BY :, 255 * BY :] = 0
twelve = cv2.morphologyEx(twelve, cv2.MORPH_OPEN, cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (4 * BY + 1, 4 * BY + 1)))
for name, one in [("12", twelve), ("3", three), ("6", six), ("9", nine)]:
    small = cv2.resize(one, (W, W), interpolation=cv2.INTER_AREA)
    Image.fromarray(small).save(HERE / f"bubble-{name}.png", optimize=True)
