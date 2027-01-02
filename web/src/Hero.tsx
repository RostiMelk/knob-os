import { Button } from "@astryxdesign/core/Button";
import { useEffect, useRef, useState } from "react";

import { useLights } from "./light";
import { Ring, type RingHandle } from "./Ring";
import { type Shot, Still } from "./Still";
import { useTurning } from "./turning";
import { Wheel } from "./Wheel";

const FACES: (Shot & { name: string })[] = [
  { name: "Bloom", scene: "idle-bloom", at: 3000, says: "A clock shaped like a flower, with one petal marking the hour", hands: true },
  { name: "Prism", scene: "idle-prism", at: 3600, says: "A clock inside a ring of light", hands: true },
  { name: "Sand", scene: "idle-sand", at: 3000, says: "A clock that draws lines in sand", hands: true },
  { name: "Bubble", scene: "idle-bubble", at: 3600, says: "A clock with round, blue numbers", hands: true },
  { name: "Glance", scene: "idle-glance", at: 3600, says: "The time, temperature, rain, next tram and battery", hands: true },
  { name: "Weather", scene: "weather", at: 2700, says: "The temperature, with a ring showing the next 12 hours" },
  { name: "Quarters", scene: "idle", at: 2500, says: "A green clock with four large numbers" },
];

/** Degrees from one to the next. */
const APART = 45;
const CATCH_UP = 110;
/** How long each stays while nobody touches it, in ms. */
const STAY = 5200;
/** It has to stop here for this long before it runs. */
const REST = 260;

/** How far `i` is from `at`, the shortest way round. */
const away = (i: number, at: number) => {
  const d = (((i - at) % FACES.length) + FACES.length) % FACES.length;
  return d > FACES.length / 2 ? d - FACES.length : d;
};

/** One knob to turn, with the clocks it can have. Its screen lights the room. */
export function Hero() {
  const row = useRef<HTMLDivElement>(null);
  const wheel = useRef<RingHandle>(null);
  const rings = useRef<(RingHandle | null)[]>([]);
  const [front, setFront] = useState(0);
  const [live, setLive] = useState<number>();
  const [touched, setTouched] = useState(false);
  const [seen, setSeen] = useState(true);
  const [lit, tell] = useLights();

  const turning = useTurning({
    detent: APART,
    catchUp: CATCH_UP,
    draw: (degrees) => {
      wheel.current?.face(degrees);
      [...(row.current?.children ?? [])].forEach((knob, i) => {
        const d = away(i, degrees / APART);
        const near = Math.max(0, 1 - Math.abs(d));
        const side = Math.sign(d) * Math.min(1, Math.abs(d));
        const style = (knob as HTMLElement).style;
        // The neighbors are smaller, and those after them wait outside.
        style.transform = `translateX(${84 * side + 58 * (d - side)}%) scale(${0.54 + 0.46 * near * near * (3 - 2 * near)})`;
        style.opacity = String(Math.max(0, Math.min(1, 2.2 - Math.abs(d))) * (0.7 + 0.3 * near));
        style.zIndex = String(10 - Math.round(Math.abs(d)));
        style.visibility = Math.abs(d) > 2.2 ? "hidden" : "visible";
        if (Math.abs(d) < 1.5) rings.current[i]?.face(degrees);
      });
    },
    click: (by) => setFront((was) => (((was + by) % FACES.length) + FACES.length) % FACES.length),
  });

  const hands = { ...turning, turn: (by: number) => (setTouched(true), turning.turn(by)), grab: () => (setTouched(true), turning.grab()) };

  useEffect(() => {
    const look = new IntersectionObserver(([is]) => setSeen(is?.isIntersecting ?? false));
    if (row.current) look.observe(row.current);
    return () => look.disconnect();
  }, []);

  useEffect(() => {
    setLive(undefined);
    if (!seen) return;
    const start = setTimeout(() => setLive(front), REST);
    return () => clearTimeout(start);
  }, [front, seen]);

  useEffect(() => {
    if (touched || !seen || matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const next = setTimeout(() => turning.turn(1), STAY);
    return () => clearTimeout(next);
  }, [front, touched, seen]);

  return (
    <section className="hero">
      <h1>One knob for music, lights and timers</h1>
      <p>Knob OS is free software for the Waveshare ESP32-S3 knob. It plays radio and Spotify on Sonos speakers, dims your lights, and shows the time and weather when you’re not using it.</p>
      <div className="hero-links">
        <Button label="Choose apps" size="lg" variant="primary" href="#apps" />
        <Button label="View on GitHub" size="lg" variant="secondary" href="https://github.com/RostiMelk/knob-os" />
      </div>
      <div ref={row} className="turntable lit" style={lit(String(front))}>
        {FACES.map(({ name, ...shot }, i) => (
          <div key={name} className="knob" aria-hidden={i !== front} onClick={() => i !== front && hands.turn(away(i, front))}>
            <Ring ref={(ring) => void (rings.current[i] = ring)} />
            <Still {...shot} live={live === i} lights={(color) => tell(String(i), color)} />
          </div>
        ))}
      </div>
      <Wheel ref={wheel} knob={() => hands} />
      <p className="hero-name" aria-live={touched ? "polite" : "off"}>
        {FACES[front]?.name}
      </p>
    </section>
  );
}
