import { Button } from "@astryxdesign/core/Button";
import { List, ListItem } from "@astryxdesign/core/List";
import { Switch } from "@astryxdesign/core/Switch";
import { type Config, type Finish, type Installed, recall, remember } from "./config";
import { Check, SlidersHorizontal } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";

import {
  type Answers,
  type AppManifest,
  apps,
  bits,
  groups,
  inRole,
  inWords,
  isSetUp,
  missing,
  optional,
  radio,
  setUpIn,
} from "./apps";
import type { RingHandle } from "./Ring";
import { Guide } from "./Guide";
import { Hero } from "./Hero";
import { Install } from "./Install";
import { type Gesture, Knob, type KnobHandle } from "./Knob";
import { lightOf, useLights } from "./light";
import { Room } from "./Room";
import { Settings } from "./Settings";
import { COMES_WITH, pack } from "./stations";
import { Tuner } from "./Tuner";
import { Wheel } from "./Wheel";

const FINISHES: { value: Finish; label: string }[] = [
  { value: "blue", label: "Blue" },
  { value: "black", label: "Black" },
];

const HOLDS = inRole("assistant");
const PULLS = inRole("timer");

const GESTURES = ["Turn", "Tap", "Hold", "Swipe"] as const;
type Shown = (typeof GESTURES)[number];

export function App() {
  const knob = useRef<KnobHandle>(null);
  const wheel = useRef<RingHandle>(null);
  const [{ config, installed }, setAll] = useState(recall);
  const change = (part: Partial<Config>) => setAll((all) => ({ ...all, config: { ...all.config, ...part } }));
  useEffect(() => remember(config, installed), [config, installed]);

  const { finish, stations, settings } = config;
  const chosen = useMemo(() => new Set(config.apps), [config.apps]);

  /** What came with the address, or was there last time. It stays on the page once it's off. */
  const [known] = useState(chosen);

  const choose = (id: string, on: boolean) => {
    change({ apps: optional.map((a) => a.id).filter((other) => (other === id ? on : chosen.has(other))) });
    const at = apps.findIndex((a) => a.id === id);
    if (on && apps[at]?.screen) knob.current?.open(at);
  };

  const [packed, setPacked] = useState<Uint8Array>();
  const [tuning, setTuning] = useState(false);

  useEffect(() => {
    if (!stations) return;
    let old = false;
    void pack(stations).then((list) => old || setPacked(list));
    return () => void (old = true);
  }, [stations]);

  const [asking, setAsking] = useState<{ app: AppManifest; install?: (answers: Answers) => void }>();

  /** What there is to choose in an app besides whether to have it. */
  const more = (app: AppManifest): More | undefined => {
    if (app === radio) return { label: "Stations", name: "Choose stations", open: () => setTuning(true) };
    const owner = setUpIn(app);
    if (!owner) return;
    const done = isSetUp(owner, settings);
    return { label: "Set up", name: done ? `${owner.name} is set up` : `Set up ${owner.name}`, done, open: () => setAsking({ app: owner }) };
  };

  const tuned = () => {
    setTuning(false);
    if (radio) knob.current?.open(apps.indexOf(radio));
  };

  const [lit, tell] = useLights();
  /** How much of an installation is done. */
  const [part, setPart] = useState<number>();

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
        if (view === "idle") return ["A real turn wakes the clock", "turn"];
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
        if (view === "launcher") return ["Hold an app, then turn to move it", "hold"];
        if (!chosen.has(HOLDS.id)) return [`Hold for the ${HOLDS.name.toLowerCase()}, once it's installed`];
        return [`Hold for the ${HOLDS.name.toLowerCase()}`, "hold"];
      case "Swipe":
        if (view === "launcher") return swipes.current++ % 2 ? ["Swipe down to go back", "down"] : ["Swipe up for the clock", "up"];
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
      <Hero />

      <div className="page" id="apps">
      <section className="stage" aria-label="Preview">
        <div className="device">
          <div className="preview lit" style={lit("screen")}>
            <Knob
              ref={knob}
              wheel={wheel}
              modules={bits(chosen)}
              stations={packed}
              part={part}
              lights={(color) => tell("screen", color)}
            />
          </div>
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
                  onChange={() => change({ finish: value })}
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
        {groups.map((g) => (
          <section key={g.id} className="group" aria-labelledby={`group-${g.id}`}>
            <h3 id={`group-${g.id}`}>{g.name}</h3>
            <List>
              {g.apps.filter((a) => !a.unlisted || known.has(a.id)).map((a) => (
                <AppRow key={a.id} app={a} chosen={chosen} choose={choose} more={more(a)} />
              ))}
            </List>
          </section>
        ))}
        <Room stations={radio && chosen.has(radio.id) ? (stations ?? COMES_WITH).length : undefined} />
        <Install
          packed={packed}
          config={config}
          installed={installed}
          done={(now) => setAll((all) => ({ ...all, installed: now }))}
          ask={(app, install) => setAsking({ app, install })}
          shows={setPart}
        />
      </section>
      </div>

      <Guide />
      {asking && (
        <Settings
          {...asking}
          answers={settings}
          save={(now) => change({ settings: now })}
          close={() => setAsking(undefined)}
        />
      )}
      {tuning && <Tuner stations={stations ?? COMES_WITH} change={(list) => change({ stations: list })} close={tuned} />}
    </main>
  );
}

interface More {
  label: string;
  /** The label for someone who doesn’t see which row it’s in. */
  name: string;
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
  const [color, setColor] = useState<string>();
  const fix = on ? missing(app, chosen) : undefined;
  /** What it would take if nothing else were chosen. */
  const fallback = missing(app, new Set([app.id]));
  const uses = [
    ...(app.permissions.includes("microphone") ? ["the microphone"] : []),
    ...app.settings.filter((s) => !s.optional).map((s) => `your ${s.label}`),
  ];

  return (
    <ListItem
      className="app"
      data-on={on}
      style={{ "--light": color }}
      align="start"
      interactiveRef={input}
      startContent={
        <img className="app-icon" src={app.icon} width={44} height={44} alt="" onLoad={(e) => setColor(lightOf(e.currentTarget))} />
      }
      label={<span className="app-name">{app.name}</span>}
      description={
        /* The two share a place, so nothing moves when they swap. */
        <div className="swap" aria-live="polite">
          <p className="app-about" data-away={fix !== undefined}>
            {app.about}
            {app.pretends
              ? " Not ready yet, so you can only try it here."
              : uses.length > 0 && ` Uses ${inWords.format(uses)}.`}
          </p>
          {fallback && (
            <div data-away={fix === undefined}>
              <Button label={`Add ${fallback.name} for sound`} size="sm" onClick={() => choose(fallback.id, true)} />
            </div>
          )}
        </div>
      }
      endContent={
        <div className="app-end">
          {more && (
            <Button
              className="app-more"
              label={more.name}
              icon={more.done ? <Check size={16} strokeWidth={2.5} /> : <SlidersHorizontal size={16} />}
              size="sm"
              variant="secondary"
              data-away={!on}
              onClick={more.open}
            >
              <span className="app-more-label">{more.label}</span>
            </Button>
          )}
          <Switch ref={input} label={app.name} isLabelHidden value={on} onChange={(v) => choose(app.id, v)} />
        </div>
      }
    />
  );
}
