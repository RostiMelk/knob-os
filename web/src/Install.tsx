import { Button } from "@astryxdesign/core/Button";
import { useEffect, useState } from "react";

import { type Answers, type AppManifest, inWords, isSetUp, optional, setUpIn } from "./apps";
import { type Config, type Installed, news } from "./config";
import { choose, install, type Plugged, Problem, supported, watch } from "./flasher";
import { Plug } from "./Plug";

type State = { is: "ready" | "missed" | "done" } | { is: "busy"; part: number } | { is: "failed"; why: string };

interface Props {
  config: Config;
  installed?: Installed;
  /** The stations in it, the way the knob reads them. */
  packed?: Uint8Array;
  done: (installed: Installed) => void;
  /** Asks for the settings of an app, then goes on. */
  ask: (app: AppManifest, then: (answers: Answers) => void) => void;
  /** Gets how much of it is done while it installs. */
  shows: (part?: number) => void;
}

export function Install({ config, installed, packed, done, ask, shows }: Props) {
  const [plugged, setPlugged] = useState<Plugged>();
  const [state, setState] = useState<State>({ is: "ready" });

  useEffect(() => watch(setPlugged), []);
  const part = state.is === "busy" ? state.part : undefined;
  useEffect(() => shows(part), [part]);

  const apps = optional.filter((a) => config.apps.includes(a.id) && !a.pretends);
  const left = optional.filter((a) => config.apps.includes(a.id) && a.pretends).map((a) => a.name);
  const owners = [...new Set(apps.map(setUpIn).filter((a) => a !== undefined))];

  const connect = async () => {
    const found = await choose();
    if (found) setPlugged(found);
    setState({ is: found ? "ready" : "missed" });
  };

  /** Whoever was `asked` already may have said "later". */
  const start = async (port: SerialPort, answers: Answers, asked: AppManifest[] = []) => {
    const open = owners.find((a) => !asked.includes(a) && !isSetUp(a, answers));
    if (open) return ask(open, (now) => void start(port, now, [...asked, open]));
    const given = Object.entries(answers).filter(([id, answer]) => answer && owners.some((a) => id.startsWith(`${a.id}.`)));
    setState({ is: "busy", part: 0 });
    try {
      await install(port, { apps: apps.map((a) => a.id), settings: Object.fromEntries(given), stations: packed }, (part) =>
        setState({ is: "busy", part }),
      );
      setState({ is: "done" });
      done({ ...config, settings: answers, at: Date.now() });
    } catch (e) {
      if (!(e instanceof Problem)) console.error(e);
      setState({ is: "failed", why: e instanceof Problem ? e.message : "It stopped halfway. Plug the knob in again and retry." });
    }
  };

  // It restarts at the end, and is gone for a moment.
  const busy = part !== undefined;
  const ready = plugged && !plugged.flipped ? plugged.port : undefined;
  const [title, text] = words(state, plugged, left, installed ? `Last installed ${WHEN.format(installed.at)}.${news(config, installed)}` : undefined);
  return (
    <footer>
      <div className="install">
        <Plug is={busy || ready ? "here" : plugged ? "flipped" : "none"} />
        <div className="install-words" aria-live="polite">
          <h3>{title}</h3>
          <p>{text}</p>
        </div>
        <Button
          className="install-button"
          label={busy ? `${Math.floor(part * 100)}%` : !ready ? "Connect" : state.is === "done" ? "Install again" : "Install"}
          size="lg"
          variant={state.is === "done" ? "secondary" : "primary"}
          isDisabled={!supported || busy}
          onClick={() => void (ready ? start(ready, config.settings) : connect())}
        />
      </div>
    </footer>
  );
}

const WHEN = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "long", hour: "2-digit", minute: "2-digit" });

function words(state: State, plugged: Plugged | undefined, left: string[], last?: string): [string, string] {
  if (!supported) return ["Open this page in Chrome or Edge to install", "On a computer. Other browsers can’t reach the knob over USB."];
  switch (state.is) {
    case "busy":
      return ["Installing", "Keep the knob plugged in. It restarts by itself."];
    case "done":
      return ["It’s on your knob", "The screen shows what to do next, and so does the guide below."];
    case "failed":
      return ["That didn’t work", state.why];
  }
  if (plugged?.flipped) {
    return ["Turn the plug over", "It works one way up only. Unplug it at the knob, flip it, plug it back in and connect again."];
  }
  if (plugged) {
    return [
      "Your knob is connected",
      `${last ?? "This replaces what’s on it."} A knob that already runs these apps keeps its Wi-Fi.${left.length ? ` ${inWords.format(left)} isn’t ready yet, so it’s left out.` : ""}`,
    ];
  }
  if (state.is === "missed") return ["Not in the list?", "Unplug it at the knob, turn the plug over and plug it back in. It works one way up only."];
  return ["Connect your knob", `Plug it into this computer, then choose it in the list. ${last ?? ""}`];
}
