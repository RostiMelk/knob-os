import baked from "../../crates/shell/baked/stations.json";

export interface Station {
  name: string;
  url: string;
  /** A square `data:` picture. */
  logo: string;
  /** `rrggbb`, a dark shade of it for behind everything. */
  color: string;
}

/** What the knob comes with. */
export const COMES_WITH: Station[] = baked.stations;

/** From `crates/shell/src/stations.rs`, which reads what `pack` writes. */
export const MOST = 24;
const LINES = 8192;
const SIDE = 120;

const KEPT = "stations";

/** The list this browser had last time. Nothing if it was never changed. */
export function kept(): Station[] | undefined {
  try {
    const list: unknown = JSON.parse(localStorage.getItem(KEPT) ?? "null");
    return Array.isArray(list) && list.length > 0 ? (list as Station[]) : undefined;
  } catch {
    return undefined;
  }
}

export function keep(stations: Station[]) {
  try {
    localStorage.setItem(KEPT, JSON.stringify(stations));
  } catch {
    // Without room for it, it lasts as long as the page.
  }
}

/** Whoever has the same letters is the same station, however it's written. */
export const known = (name: string) => name.toLowerCase().replace(/[^\p{L}\p{N}]/gu, "");

/** With the letters the knob has. */
export const spell = (text: string) =>
  [...text.normalize("NFC").replace(/\s+/g, " ")]
    .map((c) => [c, c.normalize("NFD")[0] ?? ""].find((c) => /^[ -~]$/.test(c) || baked.letters.includes(c)) ?? "")
    .join("");

export const isUsual = (stations: Station[]) =>
  stations.length === COMES_WITH.length && stations.every((s, i) => s.url === COMES_WITH[i]?.url);

/** Whether it fits with the others in what the knob reads. */
export const fits = (stations: Station[]) => stations.length <= MOST && lines(stations).length < LINES;

const lines = (stations: Station[]) =>
  new TextEncoder().encode(
    stations.map((s) => `${s.name}\t${s.url}\t${s.color}\n`).join(""),
  );

/** The way the knob reads them. Blank for the ones it comes with. */
export async function pack(stations: Station[]): Promise<Uint8Array> {
  if (isUsual(stations)) return new Uint8Array(LINES).fill(0xff);
  const out = new Uint8Array(LINES + stations.length * SIDE * SIDE * 2).fill(0xff);
  out.set(lines(stations));
  const logos = await Promise.all(stations.map((s) => pixels(s.logo)));
  logos.forEach((logo, i) => out.set(logo, LINES + i * SIDE * SIDE * 2));
  return out;
}

/** RGB565, low byte first. */
async function pixels(logo: string): Promise<Uint8Array> {
  const image = new Image();
  image.src = logo;
  await image.decode();
  const { data } = sheet((to) => to.drawImage(image, 0, 0, SIDE, SIDE)).getImageData(0, 0, SIDE, SIDE);
  const out = new Uint8Array(SIDE * SIDE * 2);
  for (let i = 0; i < SIDE * SIDE; i++) {
    const at = (channel: number, most: number) => Math.round(((data[i * 4 + channel] ?? 0) * most) / 255);
    const color = (at(0, 31) << 11) | (at(1, 63) << 5) | at(2, 31);
    out[i * 2] = color & 255;
    out[i * 2 + 1] = color >> 8;
  }
  return out;
}

/** A logo's worth of canvas. */
export function sheet(draw: (to: CanvasRenderingContext2D) => void): CanvasRenderingContext2D {
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = SIDE;
  const to = canvas.getContext("2d", { willReadFrequently: true });
  if (!to) throw new Error("This browser has no canvas");
  to.imageSmoothingQuality = "high";
  draw(to);
  return to;
}
