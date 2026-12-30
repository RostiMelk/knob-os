import { type Ref, useImperativeHandle, useRef } from "react";

declare module "react" {
  interface CSSProperties {
    "--lit"?: string;
  }
}

export type Finish = "black" | "blue";

export interface RingHandle {
  /** Faces the ring this many degrees clockwise from where it started. */
  face(degrees: number): void;
}

/** Measured from Waveshare's photos, as percentages of the 66 mm body's radius. */
const FLAT = 98.2;
const GLASS = 84.6;
const FACETS = 30;
const STEP = 360 / FACETS;

/** Where the light comes from: the top left. */
const LIGHT = -125;

const corners = Array.from({ length: FACETS + 1 }, (_, i) => {
  const a = (i * STEP * Math.PI) / 180;
  return `${(100 * Math.cos(a)).toFixed(3)} ${(100 * Math.sin(a)).toFixed(3)}`;
});

function lit(facet: number, degrees: number) {
  const away = (facet + 0.5) * STEP + degrees - LIGHT;
  return 50 + 50 * Math.cos((away * Math.PI) / 180);
}

/** The front of the ESP32-S3-Knob-Touch-LCD-1.8. Its facets turn; the light on them doesn't. */
export function Ring({ ref, finish }: { ref?: Ref<RingHandle>; finish: Finish }) {
  const facets = useRef<SVGGElement>(null);

  useImperativeHandle(ref, () => ({
    face: (degrees) => {
      const g = facets.current;
      if (!g) return;
      g.setAttribute("transform", `rotate(${degrees})`);
      [...g.children].forEach((f, i) => (f as SVGElement).style.setProperty("--lit", `${lit(i, degrees)}%`));
    },
  }), []);

  return (
    <svg className="ring" data-finish={finish} viewBox="-100 -100 200 200" aria-hidden>
      <defs>
        <linearGradient id="flat" x1="0.2" y1="0" x2="0.8" y2="1">
          <stop offset="0" stopColor="var(--flat-top)" />
          <stop offset="1" stopColor="var(--flat-bottom)" />
        </linearGradient>
        <linearGradient id="bevel" x1="0.3" y1="0" x2="0.7" y2="1">
          <stop offset="0.35" stopColor="var(--bevel-top)" />
          <stop offset="1" stopColor="var(--bevel-bottom)" />
        </linearGradient>
        <linearGradient id="glass-edge" x1="0.3" y1="0" x2="0.7" y2="1">
          <stop offset="0" stopColor="#77777d" />
          <stop offset="0.5" stopColor="#2a2a2e" />
          <stop offset="1" stopColor="#4a4a50" />
        </linearGradient>
        <filter id="blasted" x="0" y="0" width="1" height="1">
          <feTurbulence type="fractalNoise" baseFrequency="2.4" numOctaves="2" seed="4" />
          <feColorMatrix type="saturate" values="0" />
          <feComponentTransfer>
            <feFuncA type="linear" slope="0" intercept="0.16" />
          </feComponentTransfer>
          <feComposite in2="SourceGraphic" operator="in" result="grain" />
          <feBlend in="grain" in2="SourceGraphic" mode="overlay" />
        </filter>
      </defs>
      <g ref={facets} className="facets">
        {corners.slice(1).map((to, i) => (
          <path key={to} d={`M0 0L${corners[i]}L${to}Z`} style={{ "--lit": `${lit(i, 0)}%` }} />
        ))}
      </g>
      <circle r={FLAT} fill="url(#flat)" filter="url(#blasted)" />
      <circle r={FLAT} fill="none" stroke="var(--crease)" strokeWidth={0.2} />
      <circle r={GLASS + 0.9} fill="var(--gap)" stroke="url(#bevel)" strokeWidth={0.6} />
      <circle r={GLASS - 0.4} fill="#060607" stroke="url(#glass-edge)" strokeWidth={0.4} />
    </svg>
  );
}
