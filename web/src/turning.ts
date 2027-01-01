import { useEffect, useRef } from "react";

export interface Turning {
  /** Turns it by whole clicks. */
  turn(by: number): void;
  /** Stops whatever is turning it. */
  grab(): void;
  /** Turns it by degrees, there and then. */
  rotate(degrees: number): void;
  /** Lets go of it at this many degrees per ms. It comes to rest in a click. */
  release(speed: number): void;
}

/** How long a flick takes to lose most of its speed, in ms. */
const COAST = 160;

interface Props {
  /** Degrees between two clicks. */
  detent: number;
  /** How long what's drawn takes to get most of the way to where it was turned, in ms. */
  catchUp: number;
  draw: (degrees: number) => void;
  click: (by: number) => void;
}

const calm = () => matchMedia("(prefers-reduced-motion: reduce)").matches;

/** Something that turns in clicks, and glides to a stop. */
export function useTurning(props: Props): Turning {
  const now = useRef(props);
  now.current = props;
  const { detent } = props;
  /** Degrees: where it's heading, and where it's drawn. */
  const angle = useRef(0);
  const drawn = useRef(0);
  const frame = useRef(0);
  /** The part of a click it has turned so far. */
  const clicks = useRef(0);

  const draw = (degrees: number) => {
    drawn.current = degrees;
    now.current.draw(degrees);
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
    if (calm()) return draw(angle.current);
    let last = performance.now();
    const step = (at: number) => {
      const left = (angle.current - drawn.current) * Math.exp(-Math.max(0, at - last) / now.current.catchUp);
      last = at;
      if (Math.abs(left) < 0.1) return draw(angle.current);
      draw(angle.current - left);
      frame.current = requestAnimationFrame(step);
    };
    frame.current = requestAnimationFrame(step);
  };

  const turn = (by: number) => {
    now.current.click(by);
    angle.current = (Math.round(angle.current / detent) + by) * detent;
    glide();
  };

  const grab = () => {
    cancelAnimationFrame(frame.current);
    angle.current = drawn.current;
    clicks.current = 0;
  };

  const rotate = (degrees: number) => {
    angle.current += degrees;
    draw(angle.current);
    clicks.current += degrees / detent;
    const by = Math.trunc(clicks.current);
    clicks.current -= by;
    if (by) now.current.click(by);
  };

  const settle = () => {
    const by = Math.round(clicks.current);
    clicks.current = 0;
    if (by) now.current.click(by);
    angle.current = Math.round(angle.current / detent) * detent;
    glide();
  };

  const release = (speed: number) => {
    if (calm()) return settle();
    let last = performance.now();
    let v = Math.max(-1, Math.min(1, speed));
    const step = (at: number) => {
      if (Math.abs(v) < 0.04) return settle();
      const dt = Math.max(0, at - last);
      last = at;
      rotate(v * dt);
      v *= Math.exp(-dt / COAST);
      frame.current = requestAnimationFrame(step);
    };
    frame.current = requestAnimationFrame(step);
  };

  return { turn, grab, rotate, release };
}
