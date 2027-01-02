/**
 * The daily journal: one note and one optional mood for each day. Free of
 * React and the network so tests can cover it.
 */
import { addCalendarDays } from "@/lib/training-week/assemble";

/** From the worst to the best. A mood is never asked for. */
export const MOODS = ["rough", "low", "okay", "good", "great"] as const;
export type Mood = (typeof MOODS)[number];

export type Note = { day: string; text: string; mood: Mood | null };
export type Notes = ReadonlyMap<string, Note>;

export const NOTE_LIMIT = 20_000;

export const isEmptyNote = ({ text, mood }: Note): boolean =>
  text.trim() === "" && mood === null;

/** Newest first, without the days that have nothing. */
export const newestFirst = (notes: Notes): Note[] =>
  [...notes.values()]
    .filter((note) => !isEmptyNote(note))
    .sort((a, b) => b.day.localeCompare(a.day));

/** Lower case and without accents, letter for letter, so places still fit. */
function plain(text: string): string {
  return Array.from(text, (letter) => {
    const base = letter.normalize("NFD")[0]!.toLowerCase();
    return base.length === letter.length ? base : letter;
  }).join("");
}

export type Search = { query: string; mood: Mood | null };

export const isSearching = ({ query, mood }: Search): boolean =>
  query.trim() !== "" || mood !== null;

/** Each word has to be there, in the note or in what was recorded that day. */
export function searchNotes(
  notes: Notes,
  { query, mood }: Search,
  recorded: (day: string) => string = () => ""
): Note[] {
  const words = plain(query).split(/\s+/).filter(Boolean);
  return newestFirst(notes).filter((note) => {
    const text = plain(`${note.text} ${recorded(note.day)}`);
    return (
      (mood === null || note.mood === mood) &&
      words.every((word) => text.includes(word))
    );
  });
}

export type Piece = { text: string; found: boolean };

/** `text` cut where the words of `query` are, to mark them. */
export function markWords(text: string, query: string): Piece[] {
  const words = plain(query).split(/\s+/).filter(Boolean);
  const low = plain(text);
  const pieces: Piece[] = [];
  let from = 0;
  while (from < text.length) {
    let at = -1;
    let length = 0;
    for (const word of words) {
      const place = low.indexOf(word, from);
      if (
        place >= 0 &&
        (at < 0 || place < at || (place === at && word.length > length))
      ) {
        at = place;
        length = word.length;
      }
    }
    if (at < 0) {
      break;
    }
    if (at > from) {
      pieces.push({ text: text.slice(from, at), found: false });
    }
    pieces.push({ text: text.slice(at, at + length), found: true });
    from = at + length;
  }
  if (from < text.length) {
    pieces.push({ text: text.slice(from), found: false });
  }
  return pieces;
}

const DAYS_IN = (year: number, month: number) =>
  new Date(Date.UTC(year, month, 0)).getUTCDate();

/** The same date some months ago, or the last day of a shorter month. */
export function monthsBefore(day: string, months: number): string {
  const [year, month, date] = day.split("-").map(Number);
  const index = year! * 12 + (month! - 1) - months;
  const toYear = Math.floor(index / 12);
  const toMonth = (index % 12) + 1;
  const toDate = Math.min(date!, DAYS_IN(toYear, toMonth));
  return [toYear, toMonth, toDate]
    .map((part) => String(part).padStart(2, "0"))
    .join("-");
}

/** Notes of this date a month, six months and one to ten years ago. */
export function onThisDay(
  notes: Notes,
  day: string
): { ago: string; note: Note }[] {
  const steps = [
    { months: 1, ago: "A month ago" },
    { months: 6, ago: "Six months ago" },
    ...Array.from({ length: 10 }, (_, index) => ({
      months: 12 * (index + 1),
      ago: index === 0 ? "A year ago" : `${index + 1} years ago`,
    })),
  ];
  return steps.flatMap(({ months, ago }) => {
    const note = notes.get(monthsBefore(day, months));
    return note && note.text.trim() ? [{ ago, note }] : [];
  });
}

/** The notes of each month, `YYYY-MM`, in the order they come. */
export function byMonth(notes: readonly Note[]): [string, Note[]][] {
  const months = new Map<string, Note[]>();
  for (const note of notes) {
    const month = note.day.slice(0, 7);
    const list = months.get(month);
    if (list) {
      list.push(note);
    } else {
      months.set(month, [note]);
    }
  }
  return [...months];
}

export const firstOfMonth = (day: string) => `${day.slice(0, 7)}-01`;

/** Every day of the month `day` is in. */
export function monthDays(day: string): string[] {
  const first = firstOfMonth(day);
  return Array.from({ length: 31 }, (_, index) =>
    addCalendarDays(first, index)
  ).filter((each) => each.slice(0, 7) === first.slice(0, 7));
}

/** "Saturday, May 16", with the year when it is another one. */
export function longDay(day: string, today: string): string {
  const [year, month, date] = day.split("-").map(Number);
  return new Date(year!, month! - 1, date).toLocaleDateString("en-US", {
    weekday: "long",
    month: "long",
    day: "numeric",
    ...(day.slice(0, 4) === today.slice(0, 4) ? {} : { year: "numeric" }),
  });
}

/** The first line, for one line of space. */
export const firstLine = (text: string): string =>
  text.trim().split("\n")[0] ?? "";
