import { ProgressBar } from "@astryxdesign/core/ProgressBar";
import { useEffect, useState } from "react";

import { firmwareSize, SLOT } from "./flasher";
import { MOST } from "./stations";

const MB = new Intl.NumberFormat("en", { minimumFractionDigits: 1, maximumFractionDigits: 1 });
const inMB = (bytes: number) => MB.format(bytes / 1e6);
/** From here on it's nearly full. */
const TIGHT = 0.95;

interface Props {
  /** How many there are, if the knob gets any. */
  stations?: number;
}

/** What's taken of the knob, and what's left. */
export function Room({ stations }: Props) {
  const [firmware, setFirmware] = useState<number>();
  useEffect(() => void firmwareSize().then(setFirmware), []);

  return (
    <section className="group room" aria-labelledby="room">
      <h3 id="room">Space on the knob</h3>
      <Bar label="System and apps" taken={firmware ?? 0} most={SLOT} says={firmware ? `${inMB(firmware)} of ${inMB(SLOT)} MB` : ""} />
      {stations !== undefined && <Bar label="Stations" taken={stations} most={MOST} says={`${stations} of ${MOST}`} />}
      <p>Every app fits. They’re all on the knob, so switching one off doesn’t free up space.</p>
    </section>
  );
}

function Bar({ label, taken, most, says }: { label: string; taken: number; most: number; says: string }) {
  return (
    <ProgressBar
      label={label}
      value={taken}
      max={most}
      hasValueLabel
      formatValueLabel={() => says}
      variant={taken >= most * TIGHT ? "warning" : "neutral"}
    />
  );
}
