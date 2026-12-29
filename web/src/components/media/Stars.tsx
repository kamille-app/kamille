import { useId } from "react";
import { starState, type StarState } from "@/lib/dashboard/media-view";
import { cn } from "@/lib/utils";

const STAR_PATH =
  "M12 2.5l2.92 5.92 6.53.95-4.72 4.6 1.11 6.5L12 17.4l-5.84 3.07 1.11-6.5-4.72-4.6 6.53-.95L12 2.5z";

/** Five stars with halves, then the number. `rating` is 0.5 to 5. */
export function Stars({
  rating,
  size = "sm",
}: {
  rating: number;
  size?: "sm" | "md";
}) {
  const uid = useId();
  return (
    <span
      aria-label={`${rating.toFixed(1)} out of 5 stars`}
      className="inline-flex shrink-0 items-center gap-0.5"
      role="img"
    >
      {Array.from({ length: 5 }, (_, index) => {
        const state = starState(rating, index + 1);
        return (
          <Star
            gradientId={`${uid}-${index}`}
            key={state + index}
            size={size}
            state={state}
          />
        );
      })}
      <span
        aria-hidden="true"
        className={cn(
          "ml-1 font-semibold text-muted-foreground tabular-nums",
          size === "md" ? "text-xs" : "text-[11px]"
        )}
      >
        {rating.toFixed(1)}
      </span>
    </span>
  );
}

function Star({
  state,
  gradientId,
  size,
}: {
  state: StarState;
  gradientId: string;
  size: "sm" | "md";
}) {
  const fill =
    state === "full"
      ? "fill-chart-3 stroke-chart-3"
      : state === "half"
        ? "stroke-chart-3"
        : "fill-none stroke-muted-foreground";
  return (
    <svg
      aria-hidden="true"
      className={cn(size === "md" ? "size-3.5" : "size-3", fill)}
      data-star={state}
      viewBox="0 0 24 24"
    >
      {state === "half" ? (
        <defs>
          <linearGradient id={gradientId}>
            <stop offset="50%" stopColor="var(--chart-3)" />
            <stop offset="50%" stopColor="transparent" />
          </linearGradient>
        </defs>
      ) : null}
      <path
        d={STAR_PATH}
        fill={state === "half" ? `url(#${gradientId})` : undefined}
        strokeLinejoin="round"
        strokeWidth={state === "full" ? 1.2 : 1.4}
      />
    </svg>
  );
}
