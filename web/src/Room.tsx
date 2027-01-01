import { useEffect, useState } from "react";

import { firmwareSize, SLOT } from "./flasher";
import { Row } from "./Marks";
import { MOST } from "./stations";

const MB = new Intl.NumberFormat("en", { minimumFractionDigits: 1, maximumFractionDigits: 1 });
const inMB = (bytes: number) => MB.format(bytes / 1e6);
/** From here on it's nearly full. */
const TIGHT = 0.95;
/** As many as the knob has around its screen. */
const MARKS = 60;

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
      <Row
        label="System and apps"
        says={firmware ? `${inMB(firmware)} of ${inMB(SLOT)} MB` : ""}
        lit={Math.round(((firmware ?? 0) / SLOT) * MARKS)}
        of={MARKS}
        tight={(firmware ?? 0) >= SLOT * TIGHT}
      />
      {stations !== undefined && (
        <Row label="Stations" says={`${stations} of ${MOST}`} lit={stations} of={MOST} tight={stations >= MOST * TIGHT} />
      )}
      <p>Every app fits. They’re all on the knob, so switching one off doesn’t free up space.</p>
    </section>
  );
}
