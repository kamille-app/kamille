/** Kept apart from `model.ts`, so the address can be checked without it. */
export const FILM_SECTIONS = [
  { id: "diary", label: "Diary & Overview", dot: "blue" },
  { id: "watched", label: "Watched", dot: "green" },
  { id: "watchlist", label: "Watchlist", dot: "amber" },
] as const;

export const TV_SECTIONS = [
  { id: "tv-watching", label: "Watching", dot: "blue" },
  { id: "tv-finished", label: "Finished", dot: "green" },
  { id: "tv-watchlist", label: "Watchlist", dot: "amber" },
] as const;

export const SECTIONS = [...FILM_SECTIONS, ...TV_SECTIONS] as const;

export type SectionId = (typeof SECTIONS)[number]["id"] | "import";

export function isSection(value: string): value is SectionId {
  return value === "import" || SECTIONS.some((section) => section.id === value);
}
