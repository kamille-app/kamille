import { Check } from "lucide-react";
import { shortDay, weekday } from "@/components/streak/streak-text";
import type { HabitDay, HabitDayState } from "@/lib/habits/habits";
import { cn } from "@/lib/utils";

const STATE_WORDS: Record<HabitDayState, string> = {
  done: "done",
  open: "not yet",
  missed: "not done",
  off: "not planned",
  ahead: "still to come",
};

/** "Sat, May 16, 6h 30m, not done" */
export const dayWords = ({ day, state, value }: HabitDay): string =>
  [weekday(day), shortDay(day), value, STATE_WORDS[state]]
    .filter(Boolean)
    .join(", ");

/** "Stretch, Sat, May 16" */
export const tickLabel = (name: string, day: string): string =>
  `${name}, ${weekday(day)}, ${shortDay(day)}`;

/** The round mark of one day. Blue, so that orange stays the daily streak's. */
export const markClass = (state: HabitDayState) =>
  cn(
    "grid shrink-0 place-items-center rounded-full border-2 transition-colors",
    state === "done" && "border-primary bg-primary text-primary-foreground",
    state === "open" && "border-primary border-dashed",
    state === "missed" && "border-transparent bg-foreground/10",
    state === "off" && "border-transparent",
    state === "ahead" && "border-foreground/10"
  );

function MarkInside({ state }: { state: HabitDayState }) {
  if (state === "done") {
    return <Check aria-hidden="true" className="size-3/5" strokeWidth={3} />;
  }
  return state === "off" ? (
    <span className="size-1 rounded-full bg-foreground/25" />
  ) : (
    // What a click will do, for a pointer.
    <Check
      aria-hidden="true"
      className="size-3/5 opacity-0 transition-opacity group-hover/mark:opacity-60"
      strokeWidth={3}
    />
  );
}

/** A day someone ticks. The tap area is larger than the circle. */
export function DayTick({
  label,
  shown,
  onToggle,
  className,
}: {
  /** The habit and the day. Pressed says whether it is done. */
  label: string;
  shown: HabitDay;
  onToggle: () => void;
  className?: string;
}) {
  return (
    <button
      aria-label={label}
      aria-pressed={shown.state === "done"}
      className={cn(
        "group/mark relative outline-none after:absolute after:-inset-1.5 focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background disabled:pointer-events-none",
        markClass(shown.state),
        className
      )}
      data-state={shown.state}
      disabled={shown.state === "ahead"}
      onClick={onToggle}
      type="button"
    >
      <MarkInside state={shown.state} />
    </button>
  );
}

/** A day that ticked itself, or did not: nothing to press. */
export function DayDot({
  shown,
  className,
}: {
  shown: HabitDay;
  className?: string;
}) {
  return (
    <span
      className={cn(markClass(shown.state), className)}
      data-state={shown.state}
      title={shown.value ?? undefined}
    >
      {shown.state === "done" || shown.state === "off" ? (
        <MarkInside state={shown.state} />
      ) : null}
      <span className="sr-only">{dayWords(shown)}</span>
    </span>
  );
}
