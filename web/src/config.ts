import { type Answers, apps, inWords, optional } from "./apps";
import type { Station } from "./stations";

/** What there is to choose on this page. */
export interface Config {
  /** Those that can be left out, by id. */
  apps: string[];
  finish: Finish;
  /** Nothing while it's the list the knob comes with. */
  stations?: Station[];
  settings: Answers;
}

/** The last one that went onto a knob from this browser. */
export interface Installed extends Config {
  /** Milliseconds since 1970. */
  at: number;
}

/** Of the ring. `page.css` has their colors. */
export type Finish = "blue" | "black";

const KEY = "config";
const START: Config = { apps: ["radio", "sonos", "timer"], finish: "blue", settings: {} };

/** What this browser had last time. What's in the address counts for more: someone may have sent it. */
export function recall(): { config: Config; installed?: Installed } {
  const { installed, ...kept } = (read(KEY) ?? before()) as Partial<Config> & { installed?: Installed };
  const address = new URLSearchParams(location.search);
  const config = { ...START, ...kept };
  if (!Array.isArray(config.apps)) config.apps = START.apps;
  if (!Array.isArray(config.stations)) delete config.stations;
  const asked = address.get("apps")?.split(",") ?? config.apps;
  const finish = address.get("finish") === "black" ? "black" : address.has("apps") ? "blue" : config.finish;
  return { config: { ...config, apps: optional.map((a) => a.id).filter((id) => asked.includes(id)), finish }, installed };
}

/** Also puts it in the address, to send to someone. */
export function remember(config: Config, installed?: Installed) {
  try {
    history.replaceState(null, "", `?apps=${config.apps.join(",")}${config.finish === "black" ? "&finish=black" : ""}`);
    localStorage.setItem(KEY, JSON.stringify({ ...open(config), installed: installed && open(installed) }));
  } catch {
    // Not everywhere it may. Then it lasts as long as the page.
  }
}

function read(key: string): object | undefined {
  try {
    const all: unknown = JSON.parse(localStorage.getItem(key) ?? "null");
    return all && typeof all === "object" ? all : undefined;
  } catch {
    return undefined;
  }
}

/** The page used to keep these two by themselves. */
function before() {
  const [stations, settings] = [read("stations"), read("settings")];
  return { ...(Array.isArray(stations) && { stations }), ...(settings && { settings }) };
}

/** Without the secrets. Those only last as long as the page. */
function open<C extends Config>(config: C): C {
  const secret = new Set(apps.flatMap((a) => a.settings.filter((s) => s.kind === "secret").map((s) => `${a.id}.${s.key}`)));
  return { ...config, settings: Object.fromEntries(Object.entries(config.settings).filter(([id]) => !secret.has(id))) };
}

/** What a knob would get that it didn't get last time, in words. */
export function news(config: Config, installed: Installed): string {
  const names = (ids: string[], without: string[]) =>
    optional.filter((a) => !a.pretends && ids.includes(a.id) && !without.includes(a.id)).map((a) => a.name);
  const [more, less] = [names(config.apps, installed.apps), names(installed.apps, config.apps)];
  const parts = [more.length > 0 && `adds ${inWords.format(more)}`, less.length > 0 && `removes ${inWords.format(less)}`].filter((p) => p !== false);
  return parts.length > 0 ? ` This ${inWords.format(parts)}.` : "";
}
