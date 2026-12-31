import { Lock } from "lucide-react";
import type { ReactNode } from "react";
import { MoodPicker } from "@/components/journal/Moods";
import type { JournalState } from "@/components/journal/use-journal";
import { longDay, NOTE_LIMIT } from "@/lib/journal/journal";
import { cn } from "@/lib/utils";

/**
 * The note of one day. It grows with the text and has no save button: the
 * real page would save a moment after the last key.
 */
export function NoteEditor({
  day,
  state: { today, noteOf, write },
  children,
  className,
}: {
  day: string;
  state: JournalState;
  /** What follows the note in the same card. */
  children?: ReactNode;
  className?: string;
}) {
  const { text, mood } = noteOf(day);
  const isToday = day === today;
  const name = longDay(day, today);
  return (
    <section
      aria-label={name}
      className={cn(
        "surface-content flex min-w-0 flex-col rounded-[1.25rem]",
        className
      )}
    >
      <MoodPicker
        className="px-3 pt-3 sm:px-4"
        label={isToday ? "Mood today" : `Mood on ${name}`}
        onChange={(next) => write(day, { mood: next })}
        value={mood}
      />
      <textarea
        aria-label={isToday ? "Note for today" : `Note for ${name}`}
        className="field-sizing-content min-h-36 w-full resize-none bg-transparent px-5 py-3 text-[1.0625rem] leading-7 outline-none placeholder:text-muted-foreground sm:px-6"
        maxLength={NOTE_LIMIT}
        onChange={(event) => write(day, { text: event.target.value })}
        placeholder={
          isToday
            ? "What do you want to remember about today?"
            : "Nothing written that day. You still can."
        }
        value={text}
      />
      {children}
      <p className="flex items-center gap-1.5 px-5 pb-4 text-muted-foreground text-xs sm:px-6">
        <Lock aria-hidden="true" className="size-3.5" />
        Only you can read this
      </p>
    </section>
  );
}
