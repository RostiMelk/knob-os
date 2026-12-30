import { type Found, picture } from "./directory";
import { COMES_WITH, known, sheet, type Station } from "./stations";

const SIDE = 120;
/** A picture with less than this across is a smudge on the knob. */
const LEAST = 48;

const dressed = new Map<string, Promise<Station>>();

/** Gives it a logo in the shape the others have. */
export function dress(found: Found): Promise<Station> {
  const known = dressed.get(found.url) ?? make(found);
  dressed.set(found.url, known);
  return known;
}

async function make({ name, url, favicon }: Found): Promise<Station> {
  // Ours are drawn for the knob.
  const ours = COMES_WITH.find((s) => known(s.name) === known(name));
  if (ours) return { ...ours, name, url };
  const drawn = (favicon && (await framed(favicon))) || lettered(name);
  return { name, url, logo: drawn.canvas.toDataURL("image/png"), color: shade(drawn) };
}

async function framed(favicon: string): Promise<CanvasRenderingContext2D | undefined> {
  const image = new Image();
  image.crossOrigin = "anonymous";
  image.src = picture(favicon, SIDE * 2);
  if (!(await image.decode().then(() => true, () => false))) return;
  const { naturalWidth: w, naturalHeight: h } = image;
  if (Math.max(w, h) < LEAST) return;
  // Small ones may grow a little.
  const scale = Math.min(SIDE / Math.max(w, h), 1.5);
  const whole = place(image, scale);
  const edge = edgeOf(whole.getImageData(0, 0, SIDE, SIDE), (w * scale) / 2, (h * scale) / 2);
  const ground = edge ?? (isLight(whole) ? "#161618" : "#ffffff");
  // Without an edge of its own it needs some room around it.
  const drawn = place(image, edge && scale < 1.5 ? scale : Math.min(scale, 88 / Math.max(w, h)), ground);
  return drawn;
}

const place = (image: HTMLImageElement, scale: number, ground?: string) =>
  sheet((to) => {
    if (ground) {
      to.fillStyle = ground;
      to.fillRect(0, 0, SIDE, SIDE);
    }
    const [w, h] = [image.naturalWidth * scale, image.naturalHeight * scale];
    to.drawImage(image, (SIDE - w) / 2, (SIDE - h) / 2, w, h);
  });

/** What color a picture has all around, if it's solid there. */
function edgeOf({ data }: ImageData, halfW: number, halfH: number): string | undefined {
  const inset = 2;
  const [x, y] = [halfW - inset, halfH - inset];
  const sum = [0, 0, 0];
  let n = 0;
  for (let i = 0; i < 32; i++) {
    const along = (i / 31) * 2 - 1;
    for (const [dx, dy] of [[along * x, -y], [along * x, y], [-x, along * y], [x, along * y]] as const) {
      const at = (Math.round(SIDE / 2 + dy - 0.5) * SIDE + Math.round(SIDE / 2 + dx - 0.5)) * 4;
      if ((data[at + 3] ?? 0) < 250) return;
      sum.forEach((v, c) => (sum[c] = v + (data[at + c] ?? 0)));
      n++;
    }
  }
  return `rgb(${sum.map((v) => Math.round(v / n)).join(" ")})`;
}

/** Whether what can be seen of it would get lost on white. */
function isLight(drawn: CanvasRenderingContext2D): boolean {
  let [light, all] = [0, 0];
  each(drawn, (r, g, b, a) => {
    all += a;
    light += ((r * 0.3 + g * 0.59 + b * 0.11) / 255) * a;
  });
  return light > all * 0.8;
}

function each(drawn: CanvasRenderingContext2D, look: (r: number, g: number, b: number, a: number) => void) {
  const { data } = drawn.getImageData(0, 0, SIDE, SIDE);
  for (let i = 0; i < data.length; i += 4) look(data[i] ?? 0, data[i + 1] ?? 0, data[i + 2] ?? 0, data[i + 3] ?? 0);
}

/** Its name, for one without a picture. */
function lettered(name: string): CanvasRenderingContext2D {
  const hue = [...known(name)].reduce((h, c) => (h * 31 + (c.codePointAt(0) ?? 0)) % 360, 7);
  const words = name.split(" ").filter((w) => /[\p{L}\p{N}]/u.test(w)).slice(0, 2);
  const text = words.length ? words : ["Radio"];
  return sheet((to) => {
    const ground = to.createLinearGradient(0, 0, SIDE, SIDE);
    ground.addColorStop(0, `hsl(${hue} 62% 52%)`);
    ground.addColorStop(1, `hsl(${(hue + 24) % 360} 66% 38%)`);
    to.fillStyle = ground;
    to.fillRect(0, 0, SIDE, SIDE);
    const font = (size: number) => (to.font = `700 ${size}px "Google Sans Flex Variable", sans-serif`);
    font(100);
    const widest = Math.max(...text.map((w) => to.measureText(w).width));
    const size = Math.min(text.length > 1 ? 34 : 48, (92 / widest) * 100);
    font(size);
    to.fillStyle = "#fff";
    to.textAlign = "center";
    to.textBaseline = "middle";
    text.forEach((w, i) => to.fillText(w, SIDE / 2, SIDE / 2 + (i - (text.length - 1) / 2) * size * 1.05 + size * 0.06));
  });
}

/** A dark shade of whatever color there's most of. */
function shade(drawn: CanvasRenderingContext2D): string {
  const parts = new Float64Array(24);
  let all = 0;
  each(drawn, (r, g, b) => {
    const [most, least] = [Math.max(r, g, b), Math.min(r, g, b)];
    const chroma = most - least;
    all += 255;
    if (chroma < 24) return;
    const sixth = most === r ? ((g - b) / chroma + 6) % 6 : most === g ? (b - r) / chroma + 2 : (r - g) / chroma + 4;
    const part = Math.floor(sixth * 4) % 24;
    parts[part] = (parts[part] ?? 0) + chroma;
  });
  const top = parts.indexOf(Math.max(...parts));
  if ((parts[top] ?? 0) < all * 0.03) return "1c1c1e";
  return hex((top + 0.5) * 15, 0.72, 0.09);
}

function hex(hue: number, s: number, l: number): string {
  const channel = (n: number) => {
    const k = (n + hue / 30) % 12;
    return Math.round((l - s * Math.min(l, 1 - l) * Math.max(-1, Math.min(k - 3, 9 - k, 1))) * 255);
  };
  return [0, 8, 4].map((n) => channel(n).toString(16).padStart(2, "0")).join("");
}
