/**
 * What a new person can start with, and the first step for each part of the
 * app. A server offers only some services, so the steps are made from what it
 * has. Free of React, so tests can cover every kind of server.
 */

export const AREAS = [
  "training",
  "food",
  "tasks",
  "reading",
  "films",
  "music",
] as const;
export type Area = (typeof AREAS)[number];

export const AREA_NAMES: Record<Area, string> = {
  training: "Training",
  food: "Food",
  tasks: "Tasks",
  reading: "Reading",
  films: "Films & TV",
  music: "Music",
};

/** What this server can do, besides what works everywhere. */
export type Offers = {
  /** The services people can connect, as in `AvailableProviders`. */
  providers: readonly string[];
  /** Kamille's own book search, without a Hardcover account. */
  bookSearch: boolean;
  /** Film and TV search. */
  filmSearch: boolean;
};

export type LogForm = "workout" | "food" | "task" | "book" | "film" | "friend";

export type StepAction =
  | { kind: "connect"; slug: string; name: string }
  | { kind: "import"; from: string }
  | { kind: "log"; form: LogForm };

export type Step = {
  id: Area;
  title: string;
  text: string;
  /** The one clear thing to do. */
  first: StepAction;
  /** Quiet links beside it. */
  others: StepAction[];
};

const SERVICE_NAMES: Record<string, string> = {
  strava: "Strava",
  hevy: "Hevy",
  todoist: "Todoist",
  hardcover: "Hardcover",
  spotify: "Spotify",
};

const LOG_LABELS: Record<LogForm, string> = {
  workout: "Log a workout",
  food: "Log something you ate",
  task: "Add a task",
  book: "Add a book",
  film: "Log a film",
  friend: "Find a friend",
};

export function actionLabel(action: StepAction): string {
  if (action.kind === "connect") return `Connect ${action.name}`;
  if (action.kind === "import") return `Import from ${action.from}`;
  return LOG_LABELS[action.form];
}

/** The first step for one area, or null when this server has no way to start. */
export function firstStep(area: Area, offers: Offers): Step | null {
  const connect = (...slugs: string[]): StepAction[] =>
    slugs
      .filter((slug) => offers.providers.includes(slug))
      .map((slug) => ({ kind: "connect", slug, name: SERVICE_NAMES[slug] }));

  // Best first. The rest become quiet links.
  const choices: Record<Area, StepAction[]> = {
    training: [...connect("strava", "hevy"), { kind: "log", form: "workout" }],
    food: [{ kind: "log", form: "food" }],
    tasks: [{ kind: "log", form: "task" }, ...connect("todoist")],
    reading: [
      ...(offers.bookSearch ? [{ kind: "log", form: "book" } as const] : []),
      ...connect("hardcover"),
      ...(offers.bookSearch
        ? [{ kind: "import", from: "Goodreads or StoryGraph" } as const]
        : []),
    ],
    films: offers.filmSearch
      ? [
          { kind: "log", form: "film" },
          { kind: "import", from: "Letterboxd" },
        ]
      : [],
    music: connect("spotify"),
  };
  const [first, ...others] = choices[area];
  if (!first) return null;

  const words: Record<Area, [title: string, text: string]> = {
    training: [
      "Your last workout",
      first.kind === "connect"
        ? "Your past workouts come along, and new ones follow by themselves."
        : "A name and how long it took is enough to begin.",
    ],
    food: ["The last thing you ate", "One entry starts today’s food log."],
    tasks: ["One thing to do", "Write it the way you’d say it."],
    reading: [
      "The book you’re reading",
      first.kind === "connect"
        ? "Your shelves come along and stay in step."
        : "Add one title, or bring your whole history.",
    ],
    films: [
      "The last film you saw",
      "One title and some stars, and your diary is open.",
    ],
    music: [
      "What you listen to",
      "Your recent songs and top artists fill in after the first sync.",
    ],
  };
  const [title, text] = words[area];
  return { id: area, title, text, first, others };
}

export function startableAreas(offers: Offers): Area[] {
  return AREAS.filter((area) => firstStep(area, offers) !== null);
}

/** "Reading, films and music", for a sentence about what is missing. */
export function areaList(areas: readonly Area[]): string {
  const names = areas.map((area) => AREA_NAMES[area].toLowerCase());
  const text =
    names.length < 2
      ? (names[0] ?? "")
      : `${names.slice(0, -1).join(", ")} and ${names.at(-1)}`;
  return text.replace(/\btv\b/, "TV").replace(/^./, (c) => c.toUpperCase());
}

/** No more than this many steps show at once; the next takes a done one's place. */
export const STEPS_AT_ONCE = 4;
