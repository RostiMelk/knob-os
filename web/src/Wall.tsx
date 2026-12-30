import type { Finish } from "./Ring";
import { type Screen, Still } from "./Still";

const ROWS: Screen[][] = [
  [
    { scene: "spotify", at: 2300, says: "A song playing from Spotify" },
    { scene: "idle", at: 4900, says: "The weather on a clear day" },
    { scene: "idle", at: 2500, says: "A clock" },
    { scene: "radio-browse", at: 1800, says: "Choosing a radio station" },
  ],
  [
    { scene: "timer-rings", at: 5000, says: "A timer that's up" },
    { scene: "rooms", at: 2300, says: "Choosing speakers" },
    { scene: "launcher", at: 1200, says: "All apps, at Radio" },
    { scene: "idle-night", at: 2400, says: "The clock at night" },
    { scene: "idle-night", at: 4300, says: "The weather on a snowy night" },
  ],
  [
    { scene: "spotify-songs", at: 2000, says: "The songs lined up" },
    { scene: "timer", at: 1500, says: "A timer running" },
    { scene: "radio-volume", at: 1792, says: "Turning up the volume" },
    { scene: "spotify-lists", at: 1600, says: "Choosing a playlist" },
  ],
];

export function Wall({ finish }: { finish: Finish }) {
  return (
    <div className="wall">
      {ROWS.map((row, i) => (
        <div key={i} className="wall-row">
          {row.map((screen) => (
            <Still key={screen.scene + screen.at} {...screen} finish={finish} />
          ))}
        </div>
      ))}
    </div>
  );
}
