import { known, spell } from "./stations";

/** Radio Browser, which everyone can add stations to: https://www.radio-browser.info */
const SERVERS = ["all", "de1", "fi1"].map((s) => `https://${s}.api.radio-browser.info/json/`);
/** Fetches pictures from sites that don't let other pages have them. */
const PICTURES = "https://wsrv.nl/";
const ENOUGH = 40;
const LONGEST_NAME = 32;
const LONGEST_URL = 300;

/** One that could go on the knob. */
export interface Found {
  name: string;
  url: string;
  /** Where its picture is, if it has one. */
  favicon: string;
  about: string;
}

interface Listed {
  name: string;
  url_resolved: string;
  favicon: string;
  tags: string;
  codec: string;
  hls: number;
  countrycode: string;
}

async function ask<T>(path: string, signal?: AbortSignal): Promise<T> {
  let failed: unknown;
  for (const server of SERVERS) {
    try {
      const got = await fetch(server + path, { signal });
      if (got.ok) return (await got.json()) as T;
      failed = new Error(`${got.status} from ${server}`);
    } catch (e) {
      if (signal?.aborted) throw e;
      failed = e;
    }
  }
  throw failed;
}

const named = new Intl.DisplayNames("en", { type: "region" });

/** Those with the most stations first. */
export async function countries(): Promise<string[]> {
  const all = await ask<{ name: string }[]>("countrycodes?order=stationcount&reverse=true&hidebroken=true");
  return all.map((c) => c.name).filter((c) => /^[A-Z]{2}$/.test(c));
}

export const countryName = (code: string) => named.of(code) ?? code;

/** Where this is, going by the clock, as many use their computer in English. */
export function here(among: string[]): string {
  const zone = Intl.DateTimeFormat().resolvedOptions().timeZone;
  type Zoned = Intl.Locale & { getTimeZones?(): string[] | undefined };
  const by = among.find((c) => (new Intl.Locale(`und-${c}`) as Zoned).getTimeZones?.()?.includes(zone));
  return by ?? new Intl.Locale(navigator.language).maximize().region ?? "US";
}

export async function search(what: { name: string } | { countrycode: string }, signal?: AbortSignal): Promise<Found[]> {
  const asked = new URLSearchParams({ ...what, hidebroken: "true", order: "clickcount", reverse: "true", limit: "100" });
  const all = await ask<Listed[]>(`stations/search?${asked}`, signal);
  const seen = new Set<string>();
  const out: Found[] = [];
  for (const s of all) {
    const name = tidy(spell(s.name));
    const url = s.url_resolved.trim();
    // What speakers can play, and what fits on the knob.
    const plays = !s.hls && /^(MP3|AAC\+?)$/.test(s.codec) && /^https?:\/\/\S+$/.test(url) && url.length <= LONGEST_URL;
    if (!plays || !name || seen.has(known(name))) continue;
    seen.add(known(name));
    const tags = s.tags.split(",").map((t) => t.trim()).filter((t) => t && t.length < 20).slice(0, 2);
    const country = "name" in what && s.countrycode ? [countryName(s.countrycode)] : [];
    out.push({ name, url, favicon: s.favicon.trim(), about: [...country, ...tags].join(" · ") });
    if (out.length === ENOUGH) break;
  }
  return out;
}

/** Without how it's sent, which people add to tell their entries apart. */
export function tidy(name: string): string {
  const short = name
    .replace(/[([][^)\]]*\b(aac\+?|mp3|ogg|hq|hi-?fi|\d+\s*k(bps?)?|stream|live)\b[^)\]]*[)\]]/gi, " ")
    .replace(/\b(aac\+?|mp3)\s+(\d+\s*k?(bps?)?|hq)\b/gi, " ")
    .replace(/\b\d+\s*k(bps|bit\/s|b)?\b/gi, " ")
    .replace(/[\s|-]+(aac\S*|opus)(\s+hd)?\s*$/i, "")
    .replace(/^[^\p{L}\p{N}]+|[\s\-–|:,/_~]+$/gu, "")
    .replace(/^\d\s*[-–.]\s*(?=\p{L})/u, "")
    .replace(/\s+/g, " ")
    .trim();
  if (short.length <= LONGEST_NAME) return short;
  // The name comes first, and then what they say of themselves.
  const [first = ""] = /^.{3,}?(?=\s[-–|:~@]+\s|:\s|$)/.exec(short) ?? [];
  return first.length <= LONGEST_NAME ? first : `${first.slice(0, LONGEST_NAME - 1).replace(/\s+\S*$/, "")}…`;
}

export const picture = (url: string, side: number) =>
  `${PICTURES}?${new URLSearchParams({ url, w: String(side), h: String(side), fit: "inside", we: "", output: "png" })}`;
