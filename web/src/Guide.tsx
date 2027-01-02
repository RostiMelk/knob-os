import { useState } from "react";

import { useLights } from "./light";
import { Ring } from "./Ring";
import { type Shot, Still } from "./Still";

const STEPS: { title: string; text: string; screen: Shot }[] = [
  {
    title: "Connect to Wi-Fi",
    text: "The knob lists networks nearby when it starts for the first time. Turn to your network and tap it.",
    screen: { scene: "setup", at: 2300, says: "A list of Wi-Fi networks" },
  },
  {
    title: "Enter the password",
    text: "Scan the QR code with your phone and enter the Wi-Fi password there.",
    screen: { scene: "setup", at: 5200, says: "A QR code" },
  },
  {
    title: "Choose a speaker",
    text: "Pick the Sonos speaker to play on. You can change it or add more rooms later.",
    screen: { scene: "setup", at: 16_300, says: "A list of speakers" },
  },
  {
    title: "Learn the gestures",
    text: "Swipe up to see all apps and down to set a timer. You can practice both on the knob.",
    screen: { scene: "setup-try", at: 7200, says: "The knob asking for a swipe up" },
  },
  {
    title: "Sign in to Spotify",
    text: "Open Spotify on the knob and scan the QR code. Everyone at home can add their own account.",
    screen: { scene: "spotify-code", at: 1500, says: "A QR code for signing in to Spotify" },
  },
  {
    title: "Check the time and weather",
    text: "The clock shows up when you haven’t used the knob for a minute. Swipe sideways for the weather, or tap to go back.",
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
        <h2 className="title">Set up the knob</h2>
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
