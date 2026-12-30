import { Button } from "@astryxdesign/core/Button";
import { List, ListItem } from "@astryxdesign/core/List";
import { Selector } from "@astryxdesign/core/Selector";
import { Switch } from "@astryxdesign/core/Switch";
import { useRef, useState } from "react";

import { type AppManifest, apps, bits, missing, optional, system } from "./apps";
import { type Gesture, Knob, type KnobHandle } from "./Knob";
import type { Finish, RingHandle } from "./Ring";
import { Wheel } from "./Wheel";

const words = new Intl.ListFormat("en");
const START = "radio,sonos,timer";
const FINISHES: { value: Finish; label: string }[] = [
  { value: "blue", label: "Blue" },
  { value: "black", label: "Black" },
];
const OFFLINE = "2";
const HOMES = [
  { value: "0", label: "Typical home" },
  { value: "1", label: "Long names" },
  { value: OFFLINE, label: "Offline" },
];

const GESTURES = ["Turn", "Tap", "Hold", "Swipe"] as const;
type Shown = (typeof GESTURES)[number];

const address = new URLSearchParams(location.search);

function chosenInAddress(): Set<string> {
  const asked = address.get("apps") ?? START;
  return new Set(asked.split(",").filter((id) => optional.some((a) => a.id === id)));
}

function keepInAddress(chosen: ReadonlySet<string>, finish: Finish) {
  const ids = optional.filter((a) => chosen.has(a.id)).map((a) => a.id);
  try {
    history.replaceState(null, "", `?apps=${ids.join(",")}${finish === "black" ? "&finish=black" : ""}`);
  } catch {
    // Some embedded previews don't allow it.
  }
}

export function App() {
  const knob = useRef<KnobHandle>(null);
  const wheel = useRef<RingHandle>(null);
  const [home, setHome] = useState("0");
  const [chosen, setChosen] = useState(chosenInAddress);
  const [finish, setFinish] = useState<Finish>(address.get("finish") === "black" ? "black" : "blue");

  const choose = (id: string, on: boolean) => {
    const next = new Set(chosen);
    if (on) next.add(id);
    else next.delete(id);
    setChosen(next);
    keepInAddress(next, finish);
    const at = apps.findIndex((a) => a.id === id);
    if (on && apps[at]?.screen) knob.current?.open(at);
  };

  const paint = (next: Finish) => {
    setFinish(next);
    keepInAddress(chosen, next);
  };

  const [says, setSays] = useState("Pick one to see it, or try it yourself");
  const [shown, setShown] = useState<Shown>();
  const shows = useRef(0);
  /** Up and down take turns. */
  const swipes = useRef(0);

  /** What to do on the knob as it is now, and what that's for. */
  const explain = (what: Shown): [string, Gesture?] => {
    const view = knob.current?.view() ?? "app";
    switch (what) {
      case "Turn":
        if (view === "timer") return ["Turn to set the minutes", "turn"];
        if (view === "idle") return ["A real turn wakes it", "turn"];
        if (view !== "app") return ["Turn to choose one", "turn"];
        return ["Turn to browse or adjust", "turn"];
      case "Tap":
        if (view === "launcher") return ["Tap to open the app", "tap"];
        if (view === "songs") return ["Tap a song to play it", "tap"];
        if (view === "speakers") return ["Tap to add or remove a speaker", "tap"];
        if (view === "timer") return ["Tap to start or pause it", "tap"];
        if (view === "idle") return ["Tap to go back to the app", "tap"];
        return ["Tap to play or pause", "tap"];
      case "Hold":
        if (!chosen.has("assistant")) return ["Hold for the assistant, once it's installed"];
        return ["Hold for the assistant", "hold"];
      case "Swipe":
        if (view === "launcher") return ["Swipe to go back", "down"];
        if (view === "speakers" || view === "songs") return ["Swipe down to close", "down"];
        if (view === "timer") return ["Swipe up to put it away", "up"];
        if (chosen.has("timer") && swipes.current++ % 2) return ["Swipe down for a timer", "down"];
        return ["Swipe up to see all apps", "up"];
    }
  };

  const show = async (what: Shown) => {
    const [words, gesture] = explain(what);
    const run = ++shows.current;
    setSays(words);
    setShown(gesture && what);
    if (gesture) await knob.current?.show(gesture);
    if (run === shows.current) setShown(undefined);
  };

  return (
    <main className="page">
      <section className="stage" aria-label="Preview">
        <div className="device">
          <Knob
            ref={knob}
            home={Number(home)}
            finish={finish}
            wheel={wheel}
            modules={bits(chosen)}
            first={apps.findIndex((a) => a.screen && (a.system || chosen.has(a.id)))}
          />
          <Wheel ref={wheel} knob={() => knob.current} />
          <div className="gestures" role="group" aria-label="Show me how to">
            {GESTURES.map((g) => (
              <Button
                key={g}
                label={g}
                size="lg"
                className={shown === g ? "gesture shown" : "gesture"}
                onClick={() => void show(g)}
              />
            ))}
          </div>
          <p className="says" role="status">
            {says}
          </p>
        </div>
        <div className="options">
          <fieldset className="finishes">
            <legend className="hidden">Knob color</legend>
            {FINISHES.map(({ value, label }) => (
              <label key={value} className="finish">
                <input
                  type="radio"
                  name="finish"
                  className="hidden"
                  checked={finish === value}
                  onChange={() => paint(value)}
                />
                <span className="swatch" data-finish={value} />
                {label}
              </label>
            ))}
          </fieldset>
          <Selector
            label="Pretend home"
            isLabelHidden
            variant="ghost"
            width={156}
            placement="above"
            options={HOMES}
            value={home}
            onChange={(v) => v !== null && setHome(v)}
          />
        </div>
      </section>

      <section className="setup">
        <header>
          <h1>Choose your apps</h1>
          <p>Switch one on and it opens on the knob. The music and speakers are made up.</p>
        </header>
        <List density="spacious">
          {optional.map((a) => (
            <AppRow key={a.id} app={a} chosen={chosen} choose={choose} />
          ))}
          {system.map((a) => (
            <ListItem
              key={a.id}
              className="app"
              align="start"
              startContent={<AppIcon app={a} />}
              label={<span className="app-name">{a.name}</span>}
              description={<p className="app-about">{a.about}</p>}
              endContent={<span className="always">Always on</span>}
            />
          ))}
        </List>
        <footer>
          <div>
            <h2>Installing from here isn’t possible yet</h2>
            <p>
              The new firmware is still being tried out on the first knob. The link brings you back to these
              apps.
            </p>
          </div>
          <CopyLink />
        </footer>
      </section>
    </main>
  );
}

