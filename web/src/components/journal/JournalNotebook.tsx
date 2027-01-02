/** Take A of the journal: today's note, and the earlier ones under it. */
import { Smile } from "lucide-react";
import { useState } from "react";
import { JournalSearch, Marked } from "@/components/journal/JournalSearch";
import { MoodFace, moodName, MoodPicker } from "@/components/journal/Moods";
import { NoteEditor } from "@/components/journal/NoteEditor";
import type { JournalState } from "@/components/journal/use-journal";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { PageHeader } from "@/components/layout/PageHeader";
import { Button } from "@/components/ui/button";
import { monthName, weekday } from "@/components/streak/streak-text";
import {
  byMonth,
  isSearching,
  longDay,
  type Note,
  type Search,
  searchNotes,
} from "@/lib/journal/journal";
import { cn } from "@/lib/utils";

export function JournalNotebook({ state }: { state: JournalState }) {
  const { today, notes } = state;
  const [search, setSearch] = useState<Search>({ query: "", mood: null });
  const [moodsOpen, setMoodsOpen] = useState(false);
  const [editing, setEditing] = useState<string>();
  const searching = isSearching(search);
  const found = searchNotes(notes, search).filter(
    ({ day }) => searching || day !== today
  );
  const months = byMonth(found);
  return (
    <div className="mx-auto flex w-full min-w-0 max-w-[820px] flex-col gap-6">
      <DocumentTitle parts={["Journal"]} />
      <PageHeader
        subtitle="A few lines about each day, for you alone"
        title="Journal"
      />
      {searching ? null : (
        <div className="grid gap-3">
          <h2 className="font-semibold text-lg">{longDay(today, today)}</h2>
          <NoteEditor day={today} state={state} />
        </div>
      )}
      <div className="flex flex-wrap items-center gap-2">
        <JournalSearch
          onChange={(query) => setSearch({ ...search, query })}
          placeholder="Search your notes"
          value={search.query}
        />
        <Button
          aria-expanded={moodsOpen}
          className="h-10"
          onClick={() => {
            setMoodsOpen(!moodsOpen);
            setSearch({ ...search, mood: null });
          }}
          type="button"
          variant="outline"
        >
          <Smile />
          Mood
        </Button>
        {moodsOpen ? (
          <MoodPicker
            className="w-full"
            label="Show one mood"
            onChange={(mood) => setSearch({ ...search, mood })}
            value={search.mood}
          />
        ) : null}
      </div>
      {searching ? (
        <p aria-live="polite" className="text-muted-foreground text-sm">
          {found.length === 0
            ? "No notes like that."
            : `${found.length} ${found.length === 1 ? "note" : "notes"}`}
        </p>
      ) : null}
      {months.map(([month, list]) => (
        <section
          aria-label={monthName(`${month}-01`)}
          className="grid gap-2"
          key={month}
        >
          <h2 className="font-semibold text-lg">{monthName(`${month}-01`)}</h2>
          <ol className="surface-content divide-y divide-border rounded-[1.25rem]">
            {list.map((note) =>
              editing === note.day ? (
                <li key={note.day}>
                  <NoteEditor
                    className="rounded-none border-0 bg-transparent shadow-none"
                    day={note.day}
                    state={state}
                  />
                </li>
              ) : (
                <EarlierNote
                  key={note.day}
                  note={note}
                  onEdit={() => setEditing(note.day)}
                  query={search.query}
                  today={today}
                />
              )
            )}
          </ol>
        </section>
      ))}
    </div>
  );
}

function EarlierNote({
  note: { day, text, mood },
  today,
  query,
  onEdit,
}: {
  note: Note;
  today: string;
  query: string;
  onEdit: () => void;
}) {
  return (
    <li>
      <button
        aria-label={`Edit ${longDay(day, today)}`}
        className={cn(
          "grid w-full grid-cols-[2.75rem_minmax(0,1fr)_1.25rem] gap-x-3 px-4 py-4 text-left outline-none transition-colors hover:bg-accent/40 focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset sm:gap-x-5 sm:px-6"
        )}
        onClick={onEdit}
        type="button"
      >
        <span className="flex flex-col items-center">
          <span className="metric font-semibold text-xl leading-6">
            {Number(day.slice(8))}
          </span>
          <span className="text-muted-foreground text-xs">{weekday(day)}</span>
        </span>
        <span className="whitespace-pre-line leading-6">
          <Marked query={query} text={text} />
        </span>
        {mood ? (
          <span className="text-muted-foreground" title={moodName(mood)}>
            <MoodFace className="size-5" mood={mood} />
            <span className="sr-only">{moodName(mood)}</span>
          </span>
        ) : null}
      </button>
    </li>
  );
}
