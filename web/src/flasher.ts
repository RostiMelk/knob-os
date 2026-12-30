import { ESPLoader, Transport } from "esptool-js";

/** Next to the page: see `.github/workflows/page.yml`. */
const FILES = "firmware/";

/** From `crates/knob/bootloader/partitions.csv` and `crates/knob/src/store.rs`. */
const BOOTLOADER = 0x0;
const LAYOUT = 0x8000;
const RADIO_SETTINGS = { at: 0x9000, size: 0x6000 };
/** Which of the two slots starts. Blank means the first. */
const STARTS = { at: 0xf000, size: 0x2000 };
const FIRST_SLOT = 0x20000;
const CHOSEN = 0xfef000;
const SETTINGS = { at: 0xff0000, size: 0x10000 };

/** Who made the USB part of each of the knob's two chips. Which one the cable reaches depends on which way up the plug is. */
const MAIN_CHIP = 0x303a;
const OTHER_CHIP = 0x1a86;
const SPEED = 921600;

export const supported = "serial" in navigator;

/** What went wrong, in words for whoever is installing. */
export class Problem extends Error {}

const blank = ({ at, size }: { at: number; size: number }) => ({ address: at, data: new Uint8Array(size).fill(0xff) });
const same = (a: Uint8Array, b: Uint8Array) => a.every((v, i) => v === b[i]);

async function file(name: string): Promise<Uint8Array> {
  const got = await fetch(FILES + name).catch(() => undefined);
  if (!got?.ok) throw new Problem("Couldn’t download the firmware. Try again in a while.");
  return new Uint8Array(await got.arrayBuffer());
}

/** What the knob reads when it starts, a line each. Settings go by `app.key`. */
const chosen = (apps: string[], settings: Record<string, string>) =>
  [["apps", apps.join(",")], ...Object.entries(settings)].map(([key, value]) => `${key}=${value}\n`).join("");

export interface Choice {
  apps: string[];
  settings: Record<string, string>;
}

export type Plugged = { port: SerialPort; flipped: boolean };

/** Tells what's plugged in, now and whenever that changes. The browser only lets it see what someone once chose with `choose`. */
export function watch(tell: (plugged: Plugged | undefined) => void): () => void {
  if (!supported) return () => {};
  const look = async () => {
    const ports = (await navigator.serial.getPorts()).filter((p) => p.connected !== false);
    const by = (maker: number) => ports.find((p) => p.getInfo().usbVendorId === maker);
    const [main, other] = [by(MAIN_CHIP), by(OTHER_CHIP)];
    tell(main ? { port: main, flipped: false } : other && { port: other, flipped: true });
  };
  const changed = () => void look();
  navigator.serial.addEventListener("connect", changed);
  navigator.serial.addEventListener("disconnect", changed);
  changed();
  return () => {
    navigator.serial.removeEventListener("connect", changed);
    navigator.serial.removeEventListener("disconnect", changed);
  };
}

/** Has to be called from a click: the browser asks which device to use. Nothing if none was chosen. */
export async function choose(): Promise<Plugged | undefined> {
  const filters = [MAIN_CHIP, OTHER_CHIP].map((usbVendorId) => ({ usbVendorId }));
  const port = await navigator.serial.requestPort({ filters }).catch(() => undefined);
  return port && { port, flipped: port.getInfo().usbVendorId === OTHER_CHIP };
}

export async function install(port: SerialPort, choice: Choice, progress: (part: number) => void): Promise<void> {
  const [bootloader, layout, firmware] = await Promise.all(
    ["bootloader.bin", "partitions.bin", "knob.bin"].map(file) as [Promise<Uint8Array>, Promise<Uint8Array>, Promise<Uint8Array>],
  );
  await flash(port, { bootloader, layout, firmware }, choice, progress);
}

export interface Files {
  bootloader: Uint8Array;
  layout: Uint8Array;
  firmware: Uint8Array;
}

export async function flash(port: SerialPort, files: Files, { apps, settings }: Choice, progress: (part: number) => void) {
  const transport = new Transport(port);
  try {
    const loader = new ESPLoader({ transport, baudrate: SPEED });
    const chip = await loader.main().catch(() => {
      throw new Problem("The knob didn’t answer. Unplug it, plug it in again and retry.");
    });
    if (!chip.includes("ESP32-S3")) {
      throw new Problem("That’s the knob’s other chip. Turn the plug over at the knob and try again.");
    }
    // Something else's settings make no sense to it. Its own, and the radio's, stay.
    const known = same(files.layout, await loader.readFlash(LAYOUT, files.layout.length));
    const parts = [
      { address: BOOTLOADER, data: files.bootloader },
      { address: LAYOUT, data: files.layout },
      ...(known ? [] : [blank(RADIO_SETTINGS), blank(SETTINGS)]),
      { address: CHOSEN, data: new TextEncoder().encode(chosen(apps, settings)) },
      { address: FIRST_SLOT, data: files.firmware },
      // Last: until then, a knob that uses its other slot can still start.
      blank(STARTS),
    ];
    const total = parts.reduce((sum, p) => sum + p.data.length, 0);
    const before = parts.map((_, i) => parts.slice(0, i).reduce((sum, p) => sum + p.data.length, 0));
    await loader.writeFlash({
      fileArray: parts,
      flashMode: "keep",
      flashFreq: "keep",
      flashSize: "keep",
      eraseAll: false,
      compress: true,
      reportProgress: (i, written, size) =>
        progress(((before[i] ?? 0) + (written / size) * (parts[i]?.data.length ?? 0)) / total),
    });
    await loader.after("hard_reset");
  } finally {
    await transport.disconnect().catch(() => {});
  }
}