interface RowProps {
  app: AppManifest;
  chosen: ReadonlySet<string>;
  choose: (id: string, on: boolean) => void;
}

function AppRow({ app, chosen, choose }: RowProps) {
  const input = useRef<HTMLInputElement>(null);
  const on = chosen.has(app.id);
  const fix = on ? missing(app, chosen) : undefined;
  /** What it would take if nothing else were chosen. */
  const fallback = missing(app, new Set([app.id]));
  const asks = app.settings.filter((s) => !s.optional).map((s) => s.label);
  const facts = [
    app.permissions.includes("microphone") && "Uses the microphone.",
    asks.length > 0 && `Setup will ask for: ${words.format(asks)}.`,
  ].filter(Boolean);

  return (
    <ListItem
      className="app"
      align="start"
      interactiveRef={input}
      startContent={<AppIcon app={app} />}
      label={<span className="app-name">{app.name}</span>}
      description={
        <>
          {/* The two share a place, so nothing moves when they swap. */}
          <div className="swap" aria-live="polite">
            <p className="app-about" data-away={fix !== undefined}>
              {app.about}
            </p>
            {fallback && (
              <div data-away={fix === undefined}>
                <Button label={`Add ${fallback.name} for sound`} size="sm" onClick={() => choose(fallback.id, true)} />
              </div>
            )}
          </div>
          {facts.length > 0 && <p className="app-about">{facts.join(" ")}</p>}
        </>
      }
      endContent={
        <Switch ref={input} label={app.name} isLabelHidden value={on} onChange={(v) => choose(app.id, v)} />
      }
    />
  );
}

function AppIcon({ app }: { app: AppManifest }) {
  return <img className="app-icon" src={app.icon} width={60} height={60} alt="" />;
}

function CopyLink() {
  const [said, setSaid] = useState("Copy link");

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(location.href);
      setSaid("Copied");
    } catch {
      setSaid("Couldn’t copy");
    }
    setTimeout(() => setSaid("Copy link"), 2000);
  };

  return <Button className="copy" label={said} size="lg" variant="primary" onClick={copy} />;
}
