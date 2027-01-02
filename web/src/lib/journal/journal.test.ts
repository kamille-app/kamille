import { expect, it } from "vitest";
import {
  markWords,
  monthDays,
  monthsBefore,
  type Mood,
  newestFirst,
  type Note,
  onThisDay,
  searchNotes,
} from "./journal";

const note = (day: string, text: string, mood: Mood | null = null): Note => ({
  day,
  text,
  mood,
});
const notes = (...all: Note[]) => new Map(all.map((each) => [each.day, each]));
const days = (found: Note[]) => found.map(({ day }) => day);

const SOME = notes(
  note("2026-05-01", "Coffee at the café with Clara", "good"),
  note("2026-05-03", "River run", "great"),
  note("2026-05-02", " ")
);

it("lists the newest first, without empty days", () => {
  expect(days(newestFirst(SOME))).toEqual(["2026-05-03", "2026-05-01"]);
});

it("finds every word, in any case and without accents", () => {
  const find = (query: string, mood: Mood | null = null) =>
    days(searchNotes(SOME, { query, mood }));
  expect(find("clara CAFE")).toEqual(["2026-05-01"]);
  expect(find("clara river")).toEqual([]);
  expect(find("", "great")).toEqual(["2026-05-03"]);
  expect(find("clara", "great")).toEqual([]);
});

it("finds a day by what was recorded on it", () => {
  const recorded = (day: string) => (day === "2026-05-01" ? "Trail run" : "");
  const found = searchNotes(SOME, { query: "trail", mood: null }, recorded);
  expect(days(found)).toEqual(["2026-05-01"]);
});

it("marks the words and loses no letter", () => {
  const text = "Café, then a run. RUN!";
  const pieces = markWords(text, "run cafe");
  expect(pieces.map((piece) => piece.text).join("")).toBe(text);
  expect(pieces.filter(({ found }) => found).map((p) => p.text)).toEqual([
    "Café",
    "run",
    "RUN",
  ]);
  expect(markWords("abc", "")).toEqual([{ text: "abc", found: false }]);
});

it("goes back by months, to the last day of a shorter one", () => {
  expect(monthsBefore("2026-05-16", 1)).toBe("2026-04-16");
  expect(monthsBefore("2026-03-31", 1)).toBe("2026-02-28");
  expect(monthsBefore("2026-01-15", 6)).toBe("2025-07-15");
  expect(monthsBefore("2028-02-29", 12)).toBe("2027-02-28");
});

it("looks back at this date, only where something was written", () => {
  const all = notes(
    note("2026-04-16", "A month"),
    note("2025-05-16", "A year"),
    note("2024-05-16", "", "low"),
    note("2026-05-15", "Yesterday")
  );
  expect(onThisDay(all, "2026-05-16").map(({ ago }) => ago)).toEqual([
    "A month ago",
    "A year ago",
  ]);
});

it("knows a month's days", () => {
  expect(monthDays("2026-02-10")).toHaveLength(28);
  expect(monthDays("2026-05-16").at(-1)).toBe("2026-05-31");
});
