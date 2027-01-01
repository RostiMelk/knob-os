const MARKS = Array.from({ length: 60 }, (_, i) => i);

/** Sixty marks around a knob, the way its own screen has them. They're lit as far as it has come. */
export function Marks({ part }: { part?: number }) {
  return (
    <svg className="marks" data-shown={part !== undefined} viewBox="-120 -120 240 240" aria-hidden>
      {MARKS.map((i) => (
        <path key={i} d="M0 -109v-7" transform={`rotate(${i * 6})`} data-lit={part !== undefined && i < part * 60} />
      ))}
    </svg>
  );
}

interface RowProps {
  label: string;
  /** In words, for its end. */
  says: string;
  lit: number;
  of: number;
  /** It's nearly full. */
  tight: boolean;
}

/** The same in a row, for how much of something is taken. */
export function Row({ label, says, lit, of, tight }: RowProps) {
  return (
    <div className="taken">
      <span>{label}</span>
      <span>{says}</span>
      <div role="meter" aria-label={label} aria-valuemin={0} aria-valuemax={of} aria-valuenow={lit} aria-valuetext={says} data-tight={tight}>
        {Array.from({ length: of }, (_, i) => (
          <i key={i} data-lit={i < lit} />
        ))}
      </div>
    </div>
  );
}
