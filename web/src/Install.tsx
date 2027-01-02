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
      setState({ is: "failed", why: e instanceof Problem ? e.message : "The knob lost its connection. Unplug it, plug it back in and try again." });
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
          label={busy ? `${Math.floor(part * 100)}%` : !ready ? "Connect" : state.is === "done" ? "Reinstall" : "Install"}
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
  if (!supported) return ["Open this page in Chrome or Edge", "You can only install over USB from Chrome or Edge on a computer."];
  switch (state.is) {
    case "busy":
      return ["Installing…", "Keep the knob plugged in. It restarts when it’s done."];
    case "done":
      return ["Knob OS is installed", "Follow the steps on the knob to finish setting it up."];
    case "failed":
      return ["Couldn’t install", state.why];
  }
  if (plugged?.flipped) {
    return ["Flip the USB plug", "The knob has two chips, and this is the wrong one. Unplug the cable from the knob, flip it, plug it back in and click Connect."];
  }
  if (plugged) {
    return [
      "Knob connected",
      `${last ?? "Installing replaces the software on the knob."} If it already runs Knob OS, it keeps its Wi-Fi settings.${left.length ? ` ${inWords.format(left)} will be left out because it isn’t available yet.` : ""}`,
    ];
  }
  if (state.is === "missed") return ["Knob not in the list?", "Unplug the cable from the knob, flip it, plug it back in and try again."];
  return ["Connect your knob", `Plug it into this computer with a USB cable, click Connect and choose it from the list. ${last ?? ""}`];
}
