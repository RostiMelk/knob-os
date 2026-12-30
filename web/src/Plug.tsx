import { type Finish, Ring } from "./Ring";

export type Seen = "none" | "here" | "flipped";

/** Whether the knob is plugged in, as a picture. The words beside it say the same. */
export function Plug({ is, finish }: { is: Seen; finish: Finish }) {
  return (
    <div className="plug" data-is={is} aria-hidden>
      <svg className="plug-end" width="20" height="28" viewBox="0 0 20 28">
        <path d="M10 18v24" stroke="var(--color-text-secondary)" strokeWidth="3" />
        <rect x="5" y="1" width="10" height="8" rx="2" fill="#a3a3ab" />
        <rect x="3" y="7" width="14" height="13" rx="4" fill="var(--color-text-secondary)" />
        <circle cx="7" cy="13.5" r="1.5" fill="var(--color-background-body)" />
      </svg>
      <div className="knob">
        <Ring finish={finish} />
        <div className="plug-screen">
          <svg width="20" height="20" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="2.25" strokeLinecap="round" strokeLinejoin="round">
            <path className="plug-tick" pathLength="1" d="m4.5 10.5 3.75 3.75 7.25-8" />
            <path className="plug-turn" pathLength="1" d="M16 10a6 6 0 1 1-2-4.5L16 7.5M16 3.5v4h-4" />
          </svg>
        </div>
      </div>
    </div>
  );
}
