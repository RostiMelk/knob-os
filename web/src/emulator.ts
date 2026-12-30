import wasmUrl from "./knob.wasm?url";

interface Exports {
  memory: WebAssembly.Memory;
  knob_frame(ms: number): number;
  knob_render(tile: number): number;
  knob_buffer(tile: number): number;
  knob_start(data: number, apps: number, calm: boolean, app: number): void;
  knob_turn(by: number): void;
  knob_down(x: number, y: number): void;
  knob_move(x: number, y: number): void;
  knob_up(): void;
  knob_install(apps: number): void;
  knob_open(app: number): void;
  knob_calm(on: boolean): void;
  knob_list(): number;
  knob_stations(): void;
  knob_view(): number;
  knob_scene(name: number, ms: number): number;
}

/** In the order of `shell::View`. */
const VIEWS = ["app", "launcher", "speakers", "songs", "timer", "setup", "idle"] as const;
export type View = (typeof VIEWS)[number];

/** The first of `demo::Data`: a home where everything works. */
const HOME = 0;
/** Not a number any app has, so the first of those installed. */
const FIRST = -1;

const compiled = fetch(wasmUrl).then((r) => r.arrayBuffer()).then((b) => WebAssembly.compile(b));

/** From the panel's RGB565, high byte first, to a canvas pixel. */
const colors = Uint32Array.from({ length: 65536 }, (_, c) => {
  const v = ((c & 255) << 8) | (c >> 8);
  const channel = (bits: number, most: number) => Math.round((bits * 255) / most);
  const [r, g, b] = [channel(v >> 11, 31), channel((v >> 5) & 63, 63), channel(v & 31, 31)];
  return (255 << 24) | (b << 16) | (g << 8) | r;
});

const pixels = (memory: WebAssembly.Memory, at: number, width: number, height: number) => {
  const image = new ImageData(width, height);
  const from = new Uint16Array(memory.buffer, at, width * height);
  new Uint32Array(image.data.buffer).set(Uint32Array.from(from, (c) => colors[c] ?? 0));
  return image;
};

/** The screen as one of `crates/image/src/scenarios.rs` leaves it after `ms`. */
export async function scene(name: string, ms: number): Promise<ImageData> {
  const knob = (await WebAssembly.instantiate(await compiled)).exports as unknown as Exports;
  const bytes = new TextEncoder().encode(name);
  new Uint8Array(knob.memory.buffer, knob.knob_buffer(0)).set(bytes);
  const at = knob.knob_scene(bytes.length, ms);
  if (!at) throw new Error(`There is no scenario called ${name}`);
  return pixels(knob.memory, at, 360, 360);
}

/** One knob: the firmware's own interface code, drawing into a canvas. */
export class Emulator {
  private readonly started = performance.now();
  private frame = 0;

  private constructor(private readonly knob: Exports) {}

  static async start(modules: number, calm: boolean): Promise<Emulator> {
    const instance = await WebAssembly.instantiate(await compiled);
    const knob = instance.exports as unknown as Exports;
    knob.knob_start(HOME, modules, calm, FIRST);
    return new Emulator(knob);
  }

  run(screen: CanvasRenderingContext2D) {
    const next = () => {
      this.draw(screen);
      this.frame = requestAnimationFrame(next);
    };
    this.frame = requestAnimationFrame(next);
  }

  stop() {
    cancelAnimationFrame(this.frame);
  }

  private draw(screen: CanvasRenderingContext2D) {
    const k = this.knob;
    const tiles = k.knob_frame(performance.now() - this.started);
    for (let i = 0; i < tiles; i++) {
      const [x0 = 0, y0 = 0, x1 = 0, y1 = 0] = new Int32Array(k.memory.buffer, k.knob_render(i), 4);
      screen.putImageData(pixels(k.memory, k.knob_buffer(i), x1 - x0, y1 - y0), x0, y0);
    }
  }

  turn(by: number) {
    this.knob.knob_turn(by);
  }

  down(x: number, y: number) {
    this.knob.knob_down(x, y);
  }

  move(x: number, y: number) {
    this.knob.knob_move(x, y);
  }

  up() {
    this.knob.knob_up();
  }

  install(modules: number) {
    this.knob.knob_install(modules);
  }

  /** As `pack` in `stations.ts` made them. */
  stations(list: Uint8Array) {
    new Uint8Array(this.knob.memory.buffer, this.knob.knob_list(), list.length).set(list);
    this.knob.knob_stations();
  }

  open(app: number) {
    this.knob.knob_open(app);
  }

  view(): View {
    return VIEWS[this.knob.knob_view()] ?? "app";
  }

  calm(on: boolean) {
    this.knob.knob_calm(on);
  }
}
