import { type PointerEvent, type Ref, type RefObject, useEffect, useImperativeHandle, useRef } from "react";

import { Emulator, type View } from "./emulator";
import { Ring, type RingHandle } from "./Ring";

export type Gesture = "turn" | "tap" | "hold" | "up" | "down";

export interface KnobHandle {
  /** Turns it by whole clicks. */
  turn(by: number): void;
  /** Stops whatever is turning it. */
  grab(): void;
  /** Turns it by degrees, there and then. */
  rotate(degrees: number): void;
  /** Lets go of it at this many degrees per ms. It comes to rest in a click. */
  release(speed: number): void;
  /** A fingertip does this to it. Done when it's gone, or when someone cuts in. */
  show(gesture: Gesture): Promise<void>;
  view(): View;
  open(app: number): void;
}

const TAP = 60;
/** Longer than `HOLD_MS` in `crates/shell/src/touch.rs`. */
const HOLD = 520;

/** Degrees between two clicks of the knob. */
export const DETENT = 15;

/** What the fingertip does: how long, when it's down, and where it is
 * from the middle, with the knob's radius being 100. */
const SHOWS: Record<Gesture, { ms: number; down: [number, number]; at: (t: number) => [number, number] }> = {
  turn: { ms: 1500, down: [0.15, 0.85], at: (t) => [91 * Math.sin(sweep(t)), -91 * Math.cos(sweep(t))] },
  tap: { ms: 560, down: [0.5, 0.66], at: () => [0, 0] },
  hold: { ms: 1100, down: [0.2, 0.8], at: () => [0, 0] },
  up: { ms: 1000, down: [0.25, 0.75], at: (t) => [0, 38 - 76 * t] },
  down: { ms: 1000, down: [0.25, 0.75], at: (t) => [0, 76 * t - 38] },
};
/** Radians from the top: four clicks, centered on it. */
const sweep = (t: number) => ((t - 0.5) * 4 * DETENT * Math.PI) / 180;
const smooth = (t: number) => t * t * (3 - 2 * t);
const WHEEL = 40;
/** How long the drawn ring takes to get most of the way to where it was turned, in ms. */
const CATCH_UP = 35;
/** How long a flick takes to lose most of its speed, in ms. */
const COAST = 160;

interface Props {
  ref: Ref<KnobHandle>;
  modules: number;
  /** What the radio plays, if not what it comes with. */
  stations?: Uint8Array;
  /** Something else that turns along. */
  wheel: RefObject<RingHandle | null>;
}

