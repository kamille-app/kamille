const STAR_PATH =
  "M12 2.5l2.92 5.92 6.53.95-4.72 4.6 1.11 6.5L12 17.4l-5.84 3.07 1.11-6.5-4.72-4.6 6.53-.95L12 2.5z";

type StarState = "full" | "half" | "empty";

function starState(rating: number | null, index: number): StarState {
  if (rating == null) {
    return "empty";
  }
  if (rating >= index) {
    return "full";
  }
  if (rating >= index - 0.5) {
    return "half";
  }
  return "empty";
}

function StarGlyph({
  state,
  id,
  className,
}: {
  state: StarState;
  id: string;
  className: string;
}) {
  if (state === "full") {
    return (
      <svg aria-hidden className={className} viewBox="0 0 24 24">
        <path
          d={STAR_PATH}
          fill="var(--chart-3)"
          stroke="var(--chart-3)"
          strokeLinejoin="round"
          strokeWidth="1.2"
        />
      </svg>
    );
  }
  if (state === "half") {
    return (
      <svg aria-hidden className={className} viewBox="0 0 24 24">
        <defs>
          <linearGradient id={id}>
            <stop offset="50%" stopColor="var(--chart-3)" />
            <stop offset="50%" stopColor="transparent" />
          </linearGradient>
        </defs>
        <path
          d={STAR_PATH}
          fill={`url(#${id})`}
          stroke="var(--chart-3)"
          strokeLinejoin="round"
          strokeWidth="1.4"
        />
      </svg>
    );
  }
  return (
    <svg aria-hidden className={className} viewBox="0 0 24 24">
      <path
        d={STAR_PATH}
        fill="none"
        stroke="var(--muted-foreground)"
        strokeLinejoin="round"
        strokeWidth="1.4"
      />
    </svg>
  );
}

export function InlineStars({
  rating,
  idPrefix,
  showReadout = true,
}: {
  rating: number | null;
  idPrefix: string;
  showReadout?: boolean;
}) {
  if (rating == null) {
    return <span className="text-muted-foreground">Unrated</span>;
  }
  return (
    <span
      aria-label={`${rating.toFixed(1)} out of 5 stars`}
      className="inline-flex items-center gap-0.5"
    >
      {[1, 2, 3, 4, 5].map((index) => (
        <StarGlyph
          className="size-3"
          id={`${idPrefix}-${index}`}
          key={index}
          state={starState(rating, index)}
        />
      ))}
      {showReadout ? (
        <span className="ml-1 font-medium text-[11px] text-muted-foreground tabular-nums">
          {rating.toFixed(1)}
        </span>
      ) : null}
    </span>
  );
}

export function StarPicker({
  value,
  onChange,
  idPrefix = "rate",
}: {
  value: number | null;
  onChange: (next: number | null) => void;
  idPrefix?: string;
}) {
  return (
    <div
      aria-label="Rating"
      className="inline-flex items-center gap-1 pointer-coarse:gap-0"
      role="group"
    >
      {[1, 2, 3, 4, 5].map((index) => {
        const state = starState(value, index);
        const set = (next: number) => {
          onChange(value === next ? null : next);
        };
        return (
          <span
            className="relative inline-flex size-[22px] pointer-coarse:h-9 pointer-coarse:w-7 items-center justify-center"
            key={index}
          >
            <StarGlyph
              className="pointer-events-none size-5"
              id={`${idPrefix}-${index}`}
              state={state}
            />
            <button
              aria-label={`Rate ${index - 0.5} stars`}
              className="absolute inset-y-0 left-0 w-1/2 cursor-pointer"
              onClick={() => set(index - 0.5)}
              type="button"
            />
            <button
              aria-label={`Rate ${index} stars`}
              className="absolute inset-y-0 right-0 w-1/2 cursor-pointer"
              onClick={() => set(index)}
              type="button"
            />
          </span>
        );
      })}
    </div>
  );
}

export function ratingReadout(value: number | null): string {
  return value == null ? "Not rated" : `${value.toFixed(1)} / 5`;
}
