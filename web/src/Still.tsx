import { useEffect, useRef } from "react";

import { scene } from "./emulator";
import { type Finish, Ring } from "./Ring";

export interface Screen {
  /** Which scenario, and how far into it, in ms. */
  scene: string;
  at: number;
  /** What's on it, for people who can't see it. */
  says: string;
}

/** One after the other, with room for a frame in between. */
let queue = Promise.resolve();
const breath = () => new Promise((r) => setTimeout(r));

/** A knob that doesn't move, with a screen drawn by the firmware's own code. */
export function Still({ scene: name, at, says, finish }: Screen & { finish: Finish }) {
  const glass = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    queue = queue
      .then(breath)
      .then(() => scene(name, at))
      .then((image) => glass.current?.getContext("2d", { alpha: false })?.putImageData(image, 0, 0))
      .catch(console.error);
  }, [name, at]);

  return (
    <div className="knob still" role="img" aria-label={says}>
      <Ring finish={finish} />
      <canvas ref={glass} className="knob-glass" width={360} height={360} />
    </div>
  );
}
