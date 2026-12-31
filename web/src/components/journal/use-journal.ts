import { useCallback, useState } from "react";
import { SAMPLE_TODAY } from "@/components/explore/sample-days";
import { sampleNotes } from "@/components/journal/journal-fixture";
import type { Note, Notes } from "@/lib/journal/journal";

export type JournalState = {
  today: string;
  notes: Notes;
  noteOf: (day: string) => Note;
  write: (day: string, part: Partial<Omit<Note, "day">>) => void;
};

/** The sample notes, kept in the page until it is loaded again. */
export function useJournal(take: "a" | "b"): JournalState {
  const [notes, setNotes] = useState<Notes>(() => sampleNotes(take));
  const noteOf = (day: string): Note =>
    notes.get(day) ?? { day, text: "", mood: null };
  const write = useCallback(
    (day: string, part: Partial<Omit<Note, "day">>) =>
      setNotes((before) =>
        new Map(before).set(day, {
          ...(before.get(day) ?? { day, text: "", mood: null }),
          ...part,
        })
      ),
    []
  );
  return { today: SAMPLE_TODAY, notes, noteOf, write };
}
