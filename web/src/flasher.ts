import { ESPLoader, Transport } from "esptool-js";

/** Next to the page: see `.github/workflows/page.yml`. */
const FILES = "firmware/";

/** From `crates/knob/bootloader/partitions.csv`. */
const BOOTLOADER = 0x0;
const LAYOUT = 0x8000;
const RADIO_SETTINGS = { at: 0x9000, size: 0x6000 };
/** Which of the two slots starts. Blank means the first. */
const STARTS = { at: 0xf000, size: 0x2000 };
const FIRST_SLOT = 0x20000;
/** How large the firmware can be, in bytes. */
export const SLOT = 0x380000;
/** `size` is that of the lines the list starts with. */
const STATIONS = { at: 0xf00000, size: 0x2000 };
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
  if (!got?.ok) throw new Problem("Couldn’t download the software. Check your internet connection and try again.");
  return new Uint8Array(await got.arrayBuffer());
}

/** How large it is, in bytes. The page can be somewhere without firmware. */
export const firmwareSize = () =>
  file("knob.size").then((text) => Number(new TextDecoder().decode(text)) || undefined, () => undefined);

/** What the knob reads when it starts, a line each. Settings go by `app.key`. */
const chosen = (apps: string[], settings: Record<string, string>) =>
  [["apps", apps.join(",")], ...Object.entries(settings)].map(([key, value]) => `${key}=${value}\n`).join("");

export interface Choice {
  apps: string[];
  settings: Record<string, string>;
  /** As `pack` in `stations.ts` made them, if someone chose any. */
  stations?: Uint8Array;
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

export async function install(port: SerialPort, { apps, settings, stations }: Choice, progress: (part: number) => void): Promise<void> {
  const [bootloader, layout, firmware] = await Promise.all(
    ["bootloader.bin", "partitions.bin", "knob.bin"].map(file) as [Promise<Uint8Array>, Promise<Uint8Array>, Promise<Uint8Array>],
  );
  const transport = new Transport(port);
  try {
    const loader = new ESPLoader({ transport, baudrate: SPEED });
    const chip = await loader.main().catch(() => {
      throw new Problem("The knob didn’t respond. Unplug it, plug it back in and try again.");
    });
    if (!chip.includes("ESP32-S3")) {
      throw new Problem("The cable is connected to the knob’s other chip. Flip the plug at the knob and try again.");
    }
    // Something else's settings make no sense to it. Its own, and the radio's, stay.
    const known = same(layout, await loader.readFlash(LAYOUT, layout.length));
    const parts = [
      { address: BOOTLOADER, data: bootloader },
      { address: LAYOUT, data: layout },
      ...(known ? [] : [blank(RADIO_SETTINGS), blank(SETTINGS)]),
      ...(stations ? [{ address: STATIONS.at, data: stations }] : known ? [] : [blank(STATIONS)]),
      { address: CHOSEN, data: new TextEncoder().encode(chosen(apps, settings)) },
      { address: FIRST_SLOT, data: firmware },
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
