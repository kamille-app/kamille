import {
  SAMPLE_TODAY,
  type SampleDay,
  sampleDays,
} from "@/components/explore/sample-days";
import { sleepText } from "@/lib/habits/habits";
import type { Mood, Note } from "@/lib/journal/journal";

/** Made-up notes of the landing page's Sophie. */
const NOTES: [day: string, mood: Mood | null, text: string][] = [
  [
    "2026-05-15",
    "okay",
    "Slept badly, so I let the day be slow. Coffee at the corner place and forty pages of Persuasion before I looked at my phone.\n\nCharged the watch at last.",
  ],
  [
    "2026-05-14",
    "great",
    "Rode out past the mill with Clara. We talked about the allotment the whole way back and I think we are really going to do it.",
  ],
  [
    "2026-05-13",
    "good",
    "Long meeting, short temper. The gym fixed most of it.",
  ],
  [
    "2026-05-12",
    "good",
    "River run before work. The herons are back under the second bridge.",
  ],
  [
    "2026-05-10",
    null,
    "Called Dad. He has planted far too many tomatoes again.",
  ],
  [
    "2026-05-08",
    "low",
    "Could not settle to anything. Went to bed early and did not feel bad about it.",
  ],
  [
    "2026-05-06",
    "good",
    "First evening warm enough for the balcony. Pasta, radio, no plans.",
  ],
  [
    "2026-05-03",
    "great",
    "Whole day outside. My legs are finished and I am so happy.",
  ],
  [
    "2026-05-01",
    "okay",
    "Bank holiday that felt like a Tuesday. Finally sorted the bookshelf.",
  ],
  [
    "2026-04-28",
    "rough",
    "The project is off. I knew it was coming and it still stung. Walked the long way home by the river.",
  ],
  [
    "2026-04-22",
    "good",
    "Clara found a plot on the allotment list. Number 14, next to the shed with the blue door.",
  ],
  [
    "2026-04-16",
    "good",
    "First trail run of the spring. Slow, muddy and exactly what I needed. I want to do ten kilometers up there by the summer.",
  ],
  [
    "2026-04-09",
    null,
    "Made the lentil soup from the card in Grandma's box. It needs more lemon than she wrote.",
  ],
  [
    "2025-05-16",
    "low",
    "Three kilometers and I had to stop twice. Told Clara I am not a runner. She said to try again on Sunday.",
  ],
];

const TODAY =
  "Ten kilometers in the hills, all of it running. I stopped at the top only because the view asked me to.\n\nThe allotment letter came. Number 14 is ours from June.";

/** Take A opens on an empty day, take B on one with a note. */
export function sampleNotes(take: "a" | "b"): Map<string, Note> {
  const notes = new Map(
    NOTES.map(([day, mood, text]) => [day, { day, mood, text }])
  );
  if (take === "b") {
    notes.set(SAMPLE_TODAY, { day: SAMPLE_TODAY, mood: "great", text: TODAY });
  }
  return notes;
}

export type Fact = {
  kind: "sleep" | "workout" | "food" | "book" | "film" | "tasks";
  title: string;
  detail: string;
};

function factsOf(day: SampleDay): Fact[] {
  const facts: Fact[] = [];
  if (day.sleepMin !== null) {
    facts.push({
      kind: "sleep",
      title: "Sleep",
      detail: sleepText(day.sleepMin),
    });
  }
  if (day.workout) {
    facts.push({
      kind: "workout",
      title: day.workout,
      detail: day.workoutDetail ?? "",
    });
  }
  if (day.proteinG !== null) {
    facts.push({
      kind: "food",
      title: "Food",
      detail: `${day.proteinG} g of protein`,
    });
  }
  if (day.book && day.pages !== null) {
    facts.push({ kind: "book", title: day.book, detail: `${day.pages} pages` });
  }
  if (day.film) {
    facts.push({ kind: "film", title: day.film, detail: "Watched" });
  }
  if (day.tasksDone > 0) {
    facts.push({
      kind: "tasks",
      title: "Tasks",
      detail: `${day.tasksDone} done`,
    });
  }
  return facts;
}

/** What Kamille recorded on a day. */
export function sampleFacts(day: string): Fact[] {
  const found = sampleDays.get(day);
  return found ? factsOf(found) : [];
}

/** The same in one text, to search in. */
export const factText = (day: string): string =>
  sampleFacts(day)
    .filter(({ kind }) => kind !== "food" && kind !== "tasks")
    .map(({ title, detail }) => `${title} ${detail}`)
    .join(" · ");
