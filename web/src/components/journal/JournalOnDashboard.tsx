/** The journal on the Dashboard: a line in Today, and take B's look back. */
import { Link } from "@tanstack/react-router";
import { ChevronRight, NotebookPen } from "lucide-react";
import { type FormEvent, useState } from "react";
import type { PreviewTheme, Take } from "@/components/explore/preview-search";
import { MoodFace, moodName } from "@/components/journal/Moods";
import type { JournalState } from "@/components/journal/use-journal";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { firstLine, longDay, onThisDay } from "@/lib/journal/journal";

/** Before there is a note, a place to start one. Then its first line. */
export function JournalToday({
  state: { today, noteOf, write },
  take,
  theme,
}: {
  state: JournalState;
  take: Take;
  theme: PreviewTheme;
}) {
  const [draft, setDraft] = useState("");
  const { text, mood } = noteOf(today);
  if (!text.trim()) {
    const submit = (event: FormEvent) => {
      event.preventDefault();
      if (draft.trim()) {
        write(today, { text: draft.trim() });
      }
    };
    return (
      <form
        className="flex items-center gap-2 border-border border-t pt-3"
        onSubmit={submit}
      >
        <NotebookPen
          aria-hidden="true"
          className="size-5 shrink-0 text-muted-foreground"
        />
        <Input
          aria-label="A line about today"
          onChange={(event) => setDraft(event.target.value)}
          placeholder="A line about today"
          value={draft}
        />
        <Button disabled={!draft.trim()} type="submit" variant="outline">
          Add
        </Button>
      </form>
    );
  }
  return (
    <div className="border-border border-t pt-2">
      <Link
        className="flex min-w-0 items-center gap-2.5 rounded-xl px-1 py-1.5 text-sm outline-none hover:bg-accent/60 focus-visible:ring-2 focus-visible:ring-ring"
        search={{ take, theme }}
        to="/preview/journal"
      >
        {mood ? (
          <span title={moodName(mood)}>
            <MoodFace className="size-5 shrink-0" mood={mood} />
            <span className="sr-only">{moodName(mood)}</span>
          </span>
        ) : (
          <NotebookPen
            aria-hidden="true"
            className="size-5 shrink-0 text-muted-foreground"
          />
        )}
        <span className="min-w-0 grow truncate">{firstLine(text)}</span>
        <ChevronRight
          aria-hidden="true"
          className="size-4 shrink-0 text-muted-foreground"
        />
      </Link>
    </div>
  );
}

/** The oldest note of this date. Nothing shows on a date without one. */
export function LookBack({
  state: { today, notes },
  take,
  theme,
}: {
  state: JournalState;
  take: Take;
  theme: PreviewTheme;
}) {
  const oldest = onThisDay(notes, today).at(-1);
  if (!oldest) {
    return null;
  }
  const { ago, note } = oldest;
  return (
    <Link
      className="surface-content grid gap-1.5 rounded-[1.25rem] px-4 py-4 outline-none transition-colors hover:bg-accent/40 focus-visible:ring-2 focus-visible:ring-ring"
      search={{ take, theme, day: note.day }}
      to="/preview/journal"
    >
      <span className="flex items-center gap-2 text-sm">
        <span className="font-medium">{ago} today</span>
        <span className="text-muted-foreground">
          {longDay(note.day, today)}
        </span>
        <ChevronRight
          aria-hidden="true"
          className="ml-auto size-4 shrink-0 text-muted-foreground"
        />
      </span>
      <span className="line-clamp-3 max-w-[75ch] leading-6">{note.text}</span>
    </Link>
  );
}
