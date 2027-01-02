/**
 * Take B of the journal: one day at a time, with the note on top of what
 * Kamille recorded, and ways back to other days: the month, a search over
 * both, and the same date earlier.
 */
import {
  BookOpen,
  CalendarDays,
  ChevronLeft,
  ChevronRight,
  Clapperboard,
  Dumbbell,
  ListChecks,
  type LucideIcon,
  Moon,
  Utensils,
} from "lucide-react";
import { useState } from "react";
import {
  type Fact,
  factText,
  sampleFacts,
} from "@/components/journal/journal-fixture";
import { JournalSearch, Marked } from "@/components/journal/JournalSearch";
import { MonthOfMoods } from "@/components/journal/MonthOfMoods";
import { MoodFace, moodName } from "@/components/journal/Moods";
import { NoteEditor } from "@/components/journal/NoteEditor";
import type { JournalState } from "@/components/journal/use-journal";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { PageHeader } from "@/components/layout/PageHeader";
import { monthName } from "@/components/streak/streak-text";
import { Button } from "@/components/ui/button";
import {
  longDay,
  type Note,
  onThisDay,
  searchNotes,
} from "@/lib/journal/journal";
import { addCalendarDays } from "@/lib/training-week/assemble";
import { cn } from "@/lib/utils";

const FACT_ICONS: Record<Fact["kind"], LucideIcon> = {
  sleep: Moon,
  workout: Dumbbell,
  food: Utensils,
  book: BookOpen,
  film: Clapperboard,
  tasks: ListChecks,
};

export function JournalDays({
  state,
  initialDay = state.today,
}: {
  state: JournalState;
  initialDay?: string;
}) {
  const { today, notes } = state;
  const [day, setDay] = useState(initialDay);
  const [month, setMonth] = useState(initialDay);
  const [query, setQuery] = useState("");
  // Phones only: from `lg` up the month is always there.
  const [monthOpen, setMonthOpen] = useState(false);
  const go = (next: string) => {
    setDay(next);
    setMonth(next);
    setQuery("");
    setMonthOpen(false);
  };
  return (
    <div className="flex min-w-0 flex-col gap-6">
      <DocumentTitle parts={["Journal"]} />
      <PageHeader
        subtitle="Your words beside what Kamille recorded"
        title="Journal"
      />
      <div className="grid min-w-0 gap-x-8 gap-y-5 lg:grid-cols-[minmax(0,1fr)_20rem] lg:items-start">
        <aside
          aria-label="Find a day"
          className="flex min-w-0 flex-col gap-4 lg:order-2"
        >
          <div className="flex items-center gap-2">
            <JournalSearch
              onChange={setQuery}
              placeholder="Search notes and activities"
              value={query}
            />
            <Button
              aria-expanded={monthOpen}
              aria-label={monthName(month)}
              className="size-10 lg:hidden"
              onClick={() => setMonthOpen(!monthOpen)}
              size="icon"
              type="button"
              variant="outline"
            >
              <CalendarDays />
            </Button>
          </div>
          <div
            className={cn(
              "surface-content rounded-[1.25rem] p-4",
              !monthOpen && "max-lg:hidden"
            )}
          >
            <MonthOfMoods
              month={month}
              notes={notes}
              onMonth={setMonth}
              onSelect={go}
              selected={day}
              today={today}
            />
          </div>
        </aside>
        {query.trim() ? (
          <Results
            found={searchNotes(notes, { query, mood: null }, factText)}
            onOpen={go}
            query={query}
            today={today}
          />
        ) : (
          <Day day={day} onGo={go} state={state} />
        )}
      </div>
    </div>
  );
}

