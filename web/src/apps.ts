import baked from "../../crates/shell/baked/apps.json";

/** What `crates/bake` writes from every `app.toml`, in launcher order. */
export interface AppManifest {
  id: string;
  name: string;
  about: string;
  /** A `data:` picture. */
  icon: string;
  system: boolean;
  /** Without one it works behind the others. */
  screen: boolean;
  gives: string[];
  needs: string[];
  permissions: string[];
  settings: { label: string; optional: boolean }[];
}

export const apps: AppManifest[] = baked;
export const optional = apps.filter((a) => !a.system);
export const system = apps.filter((a) => a.system);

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