export function Knob({ ref, modules, stations, wheel }: Props) {
  const whole = useRef<HTMLDivElement>(null);
  const ring = useRef<RingHandle>(null);
  const glass = useRef<HTMLCanvasElement>(null);
  const emulator = useRef<Emulator>(null);
  /** Degrees: where the ring is heading, and where it's drawn. */
  const angle = useRef(0);
  const drawn = useRef(0);
  const frame = useRef(0);
  /** Where the finger on the ring is, in degrees. */
  const held = useRef<number>(null);
  /** The part of a click it has turned so far. */
  const clicks = useRef(0);
  const finger = useRef<HTMLDivElement>(null);
  const cutIn = useRef<() => void>(null);
  const touching = useRef(false);
  const latest = useRef({ modules, stations });
  latest.current = { modules, stations };

  useEffect(() => {
    let gone = false;
    const calm = matchMedia("(prefers-reduced-motion: reduce)");
    const follow = () => emulator.current?.calm(calm.matches);
    calm.addEventListener("change", follow);
    void Emulator.start(latest.current.modules, calm.matches).then((e) => {
      const screen = glass.current?.getContext("2d", { alpha: false });
      if (gone || !screen) return;
      emulator.current = e;
      // It may have changed while this one was starting.
      e.install(latest.current.modules);
      if (latest.current.stations) e.stations(latest.current.stations);
      follow();
      e.run(screen);
    });
    return () => {
      gone = true;
      cutIn.current?.();
      calm.removeEventListener("change", follow);
      emulator.current?.stop();
      emulator.current = null;
    };
  }, []);

  useEffect(() => emulator.current?.install(modules), [modules]);
  useEffect(() => {
    if (stations) emulator.current?.stations(stations);
  }, [stations]);

  const draw = (degrees: number) => {
    drawn.current = degrees;
    ring.current?.face(degrees);
    wheel.current?.face(degrees);
  };

  useEffect(() => {
    draw(angle.current);
    return () => cancelAnimationFrame(frame.current);
  }, []);

  /**
   * The screen answers at once, but the ring glides: its facets are alike, so
   * a jump of one click would look like a small step backwards.
   */
  const glide = () => {
    cancelAnimationFrame(frame.current);
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) return draw(angle.current);
    let last = performance.now();
    const step = (now: number) => {
      const left = (angle.current - drawn.current) * Math.exp(-Math.max(0, now - last) / CATCH_UP);
      last = now;
      if (Math.abs(left) < 0.1) return draw(angle.current);
      draw(angle.current - left);
      frame.current = requestAnimationFrame(step);
    };
    frame.current = requestAnimationFrame(step);
  };

  const turn = (by: number) => {
    if (by === 0) return;
    cutIn.current?.();
    emulator.current?.turn(by);
    angle.current = (Math.round(angle.current / DETENT) + by) * DETENT;
    glide();
  };

  const stop = () => {
    cancelAnimationFrame(frame.current);
    angle.current = drawn.current;
  };

  const grab = () => {
    cutIn.current?.();
    stop();
    clicks.current = 0;
  };

  const rotate = (degrees: number) => {
    angle.current += degrees;
    draw(angle.current);
    clicks.current += degrees / DETENT;
    const by = Math.trunc(clicks.current);
    clicks.current -= by;
    if (by) emulator.current?.turn(by);
  };

  const settle = () => {
    const by = Math.round(clicks.current);
    clicks.current = 0;
    if (by) emulator.current?.turn(by);
    angle.current = Math.round(angle.current / DETENT) * DETENT;
    glide();
  };

  const release = (speed: number) => {
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) return settle();
    let last = performance.now();
    let v = Math.max(-1, Math.min(1, speed));
    const step = (now: number) => {
      if (Math.abs(v) < 0.04) return settle();
      const dt = Math.max(0, now - last);
      last = now;
      rotate(v * dt);
      v *= Math.exp(-dt / COAST);
      frame.current = requestAnimationFrame(step);
    };
    frame.current = requestAnimationFrame(step);
  };

  const show = (gesture: Gesture) =>
    new Promise<void>((done) => {
      grab();
      const e = emulator.current;
      const tip = finger.current;
      if (!e || !tip || touching.current) return done();
      const { ms, down, at } = SHOWS[gesture];
      const calm = matchMedia("(prefers-reduced-motion: reduce)").matches;
      const onGlass = gesture !== "turn";
      const start = performance.now();
      const scale = whole.current && glass.current ? whole.current.offsetWidth / glass.current.offsetWidth : 1;
      let pressed = false;
      let moved = 0;
      let next = 0;

      const end = () => {
        cancelAnimationFrame(next);
        if (pressed && onGlass) {
          e.up();
          touching.current = false;
        }
        tip.style.opacity = "0";
        cutIn.current = null;
        if (!onGlass) settle();
        done();
      };
      const step = (now: number) => {
        const t = Math.min(1, Math.max(0, now - start) / ms);
        const along = smooth(Math.min(1, Math.max(0, (t - down[0]) / (down[1] - down[0]))));
        const [x, y] = at(along);
        const px: [number, number] = [180 + x * 1.8 * scale, 180 + y * 1.8 * scale];
        const away = Math.max(0, (down[0] - t) / down[0], (t - down[1]) / (1 - down[1]));
        if (!calm) {
          tip.style.opacity = String(1 - away);
          // In its own size, a tenth of the knob.
          tip.style.transform = `translate(${x * 5}%, ${y * 5}%) scale(${0.86 + away * 0.5})`;
        }
        const touches = t >= down[0] && t < down[1];
        if (onGlass && touches !== pressed) {
          touching.current = touches;
          if (touches) e.down(...px);
          else {
            e.move(...px);
            e.up();
          }
        } else if (onGlass && touches) {
          e.move(...px);
        } else if (!onGlass) {
          rotate((along - moved) * 4 * DETENT);
          moved = along;
        }
        pressed = touches;
        if (t === 1) end();
        else next = requestAnimationFrame(step);
      };
      cutIn.current = end;
      next = requestAnimationFrame(step);
    });

  const press = (ms: number) => {
    const e = emulator.current;
    if (touching.current || !e) return;
    touching.current = true;
    e.down(180, 180);
    setTimeout(() => {
      e.up();
      touching.current = false;
    }, ms);
  };

  useImperativeHandle(ref, () => ({
    turn,
    grab,
    rotate,
    release,
    show,
    view: () => emulator.current?.view() ?? "app",
    open: (app) => {
      emulator.current?.install(latest.current.modules | (1 << app));
      emulator.current?.open(app);
    },
  }));

  useEffect(() => {
    const el = whole.current;
    if (!el) return;
    let scrolled = 0;
    // React's own wheel handler can't stop the page from scrolling.
    const wheel = (e: WheelEvent) => {
      e.preventDefault();
      scrolled += e.deltaMode ? e.deltaY * WHEEL : e.deltaY;
      const by = Math.trunc(scrolled / WHEEL);
      scrolled -= by * WHEEL;
      turn(Math.max(-4, Math.min(4, by)));
    };
    el.addEventListener("wheel", wheel, { passive: false });
    return () => el.removeEventListener("wheel", wheel);
  });

  const direction = (e: PointerEvent) => {
    const r = e.currentTarget.parentElement!.getBoundingClientRect();
    return (Math.atan2(e.clientY - r.top - r.height / 2, e.clientX - r.left - r.width / 2) * 180) / Math.PI;
  };

  const place = (e: PointerEvent): [number, number] => {
    const r = e.currentTarget.getBoundingClientRect();
    const at = (v: number, from: number, size: number) => Math.round(((v - from) * 360) / size);
    return [at(e.clientX, r.left, r.width), at(e.clientY, r.top, r.height)];
  };

  const keys: Record<string, () => void> = {
    ArrowLeft: () => turn(-1),
    ArrowDown: () => turn(-1),
    ArrowRight: () => turn(1),
    ArrowUp: () => turn(1),
    Enter: () => press(TAP),
    " ": () => press(HOLD),
  };

  return (
    <div
      ref={whole}
      className="knob"
      tabIndex={0}
      role="group"
      aria-label="Knob. Arrow keys turn it, Enter taps, Space holds it."
      onKeyDown={(e) => {
        const act = keys[e.key];
        if (act) {
          e.preventDefault();
          act();
        }
      }}
    >
      <Ring ref={ring} />
      <div
        className="knob-grip"
        onPointerDown={(e) => {
          e.currentTarget.setPointerCapture(e.pointerId);
          grab();
          held.current = direction(e);
        }}
        onPointerMove={(e) => {
          if (held.current === null) return;
          const at = direction(e);
          rotate(((at - held.current + 540) % 360) - 180);
          held.current = at;
        }}
        onLostPointerCapture={() => {
          held.current = null;
          release(0);
        }}
      />
      <canvas
        ref={glass}
        className="knob-glass"
        width={360}
        height={360}
        onPointerDown={(e) => {
          if (e.button) return;
          cutIn.current?.();
          if (touching.current) return;
          e.currentTarget.setPointerCapture(e.pointerId);
          touching.current = true;
          emulator.current?.down(...place(e));
        }}
        onPointerMove={(e) => {
          if (e.currentTarget.hasPointerCapture(e.pointerId)) emulator.current?.move(...place(e));
        }}
        onLostPointerCapture={() => {
          emulator.current?.up();
          touching.current = false;
        }}
        onContextMenu={(e) => e.preventDefault()}
      />
      <div ref={finger} className="fingertip" aria-hidden />
    </div>
  );
}