function Day({
  day,
  state,
  onGo,
}: {
  day: string;
  state: JournalState;
  onGo: (day: string) => void;
}) {
  const { today, notes } = state;
  const facts = sampleFacts(day);
  const earlier = onThisDay(notes, day);
  return (
    <div className="flex min-w-0 flex-col gap-6">
      <div className="grid gap-3">
        <div className="flex items-center justify-between gap-2">
          <h2 className="font-semibold text-lg">{longDay(day, today)}</h2>
          <span className="flex items-center gap-1">
            {day === today ? null : (
              <Button
                onClick={() => onGo(today)}
                size="sm"
                type="button"
                variant="outline"
              >
                Today
              </Button>
            )}
            <Button
              aria-label="Day before"
              onClick={() => onGo(addCalendarDays(day, -1))}
              size="icon-sm"
              type="button"
              variant="ghost"
            >
              <ChevronLeft />
            </Button>
            <Button
              aria-label="Day after"
              disabled={day >= today}
              onClick={() => onGo(addCalendarDays(day, 1))}
              size="icon-sm"
              type="button"
              variant="ghost"
            >
              <ChevronRight />
            </Button>
          </span>
        </div>
        <NoteEditor day={day} key={day} state={state}>
          {facts.length > 0 ? <Facts facts={facts} /> : null}
        </NoteEditor>
      </div>
      {earlier.length > 0 ? (
        <section aria-label="On this day" className="grid gap-3">
          <h2 className="font-semibold text-lg">On this day</h2>
          <ul className="surface-content divide-y divide-border rounded-[1.25rem]">
            {earlier.map(({ ago, note }) => (
              <DayLine
                heading={ago}
                key={note.day}
                note={note}
                onOpen={() => onGo(note.day)}
                today={today}
              />
            ))}
          </ul>
        </section>
      ) : null}
    </div>
  );
}

/** What was recorded, under the note: small, because the note comes first. */
function Facts({ facts }: { facts: Fact[] }) {
  return (
    <ul
      aria-label="Recorded that day"
      className="mx-5 mb-4 grid grid-cols-2 gap-x-6 gap-y-3 border-border border-t pt-4 sm:mx-6 sm:grid-cols-3"
    >
      {facts.map(({ kind, title, detail }) => {
        const Icon = FACT_ICONS[kind];
        return (
          <li className="flex min-w-0 items-start gap-2.5" key={kind}>
            <Icon
              aria-hidden="true"
              className="mt-0.5 size-4 shrink-0 text-muted-foreground"
            />
            <span className="min-w-0 text-sm leading-5">
              <span className="block truncate font-medium">{title}</span>
              <span className="metric block truncate text-muted-foreground">
                {detail}
              </span>
            </span>
          </li>
        );
      })}
    </ul>
  );
}

/** One day in a list, with a line of what was recorded. Opens that day. */
export function DayLine({
  note,
  heading,
  today,
  query = "",
  onOpen,
}: {
  note: Note;
  heading?: string;
  today: string;
  query?: string;
  onOpen: () => void;
}) {
  const facts = factText(note.day);
  return (
    <li>
      <button
        className="grid w-full gap-1.5 px-5 py-4 text-left outline-none transition-colors hover:bg-accent/40 focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset sm:px-6"
        onClick={onOpen}
        type="button"
      >
        <span className="flex items-center gap-2 text-sm">
          {heading ? <span className="font-medium">{heading}</span> : null}
          <span className={heading ? "text-muted-foreground" : "font-medium"}>
            {longDay(note.day, today)}
          </span>
          {note.mood ? (
            <span className="ml-auto text-muted-foreground">
              <MoodFace className="size-5" mood={note.mood} />
              <span className="sr-only">{moodName(note.mood)}</span>
            </span>
          ) : null}
        </span>
        <span className="whitespace-pre-line leading-6">
          <Marked query={query} text={note.text} />
        </span>
        {facts ? (
          <span className="metric text-muted-foreground text-sm">
            <Marked query={query} text={facts} />
          </span>
        ) : null}
      </button>
    </li>
  );
}

function Results({
  found,
  query,
  today,
  onOpen,
}: {
  found: Note[];
  query: string;
  today: string;
  onOpen: (day: string) => void;
}) {
  return (
    <section aria-label="Search results" className="grid gap-3">
      <h2 aria-live="polite" className="font-semibold text-lg">
        {found.length === 0
          ? "No days like that"
          : `${found.length} ${found.length === 1 ? "day" : "days"}`}
      </h2>
      {found.length > 0 ? (
        <ul className="surface-content divide-y divide-border rounded-[1.25rem]">
          {found.map((note) => (
            <DayLine
              key={note.day}
              note={note}
              onOpen={() => onOpen(note.day)}
              query={query}
              today={today}
            />
          ))}
        </ul>
      ) : null}
    </section>
  );
}
