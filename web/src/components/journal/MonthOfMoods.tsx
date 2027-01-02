import { ChevronLeft, ChevronRight } from "lucide-react";
import { MoodFace, moodName, moodTint } from "@/components/journal/Moods";
import { monthName } from "@/components/streak/streak-text";
import { Button } from "@/components/ui/button";
import { weekdayIndex } from "@/lib/habits/habits";
import {
  firstOfMonth,
  isEmptyNote,
  longDay,
  monthDays,
  monthsBefore,
  type Notes,
} from "@/lib/journal/journal";
import { addCalendarDays } from "@/lib/training-week/assemble";
import { cn } from "@/lib/utils";

/** A month of days: the mood as a face, a note without one as a dot. */
export function MonthOfMoods({
  month,
  selected,
  today,
  notes,
  onMonth,
  onSelect,
}: {
  /** Any day of it. */
  month: string;
  selected: string;
  today: string;
  notes: Notes;
  onMonth: (month: string) => void;
  onSelect: (day: string) => void;
}) {
  const days = monthDays(month);
  const written = days.filter((day) => {
    const note = notes.get(day);
    return note && !isEmptyNote(note);
  }).length;
  const next = addCalendarDays(days[days.length - 1]!, 1);
  return (
    <section aria-label="Month" className="flex flex-col gap-2">
      <div className="flex items-center justify-between gap-2">
        <h2 aria-live="polite" className="font-medium text-sm">
          {monthName(firstOfMonth(month))}
          <span className="ml-2 font-normal text-muted-foreground">
            {written} {written === 1 ? "day" : "days"}
          </span>
        </h2>
        <span className="-mr-1.5 flex">
          <Button
            aria-label="Month before"
            onClick={() => onMonth(monthsBefore(firstOfMonth(month), 1))}
            size="icon-sm"
            type="button"
            variant="ghost"
          >
            <ChevronLeft />
          </Button>
          <Button
            aria-label="Month after"
            disabled={next > today}
            onClick={() => onMonth(next)}
            size="icon-sm"
            type="button"
            variant="ghost"
          >
            <ChevronRight />
          </Button>
        </span>
      </div>
      <div
        aria-hidden="true"
        className="grid grid-cols-7 text-center text-muted-foreground text-xs"
      >
        {["M", "T", "W", "T", "F", "S", "S"].map((letter, index) => (
          <span key={`${letter}${index}`}>{letter}</span>
        ))}
      </div>
      <ol className="grid grid-cols-7 gap-1">
        {days.map((day, index) => {
          const note = notes.get(day);
          const mood = note?.mood ?? null;
          const plain = !mood && !!note?.text.trim();
          return (
            <li
              key={day}
              style={
                index === 0
                  ? { gridColumnStart: weekdayIndex(day) + 1 }
                  : undefined
              }
            >
              <button
                aria-current={day === today ? "date" : undefined}
                aria-label={[
                  longDay(day, today),
                  mood && moodName(mood),
                  plain && "note",
                ]
                  .filter(Boolean)
                  .join(", ")}
                aria-pressed={day === selected}
                className={cn(
                  "flex h-12 w-full flex-col items-center justify-center gap-0.5 rounded-xl text-xs outline-none transition-colors focus-visible:ring-2 focus-visible:ring-ring disabled:text-muted-foreground/60",
                  mood ? moodTint(mood) : "enabled:hover:bg-foreground/5",
                  day === selected && "ring-2 ring-primary"
                )}
                disabled={day > today}
                onClick={() => onSelect(day)}
                type="button"
              >
                <span
                  className={cn(
                    "metric leading-4",
                    day === today && "font-bold"
                  )}
                >
                  {Number(day.slice(8))}
                </span>
                <span className="grid h-4 place-items-center">
                  {mood ? (
                    <MoodFace className="size-4" mood={mood} />
                  ) : plain ? (
                    <span className="size-1.5 rounded-full bg-foreground/50" />
                  ) : null}
                </span>
              </button>
            </li>
          );
        })}
      </ol>
    </section>
  );
}
