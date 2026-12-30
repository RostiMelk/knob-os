import type { Finish } from "./Ring";
import { type Screen, Still } from "./Still";

const STEPS: { title: string; text: string; screen: Screen }[] = [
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
    screen: { scene: "setup-try", at: 8800, says: "The knob asking for a swipe down" },
  },
  {
    title: "Sign in to Spotify",
    text: "Open the Spotify app and scan the code. Everyone at home can add their own.",
    screen: { scene: "spotify-code", at: 1500, says: "A code for signing in to Spotify" },
  },
  {
    title: "Leave it alone",
    text: "After a while it shows the time and the weather. Turn or tap to wake it.",
    screen: { scene: "idle", at: 2500, says: "A clock" },
  },
];

export function Guide({ finish }: { finish: Finish }) {
  return (
    <section className="guide">
      <h2 className="title">Then the knob takes over</h2>
      <ol>
        {STEPS.map(({ title, text, screen }) => (
          <li key={title}>
            <Still {...screen} finish={finish} />
            <h3>{title}</h3>
            <p>{text}</p>
          </li>
        ))}
      </ol>
    </section>
  );
}
