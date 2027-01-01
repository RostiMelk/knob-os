#!/usr/bin/env python3
"""Makes the pictures of the clocks that My Knob shows, and finds the color each
gives off, which lights the page. Needs Pillow with AVIF. Run `./sim.sh shots`
before, and `cargo run -p bake` afterwards."""

import colorsys
from pathlib import Path

from PIL import Image

HERE = Path(__file__).parent
SHOTS = HERE / "../../target/shots"
SIDE = 240
# In the order of `Watch::ALL`, and when there's the most to see of each.
FACES = {
    "Quarters": "idle-2496", "Track": "idle-track-2992", "Sunburst": "idle-sunburst-2992", "Contour": "idle-contour-2992",
    "Spotlight": "idle-spotlight-2992", "Bloom": "idle-bloom-2992", "Sand": "idle-sand-4992", "Bubble": "idle-bubble-2992",
    "Prism": "idle-prism-2992", "Glance": "idle-glance-2992",
}


def light(shot):
    """Like `lightOf` in web/src/light.ts."""
    few = shot.resize((24, 24))
    sums = [[0.0] * 4 for _ in range(12)]
    for i, (r, g, b) in enumerate(few.getdata()):
        vivid = max(r, g, b) - min(r, g, b)
        if vivid < 12 or (i % 24 - 11.5) ** 2 + (i // 24 - 11.5) ** 2 > 144:
            continue
        into = sums[round(colorsys.rgb_to_hsv(r, g, b)[0] * 12) % 12]
        for k, v in enumerate((r, g, b, 1)):
            into[k] += v * vivid
    *color, weight = max(sums, key=lambda s: s[3])
    if weight < 24 * 24 * 3:
        return "7a7a82"
    return "".join(f"{round(max(0, 225 * (1 - (1 - v / max(color)) * 1.3))):02x}" for v in color)


with open(HERE / "on-phone/lights.txt", "w") as lights:
    for name, shot in FACES.items():
        picture = Image.open(SHOTS / f"{shot}.png").convert("RGB")
        picture.resize((SIDE, SIDE), Image.LANCZOS).save(HERE / f"on-phone/{name.lower()}.avif", quality=45, speed=0)
        lights.write(f"{name} {light(picture)}\n")
