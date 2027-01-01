import { type Ref, useImperativeHandle, useRef } from "react";

import { DETENT } from "./Knob";
import type { RingHandle } from "./Ring";
import type { Turning } from "./turning";

const WIDTH = 240;
const RADIUS = WIDTH / 2;
/** Degrees between two marks. Every third is a click. */
const STEP = DETENT / 3;
const MARKS = Array.from({ length: 180 / STEP + 3 }, (_, i) => (i - 1) * STEP - 90);
/** Pixels a finger can wander and still be tapping. */
const SLOP = 4;

const turned = (px: number) => (-px / RADIUS) * (180 / Math.PI);

interface Props {
  ref: Ref<RingHandle>;
  knob: () => Turning | null;
}

/**
 * The knob's edge, unrolled into a strip of marks. It moves like the bottom of
 * the ring does, so dragging left turns clockwise.
 */
export function Wheel({ ref, knob }: Props) {
  const marks = useRef<SVGGElement>(null);
  const drag = useRef<{ from: number; x: number; time: number; speed: number; far: boolean }>(null);
  const dragged = useRef(false);

  const place = (degrees: number) => {
    const g = marks.current;
    if (!g) return;
    const off = ((degrees % DETENT) + DETENT) % DETENT;
    [...g.children].forEach((line, i) => {
      const at = (MARKS[i] ?? 0) - (off % STEP);
      const near = Math.cos((at * Math.PI) / 180);
      const click = (Math.round((at + off) / STEP) % 3 + 3) % 3 === 0;
      line.setAttribute("transform", `translate(${(RADIUS * Math.sin((at * Math.PI) / 180)).toFixed(2)} 0)`);
      line.setAttribute("opacity", Math.abs(at) >= 90 ? "0" : (near * (click ? 0.9 : 0.4)).toFixed(3));
    });
  };

  useImperativeHandle(ref, () => ({ face: place }), []);

  const step = (by: number) => {
    if (!dragged.current) knob()?.turn(by);
  };

  return (
    <div
      className="wheel"
      onPointerDown={(e) => {
        if (e.button) return;
        knob()?.grab();
        dragged.current = false;
        drag.current = { from: e.clientX, x: e.clientX, time: e.timeStamp, speed: 0, far: false };
      }}
      onPointerMove={(e) => {
        const d = drag.current;
        if (!d) return;
        if (!d.far) {
          if (Math.abs(e.clientX - d.from) < SLOP) return;
          d.far = dragged.current = true;
          d.x = e.clientX;
          e.currentTarget.setPointerCapture(e.pointerId);
        }
        const by = turned(e.clientX - d.x);
        d.speed = by / Math.max(1, e.timeStamp - d.time);
        d.x = e.clientX;
        d.time = e.timeStamp;
        knob()?.rotate(by);
      }}
      onPointerUp={(e) => {
        const d = drag.current;
        drag.current = null;
        // Holding still before letting go means stop here.
        if (d?.far) knob()?.release(e.timeStamp - d.time < 60 ? d.speed : 0);
      }}
      onPointerCancel={() => {
        drag.current = null;
        knob()?.release(0);
      }}
    >
      <svg viewBox={`${-RADIUS} -22 ${WIDTH} 44`} width={WIDTH} height={44} aria-hidden>
        <g ref={marks} stroke="currentColor" strokeWidth={1.5} strokeLinecap="round">
          {MARKS.map((m) => (
            <path key={m} d="M0 -6V6" />
          ))}
        </g>
        <path d="M0 -12V12" stroke="currentColor" strokeWidth={2} strokeLinecap="round" />
      </svg>
      <button type="button" aria-label="Turn left" onClick={() => step(-1)}>
        <Chevron />
      </button>
      <button type="button" aria-label="Turn right" onClick={() => step(1)}>
        <Chevron right />
      </button>
    </div>
  );
}

function Chevron({ right = false }) {
  return (
    <svg
      viewBox="0 0 24 24"
      width={16}
      height={16}
      fill="none"
      stroke="currentColor"
      strokeWidth={2}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden
    >
      <path d={right ? "m9 18 6-6-6-6" : "m15 18-6-6 6-6"} />
    </svg>
  );
}
