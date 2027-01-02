import baked from "../../crates/shell/baked/apps.json";

export interface Setting {
  key: string;
  label: string;
  kind: string;
  help: string;
  /** Shown in the field while it's empty. */
  example: string;
  /** How many characters it has, if that never varies. */
  length: number | null;
  /** How to get one. A web address becomes a link, and `this` something to copy. */
  steps: string[];
  optional: boolean;
}

/** What `crates/bake` writes from every `app.toml`, in launcher order. */
export interface AppManifest {
  id: string;
  name: string;
  about: string;
  /** A `data:` picture. */
  icon: string;
  group: string | null;
  system: boolean;
  /** Not finished, so a real knob doesn't get it. */
  pretends: boolean;
  /** Only on the page if the address asks for it. */
  unlisted: boolean;
  /** Without one it works behind the others. */
  screen: boolean;
  /** What its screen is made of, if other things look after that. */
  shows?: string;
  /** The gesture that brings it up from anywhere. */
  role?: string;
  gives: string[];
  needs: string[];
  permissions: string[];
  settings: Setting[];
  /** The app whose settings it goes by, too. */
  shares?: string;
}

export const apps: AppManifest[] = baked;
export const optional = apps.filter((a) => !a.system);
export const inWords = new Intl.ListFormat("en");
/** What the list of stations is for. */
export const radio = apps.find((a) => a.shows === "stations");

/** Those there's a choice about, the way the page lists them. */
export const groups = [
  { id: "listen", name: "Music and audio" },
  { id: "time", name: "Time" },
  { id: "around", name: "Home and travel" },
  { id: "play", name: "Games" },
].map((g) => ({ ...g, apps: optional.filter((a) => a.group === g.id) }));

/** The app with the settings that `a` goes by, if a real knob gets it and there are any. */
export function setUpIn(a: AppManifest): AppManifest | undefined {
  const owner = a.shares ? apps.find((b) => b.id === a.shares) : a;
  return !a.pretends && owner?.settings.length ? owner : undefined;
}

export const isSetUp = (owner: AppManifest, answers: Answers) => owner.settings.every((s) => answers[`${owner.id}.${s.key}`]);

/** What was typed for the settings, by `app.key`, the way the knob reads them. */
export type Answers = Record<string, string>;

export function inRole(role: string): AppManifest {
  const app = apps.find((a) => a.role === role);
  if (!app) throw new Error(`No app is the ${role}`);
  return app;
}

/** The set as the knob's code wants it: one bit per app. */
export function bits(chosen: ReadonlySet<string>): number {
  return apps.reduce((all, a, i) => (a.system || chosen.has(a.id) ? all | (1 << i) : all), 0);
}

/** An app that would give `a` what nothing chosen gives it yet. */
export function missing(a: AppManifest, chosen: ReadonlySet<string>): AppManifest | undefined {
  const given = new Set(apps.filter((b) => b.system || chosen.has(b.id)).flatMap((b) => b.gives));
  const need = a.needs.find((n) => !given.has(n));
  return need === undefined ? undefined : apps.find((b) => b.gives.includes(need));
}
