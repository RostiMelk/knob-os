import { type CSSProperties, useState } from "react";

declare module "react" {
  interface CSSProperties {
    "--light"?: string;
  }
}

/** Enough of a picture to know its color by. */
const SIDE = 24;
const HUES = 12;
/** A screen without a color of its own gives off this. */
const GRAY = "rgb(122 122 130)";
/** How bright the brightest channel gets, so that every light is about as strong. */
const BRIGHT = 225;
/** How much further from gray it is than the picture. Dark screens hardly have a color otherwise. */
const VIVID = 1.3;

const few = new OffscreenCanvas(SIDE, SIDE).getContext("2d", { willReadFrequently: true });

/** The color a round picture gives off: the most vivid one there's a good amount of. Like `tint` in `crates/shell/src/color.rs`. */
export function lightOf(picture: CanvasImageSource): string {
  if (!few) return GRAY;
  few.clearRect(0, 0, SIDE, SIDE);
  few.drawImage(picture, 0, 0, SIDE, SIDE);
  const { data } = few.getImageData(0, 0, SIDE, SIDE);
  const sums = Array.from({ length: HUES }, () => [0, 0, 0, 0] as [number, number, number, number]);
  for (let i = 0; i < data.length; i += 4) {
    const [r = 0, g = 0, b = 0, a = 0] = data.subarray(i, i + 4);
    const [x, y] = [((i / 4) % SIDE) - SIDE / 2 + 0.5, Math.floor(i / 4 / SIDE) - SIDE / 2 + 0.5];
    if (a < 128 || Math.hypot(x, y) > SIDE / 2) continue;
    const most = Math.max(r, g, b);
    const vivid = most - Math.min(r, g, b);
    if (vivid < 12) continue;
    const hue = most === r ? (g - b) / vivid + 6 : most === g ? (b - r) / vivid + 2 : (r - g) / vivid + 4;
    const sum = sums[Math.round((hue * HUES) / 6) % HUES]!;
    [r, g, b, 1].forEach((v, k) => (sum[k]! += v * vivid));
  }
  const [r, g, b, weight] = sums.reduce((best, sum) => (sum[3] > best[3] ? sum : best));
  if (weight < SIDE * SIDE * 3) return GRAY;
  const most = Math.max(r, g, b);
  const light = (v: number) => Math.max(0, BRIGHT * (1 - (1 - v / most) * VIVID));
  // Coarse, so that what moves on a screen doesn't count as a change.
  return `rgb(${[r, g, b].map((v) => Math.round(light(v) / 8) * 8).join(" ")})`;
}

/** How often to see what color a screen is, in ms. */
const LOOK = 250;

/** Tells whenever what it gives off changes, until stopped. */
export function watchLight(screen: HTMLCanvasElement, tell: (color: string) => void): () => void {
  let last: string;
  const look = setInterval(() => {
    if (document.hidden) return;
    const color = lightOf(screen);
    if (color !== last) tell((last = color));
  }, LOOK);
  return () => clearInterval(look);
}

/** What several screens give off, by any name, and how each tells. */
export function useLights(): [(of: string) => CSSProperties, (of: string, color: string) => void] {
  const [all, setAll] = useState<Record<string, string>>({});
  return [(of) => ({ "--light": all[of] }), (of, color) => setAll((was) => ({ ...was, [of]: color }))];
}
