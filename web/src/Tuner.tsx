import { Button } from "@astryxdesign/core/Button";
import { Dialog, DialogHeader } from "@astryxdesign/core/Dialog";
import { EmptyState } from "@astryxdesign/core/EmptyState";
import { HStack } from "@astryxdesign/core/HStack";
import { IconButton } from "@astryxdesign/core/IconButton";
import { Layout, LayoutContent, LayoutFooter } from "@astryxdesign/core/Layout";
import { Link } from "@astryxdesign/core/Link";
import { List, ListItem } from "@astryxdesign/core/List";
import { createReorderable } from "@astryxdesign/core";
import { Selector } from "@astryxdesign/core/Selector";
import { Spinner } from "@astryxdesign/core/Spinner";
import { TextInput } from "@astryxdesign/core/TextInput";
import { Check, Play, Plus, Search, Square, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import { countries, countryName, type Found, here, search } from "./directory";
import { dress } from "./logo";
import { COMES_WITH, fits, isUsual, known, MOST, type Station } from "./stations";

interface Props {
  stations: Station[];
  change: (stations: Station[]) => void;
  close: () => void;
}

/** Long enough for someone to finish a word. */
const PAUSE = 300;
const ICON = { size: 18, strokeWidth: 2 };

type Results = { is: "busy" | "failed" } | { is: "here"; found: Found[] };

/** Asks the directory again whenever `about` changes. */
function useSearch(name: string, country: string | undefined): [Results, () => void] {
  const [results, setResults] = useState<Results>({ is: "busy" });
  const [tries, setTries] = useState(0);
  useEffect(() => {
    if (!name && !country) return;
    const stop = new AbortController();
    setResults({ is: "busy" });
    const start = setTimeout(
      () =>
        search(name ? { name } : { countrycode: country ?? "" }, stop.signal).then(
          (found) => setResults({ is: "here", found }),
          () => stop.signal.aborted || setResults({ is: "failed" }),
        ),
      name ? PAUSE : 0,
    );
    return () => {
      clearTimeout(start);
      stop.abort();
    };
  }, [name, country, tries]);
  return [results, () => setTries(tries + 1)];
}

/** Plays one at a time, here on the page. */
function useListen() {
  const audio = useRef<HTMLAudioElement>(null);
  const [on, setOn] = useState<{ url: string; is: "busy" | "here" | "failed" }>();
  const stop = () => {
    audio.current?.pause();
    audio.current?.removeAttribute("src");
    audio.current = null;
    setOn(undefined);
  };
  useEffect(() => stop, []);
  const toggle = (url: string) => {
    const was = on?.url === url && on.is !== "failed";
    stop();
    if (was) return;
    const playing = new Audio(url);
    audio.current = playing;
    setOn({ url, is: "busy" });
    const tell = (is: "here" | "failed") => audio.current === playing && setOn({ url, is });
    playing.play().then(
      () => tell("here"),
      () => tell("failed"),
    );
  };
  return { of: (url: string) => (on?.url === url ? on.is : undefined), toggle };
}

export function Tuner({ stations, change, close }: Props) {
  const [query, setQuery] = useState("");
  const [all, setAll] = useState<string[]>([]);
  const [country, setCountry] = useState<string>();
  const [adding, setAdding] = useState<ReadonlySet<string>>(new Set());
  const listen = useListen();
  const latest = useRef(stations);
  latest.current = stations;

  useEffect(() => {
    void countries()
      .catch((): string[] => [])
      .then((all) => {
        const at = here(all);
        setAll(all.includes(at) ? all : [at, ...all]);
        setCountry(at);
      });
  }, []);

  const name = query.trim();
  const [results, again] = useSearch(name, country);

  const has = (s: { name: string; url: string }) => stations.find((o) => o.url === s.url || known(o.name) === known(s.name));
  const remove = (s: Station) => change(stations.filter((o) => o !== s));

  const add = async (s: Found) => {
    setAdding((was) => new Set([...was, s.url]));
    const station = await dress(s);
    setAdding((was) => new Set([...was].filter((url) => url !== s.url)));
    const next = [...latest.current, station];
    if (fits(next)) {
      latest.current = next;
      change(next);
    }
  };

  const reorderable = createReorderable<string>({
    onReorder: ({ key, to }) => {
      const moved = stations.find((s) => s.url === key);
      if (moved) change(stations.filter((s) => s !== moved).toSpliced(to, 0, moved));
    },
  });

  const player = ({ name, url }: { name: string; url: string }) => {
    const is = listen.of(url);
    // The browser doesn't let a safe page play anything else.
    const can = url.startsWith("https:");
    return (
      <IconButton
        label={is === "failed" ? `${name} doesn’t play here` : is ? `Stop ${name}` : `Listen to ${name}`}
        tooltip={is === "failed" ? "It doesn’t play here, but it may on your speakers" : can ? undefined : "Only your speakers can play this one"}
        icon={is === "busy" ? <Spinner size="sm" /> : is === "here" ? <Square {...ICON} size={14} fill="currentColor" /> : <Play {...ICON} size={16} fill="currentColor" />}
        size="md"
        variant="ghost"
        isDisabled={!can}
        onClick={() => listen.toggle(url)}
      />
    );
  };

  const full = stations.length >= MOST;
  /** Known to work, and drawn for the knob. */
  const usual = COMES_WITH.filter((s) => (name ? known(s.name).includes(known(name)) : country === "NO" && !has(s)));
  const found = results.is === "here" ? results.found.filter((s) => name || !has(s)) : [];
  const offered: Found[] = [
    ...usual.map((s) => ({ ...s, favicon: "", about: "Comes with the knob" })),
    ...found.filter((s) => !usual.some((u) => known(u.name) === known(s.name))),
  ];

  const offers = (
    <List density="compact" className="stations">
      {offered.map((s) => {
        const there = has(s);
        return (
          <ListItem
            key={s.url}
            startContent={<Offered station={s} />}
            label={s.name}
            description={s.about}
            endContent={
              <HStack gap={1}>
                {player(s)}
                <IconButton
                  label={there ? `Remove ${s.name}` : `Add ${s.name}`}
                  icon={there ? <Check {...ICON} /> : <Plus {...ICON} />}
                  size="md"
                  variant={there ? "ghost" : "secondary"}
                  isLoading={adding.has(s.url)}
                  isDisabled={there ? stations.length === 1 : full}
                  onClick={() => (there ? remove(there) : void add(s))}
                />
              </HStack>
            }
          />
        );
      })}
    </List>
  );

  return (
    <Dialog isOpen onOpenChange={close} purpose="info" width={560} maxHeight="min(840px, 100dvh - 32px)" padding={6}>
      <Layout
        header={
          <DialogHeader title="Your stations" subtitle="Turn the knob to go through them, in this order." onOpenChange={close} />
        }
        content={
          <LayoutContent className="tuner">
            <TextInput
              label="Find a station"
              isLabelHidden
              placeholder="Find a station, like BBC or Jazz"
              size="lg"
              startIcon={<Search {...ICON} />}
              hasClear
              hasSpellCheck={false}
              autoComplete="off"
              value={query}
              onChange={setQuery}
            />
            {!name && (
              <section>
                <header>
                  <h3>On your knob</h3>
                  <span className="count">
                    {stations.length} of {MOST}
                  </span>
                </header>
                <List density="compact" className="stations" reorderable={reorderable}>
                  {stations.map((s) => (
                    <ListItem
                      key={s.url}
                      itemKey={s.url}
                      startContent={<Logo src={s.logo} />}
                      label={s.name}
                      endContent={
                        <HStack gap={1}>
                          {player(s)}
                          <IconButton
                            label={`Remove ${s.name}`}
                            icon={<X {...ICON} />}
                            size="md"
                            variant="ghost"
                            isDisabled={stations.length === 1}
                            onClick={() => remove(s)}
                          />
                        </HStack>
                      }
                    />
                  ))}
                </List>
              </section>
            )}
            <section>
              <header>
                <h3>{name ? "Found" : "Popular in"}</h3>
                {!name && (
                  <Selector
                    label="Country"
                    isLabelHidden
                    variant="ghost"
                    hasSearch
                    options={all.map((value) => ({ value, label: countryName(value) }))}
                    value={country}
                    onChange={setCountry}
                  />
                )}
              </header>
              {full && <p>That’s as many as the knob holds. Remove one to add another.</p>}
              {offers}
              {results.is === "busy" && (
                <div className="tuner-wait">
                  <Spinner />
                </div>
              )}
              {results.is === "failed" && (
                <EmptyState
                  isCompact
                  title="The list of stations didn’t answer"
                  actions={<Button label="Try again" onClick={again} />}
                />
              )}
              {results.is === "here" && offered.length === 0 && (
                <EmptyState isCompact title={name ? "Nothing by that name" : "Nothing more here"} description="Try another name or country." />
              )}
              {results.is === "here" && (
                <p className="tuner-source">
                  From{" "}
                  <Link href="https://www.radio-browser.info" isExternalLink hasUnderline>
                    Radio Browser
                  </Link>
                  , which anyone can add to.
                </p>
              )}
            </section>
          </LayoutContent>
        }
        footer={
          <LayoutFooter>
            <HStack gap={2} justify="end">
              {!isUsual(stations) && <Button label="Start over" size="lg" variant="ghost" onClick={() => change(COMES_WITH)} />}
              <Button label="Done" size="lg" variant="primary" onClick={close} />
            </HStack>
          </LayoutFooter>
        }
      />
    </Dialog>
  );
}

const Logo = ({ src }: { src?: string }) => <span className="station-logo">{src && <img src={src} alt="" />}</span>;

/** As it would look on the knob, once it's in sight. */
function Offered({ station }: { station: Found }) {
  const [logo, setLogo] = useState<string>();
  const place = useRef<HTMLDivElement>(null);
  useEffect(() => {
    let gone = false;
    const seen = new IntersectionObserver(([is]) => {
      if (!is?.isIntersecting) return;
      seen.disconnect();
      void dress(station).then((s) => gone || setLogo(s.logo));
    });
    if (place.current) seen.observe(place.current);
    return () => {
      gone = true;
      seen.disconnect();
    };
  }, [station.url]);
  return (
    <div ref={place}>
      <Logo src={logo} />
    </div>
  );
}
