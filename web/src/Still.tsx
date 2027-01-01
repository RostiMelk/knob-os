import { useEffect, useRef, useState } from "react";

import { Scene } from "./emulator";
import { lightOf, watchLight } from "./light";

export interface Shot {
  /** Which scenario, and how far into it, in ms. */
  scene: string;
  at: number;
  /** What's on it, for people who can't see it. */
  says: string;
  /** From then on it's still touched the way the scenario has it. */
  hands?: boolean;
}

interface Props extends Shot {
  /** Goes on with the scenario instead of standing still. */
  live?: boolean;
  lights?: (color: string) => void;
}

/** One after the other, with room for a frame in between. */
let queue = Promise.resolve();
const breath = () => new Promise((r) => setTimeout(r));
const calm = matchMedia("(prefers-reduced-motion: reduce)");

/** A screen drawn by the firmware's own code. */
export function Still({ scene: name, at, says, hands, live = false, lights }: Props) {
  const glass = useRef<HTMLCanvasElement>(null);
  const [scene, setScene] = useState<Scene>();

  useEffect(() => {
    let gone = false;
    queue = queue
      .then(breath)
      .then(async () => {
        if (gone) return;
        const scene = await Scene.open(name, at, hands);
        glass.current?.getContext("2d", { alpha: false })?.putImageData(scene.image, 0, 0);
        if (glass.current) lights?.(lightOf(glass.current));
        setScene(scene);
      })
      .catch(console.error);
    return () => void (gone = true);
  }, [name, at]);

  useEffect(() => {
    const screen = glass.current?.getContext("2d", { alpha: false });
    if (!live || calm.matches || !screen || !scene) return;
    scene.run(screen);
    const look = lights && watchLight(screen.canvas, lights);
    return () => {
      look?.();
      scene.stop();
    };
  }, [live, scene]);

  return <canvas ref={glass} className="knob-glass" role="img" aria-label={says} width={360} height={360} />;
}
