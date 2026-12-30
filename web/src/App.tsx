import { Button } from "@astryxdesign/core/Button";
import { List, ListItem } from "@astryxdesign/core/List";
import { Switch } from "@astryxdesign/core/Switch";
import { Check } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import { AppIcon } from "./AppIcon";
import {
  type Answers,
  type AppManifest,
  apps,
  bits,
  inRole,
  inWords,
  isSetUp,
  keepAnswers,
  keptAnswers,
  missing,
  optional,
  radio,
  setUpIn,
  system,
} from "./apps";
import type { RingHandle } from "./Ring";
import { Guide } from "./Guide";
import { Install } from "./Install";
import { type Gesture, Knob, type KnobHandle } from "./Knob";
import { Settings } from "./Settings";
import { COMES_WITH, keep, kept, pack } from "./stations";
import { Tuner } from "./Tuner";
import { Wall } from "./Wall";
import { Wheel } from "./Wheel";

const START = "radio,sonos,timer";
/** Of the ring. `page.css` has their colors. */
type Finish = "blue" | "black";
const FINISHES: { value: Finish; label: string }[] = [
  { value: "blue", label: "Blue" },
  { value: "black", label: "Black" },
];

const HOLDS = inRole("assistant");
const PULLS = inRole("timer");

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

  const [stations, setStations] = useState(kept);
  const [packed, setPacked] = useState<Uint8Array>();
  const [tuning, setTuning] = useState(false);

  useEffect(() => {
    if (!stations) return;
    keep(stations);
    let old = false;
    void pack(stations).then((list) => old || setPacked(list));
    return () => void (old = true);
  }, [stations]);

  const [answers, setAnswers] = useState(keptAnswers);
  const [asking, setAsking] = useState<{ app: AppManifest; install?: (answers: Answers) => void }>();

  /** What there is to choose in an app besides whether to have it. */
  const more = (app: AppManifest): More | undefined => {
    if (app === radio) return { label: "Choose stations", open: () => setTuning(true) };
    const owner = setUpIn(app);
    if (!owner) return;
    const done = isSetUp(owner, answers);
    return { label: done ? `${owner.name} is set up` : `Set up ${owner.name}`, done, open: () => setAsking({ app: owner }) };
  };

  const tuned = () => {
    setTuning(false);
    if (radio) knob.current?.open(apps.indexOf(radio));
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
        return ["Tap to choose or play", "tap"];
      case "Hold":
        if (!chosen.has(HOLDS.id)) return [`Hold for the ${HOLDS.name.toLowerCase()}, once it's installed`];
        return [`Hold for the ${HOLDS.name.toLowerCase()}`, "hold"];
      case "Swipe":
        if (view === "launcher") return ["Swipe to go back", "down"];
        if (view === "speakers" || view === "songs") return ["Swipe down to close", "down"];
        if (view === "timer") return ["Swipe up to put it away", "up"];
        if (chosen.has(PULLS.id) && swipes.current++ % 2) return [`Swipe down for the ${PULLS.name.toLowerCase()}`, "down"];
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
    <main data-finish={finish}>
      <section className="hero">
        <h1>A small OS for a round knob</h1>
        <p>Radio and Spotify on your Sonos speakers. Timers, alarms, the weather and your next bus.</p>
        <div className="hero-links">
          <Button label="Choose your apps" size="lg" variant="primary" href="#apps" />
          <Button label="See the code" size="lg" variant="secondary" href="https://github.com/RostiMelk/knob-os" />
        </div>
        <Wall />
      </section>

      <div className="page" id="apps">
      <section className="stage" aria-label="Preview">
        <div className="device">
          <Knob
            ref={knob}
            wheel={wheel}
            modules={bits(chosen)}
            stations={packed}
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
        </div>
      </section>

      <section className="setup">
        <header>
          <h2 className="title">Choose your apps</h2>
          <p>Switch one on and it opens on the knob. The home it’s in is made up.</p>
        </header>
        <List density="spacious">
          {optional.map((a) => (
            <AppRow key={a.id} app={a} chosen={chosen} choose={choose} more={more(a)} />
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
        <Install chosen={chosen} stations={packed} answers={answers} ask={(app, install) => setAsking({ app, install })} />
      </section>
      </div>

      <Guide />
      {asking && (
        <Settings
          {...asking}
          answers={answers}
          save={(now) => {
            setAnswers(now);
            keepAnswers(now);
          }}
          close={() => setAsking(undefined)}
        />
      )}
      {tuning && <Tuner stations={stations ?? COMES_WITH} change={setStations} close={tuned} />}
    </main>
  );
}

interface More {
  label: string;
  /** They've been through it. */
  done?: boolean;
  open: () => void;
}

interface RowProps {
  app: AppManifest;
  chosen: ReadonlySet<string>;
  choose: (id: string, on: boolean) => void;
  more?: More;
}

function AppRow({ app, chosen, choose, more }: RowProps) {
  const input = useRef<HTMLInputElement>(null);
  const on = chosen.has(app.id);
  const fix = on ? missing(app, chosen) : undefined;
  /** What it would take if nothing else were chosen. */
  const fallback = missing(app, new Set([app.id]));
  const asks = app.settings.filter((s) => !s.optional).map((s) => s.label);
  const facts = [
    app.permissions.includes("microphone") && "Uses the microphone.",
    asks.length > 0 && `Asks for your ${inWords.format(asks)}.`,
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
          {more && (
            <Button
              className="app-more"
              label={more.label}
              icon={more.done && <Check size={14} strokeWidth={2.5} />}
              size="sm"
              variant="secondary"
              onClick={more.open}
            />
          )}
          {facts.length > 0 && <p className="app-about">{facts.join(" ")}</p>}
        </>
      }
      endContent={
        <div className="app-switch">
          <Switch ref={input} label={app.name} isLabelHidden value={on} onChange={(v) => choose(app.id, v)} />
        </div>
      }
    />
  );
}
