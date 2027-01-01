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
  knob_play(ms: number, hands: boolean): number;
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

const fresh = async () => (await WebAssembly.instantiate(await compiled)).exports as unknown as Exports;

/** The firmware's own interface code, drawing into a canvas. */
abstract class Running {
  private frame = 0;

  protected constructor(protected readonly knob: Exports) {}

  /** Works out the next frame, and returns how many tiles it has. */
  protected abstract next(now: number): number;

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
    const tiles = this.next(performance.now());
    for (let i = 0; i < tiles; i++) {
      const [x0 = 0, y0 = 0, x1 = 0, y1 = 0] = new Int32Array(k.memory.buffer, k.knob_render(i), 4);
      screen.putImageData(pixels(k.memory, k.knob_buffer(i), x1 - x0, y1 - y0), x0, y0);
    }
  }

}

/** One of `crates/image/src/scenarios.rs`. */
export class Scene extends Running {
  private last = 0;

  private constructor(
    knob: Exports,
    /** The screen as it is to begin with. */
    readonly image: ImageData,
    private at: number,
    private readonly hands: boolean,
  ) {
    super(knob);
  }

  /** As it is after `ms`. `run` goes on from there, with `hands` the way the scenario does. */
  static async open(name: string, ms: number, hands = false): Promise<Scene> {
    const knob = await fresh();
    const bytes = new TextEncoder().encode(name);
    new Uint8Array(knob.memory.buffer, knob.knob_buffer(0)).set(bytes);
    const at = knob.knob_scene(bytes.length, ms);
    if (!at) throw new Error(`There is no scenario called ${name}`);
    return new Scene(knob, pixels(knob.memory, at, 360, 360), ms, hands);
  }

  /** It waits while nobody runs it. */
  protected next(now: number) {
    this.at += Math.min(now - this.last, 50);
    this.last = now;
    return this.knob.knob_play(this.at, this.hands);
  }
}

/** One that does what people do to it. */
export class Emulator extends Running {
  private readonly started = performance.now();

  static async start(modules: number, calm: boolean): Promise<Emulator> {
    const knob = await fresh();
    knob.knob_start(HOME, modules, calm, FIRST);
    return new Emulator(knob);
  }

  protected next(now: number) {
    return this.knob.knob_frame(now - this.started);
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
