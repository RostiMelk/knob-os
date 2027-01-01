import { useState } from "react";

import { useLights } from "./light";
import { Ring } from "./Ring";
import { type Shot, Still } from "./Still";

const STEPS: { title: string; text: string; screen: Shot }[] = [
  {
    title: "Choose your Wi-Fi",
    text: "The knob asks for it the first time it starts. Turn to yours and tap.",
    screen: { scene: "setup", at: 2300, says: "A list of Wi-Fi networks" },
  },
  {
    title: "Type the password on your phone",
    text: "Scan the code with your camera. A page opens where you can type it.",
    screen: { scene: "setup", at: 5200, says: "A code to scan" },
  },
  {
    title: "Choose a speaker",
    text: "It finds the Sonos speakers at home by itself. You can add more later.",
    screen: { scene: "setup", at: 16_300, says: "A list of speakers" },
  },
  {
    title: "Try the gestures",
    text: "Up for all apps, down for a timer. The knob shows you, then you do it.",
    screen: { scene: "setup-try", at: 7200, says: "The knob asking for a swipe up" },
  },
  {
    title: "Sign in to Spotify",
    text: "Open the Spotify app and scan the code. Everyone at home can add their own.",
    screen: { scene: "spotify-code", at: 1500, says: "A code for signing in to Spotify" },
  },
  {
    title: "Leave it alone",
    text: "After a while it shows the time and the weather. Tap to wake it. On the weather, turn to see the hours ahead.",
    screen: { scene: "idle-bloom", at: 3000, says: "A clock" },
  },
];

/** Everything that happens after installing, on one knob. */
export function Guide() {
  const [at, setAt] = useState(0);
  const [lit, tell] = useLights();

  return (
    <section className="guide">
      <div className="guide-knob lit" style={lit(String(at))}>
        <div className="knob">
          <Ring />
          {STEPS.map(({ title, screen }, i) => (
            <div key={title} className="guide-screen" data-shown={i === at} aria-hidden={i !== at}>
              <Still {...screen} live={i === at} lights={(color) => tell(String(i), color)} />
            </div>
          ))}
        </div>
      </div>
      <div>
        <h2 className="title">Then the knob takes over</h2>
        <ol>
          {STEPS.map(({ title, text }, i) => (
            <li key={title} aria-current={i === at ? "step" : undefined}>
              <button type="button" onClick={() => setAt(i)}>
                <h3>
                  {i + 1}. {title}
                </h3>
                <div>
                  <p>{text}</p>
                </div>
              </button>
            </li>
          ))}
        </ol>
      </div>
    </section>
  );
}
