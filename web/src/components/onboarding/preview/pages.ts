import type { SceneName } from "../Scene";
import { type Area, firstStep, type Offers, type StepAction } from "../areas";
import type { DoneId } from "./state";

type PageText = {
  title: string;
  subtitle: string;
  /** The page's own tabs, to show where the empty state sits. */
  tabs?: string[];
  scene: SceneName;
  sentence: string;
};

/**
 * Titles, subtitles and tabs are those the pages have today. Only the Tasks
 * page has no subtitle yet, so its one is new.
 */
export const EMPTY_PAGES = {
  fitness: {
    title: "Fitness",
    subtitle: "Your workouts, routines and exercises",
    tabs: ["Activities", "Routines", "Exercises", "Settings"],
    scene: "training",
    sentence: "Every workout you log or bring along lands here.",
  },
  health: {
    title: "Health",
    subtitle: "Food, recipes, targets, measurements and recovery",
    tabs: ["Food", "Recipes", "Strategy", "Measurements"],
    scene: "food",
    sentence: "Log one thing you ate, and today’s numbers begin.",
  },
  tasks: {
    title: "Today",
    subtitle: "What’s due, and what you add",
    scene: "tasks",
    sentence: "Write down one thing to do, and today has a plan.",
  },
  books: {
    title: "Currently reading",
    subtitle:
      "Shelves for what you're reading, what you want, and what you've finished",
    scene: "reading",
    sentence: "Add the book by your bed, and you have a shelf.",
  },
  movies: {
    title: "Movies & TV",
    subtitle:
      "A diary of films and shows, plus anything still on your watchlist",
    scene: "films",
    sentence: "Log the last film you saw, and your diary is open.",
  },
  music: {
    title: "Music",
    subtitle: "Recent listens, top tracks, and playlists from Spotify",
    scene: "music",
    sentence: "Connect Spotify, and what you play shows up here.",
  },
  feed: {
    title: "Activity Feed",
    subtitle: "Workouts and updates from you and your friends",
    scene: "feed",
    sentence: "Find one friend, and see what they’re up to.",
  },
  integrations: {
    title: "Integrations",
    subtitle: "Services Kamille syncs, and AI apps signed in to Kamille.",
    scene: "server",
    sentence:
      "This server runs on its own. Log training, food and tasks by hand.",
  },
} satisfies Record<string, PageText>;
export type EmptyPage = keyof typeof EMPTY_PAGES;

export function emptyPage(value: unknown): EmptyPage {
  return typeof value === "string" && Object.hasOwn(EMPTY_PAGES, value)
    ? (value as EmptyPage)
    : "fitness";
}

const PAGE_AREAS: Partial<Record<EmptyPage, Area>> = {
  fitness: "training",
  health: "food",
  tasks: "tasks",
  books: "reading",
  movies: "films",
  music: "music",
};
export const AREA_PAGES = Object.fromEntries(
  Object.entries(PAGE_AREAS).map(([page, area]) => [area, page])
) as Record<Area, EmptyPage>;

export const doneIdOf = (page: EmptyPage): DoneId => PAGE_AREAS[page] ?? "feed";

/** What can be done there on this server. Empty when nothing can. */
export function pageActions(page: EmptyPage, offers: Offers): StepAction[] {
  if (page === "feed") return [{ kind: "log", form: "friend" }];
  const area = PAGE_AREAS[page];
  const step = area ? firstStep(area, offers) : null;
  return step ? [step.first, ...step.others] : [];
}

/** The sentence for a page this server cannot fill. */
export const MISSING: Partial<Record<EmptyPage, string>> = {
  books: "This server has no book search yet, so the shelves stay empty.",
  movies: "This server has no film search yet, so the diary stays empty.",
  music: "This server doesn’t offer Spotify, so there’s no music yet.",
};
