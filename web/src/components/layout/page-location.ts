/**
 * Where a signed-in page sits in the app: its short name for the phone bar,
 * and, for a page inside another page, the parent that the desktop back link
 * returns to. Top-level pages (everything in the sidebar) have no parent.
 */

type ParentLink =
  | {
      to: "/dashboard/productivity";
      search?: undefined;
    }
  | {
      to: "/dashboard/fitness";
      search?: { tab: "activities" | "routines" | "exercises" };
    }
  | {
      to: "/dashboard/fitness/workouts/$id";
      params: { id: string };
    }
  | {
      to: "/dashboard/health";
      search: { tab: "food" | "recipes" };
    }
  | {
      to: "/dashboard/health/recipes/$id";
      params: { id: string };
    }
  | {
      to: "/dashboard/music";
      search: { tab: "playlists" };
    };

export type ParentPage = ParentLink & {
  label: string;
  /** The page is a centred 820px column; line the link up with it. */
  narrow?: boolean;
};

const WORKOUT_PATH = /^\/dashboard\/fitness\/workouts\/([^/]+)\/?$/;
const EXERCISE_PATH = /^\/dashboard\/fitness\/exercises\/[^/]+\/?$/;
const LOG_PATH = /^\/dashboard\/fitness\/log\/?$/;
const LIVE_PATH = /^\/dashboard\/fitness\/live\/?$/;
const EDIT_PATH = /^\/dashboard\/fitness\/log\/([^/]+)\/?$/;
const ROUTINE_PATH = /^\/dashboard\/fitness\/routines(\/[^/]+)?\/?$/;
const MY_FOODS_PATH = /^\/dashboard\/health\/foods\/?$/;
const RECIPE_EDIT_PATH = /^\/dashboard\/health\/recipes\/([^/]+)\/edit\/?$/;
const RECIPE_PATH = /^\/dashboard\/health\/recipes\/[^/]+\/?$/;
const PLAYLIST_PATH = /^\/dashboard\/music\/playlists\/[^/]+\/?$/;

export function parentPageFor(pathname: string): ParentPage | null {
  if (WORKOUT_PATH.test(pathname)) {
    return { label: "Fitness", to: "/dashboard/fitness" };
  }
  if (LOG_PATH.test(pathname) || LIVE_PATH.test(pathname)) {
    return { label: "Fitness", to: "/dashboard/fitness", narrow: true };
  }
  if (EXERCISE_PATH.test(pathname)) {
    return {
      label: "Exercises",
      to: "/dashboard/fitness",
      search: { tab: "exercises" },
    };
  }
  if (ROUTINE_PATH.test(pathname)) {
    return {
      label: "Routines",
      to: "/dashboard/fitness",
      search: { tab: "routines" },
      narrow: true,
    };
  }
  if (MY_FOODS_PATH.test(pathname)) {
    return {
      label: "Health",
      to: "/dashboard/health",
      search: { tab: "food" },
    };
  }
  const recipeEdit = RECIPE_EDIT_PATH.exec(pathname);
  if (recipeEdit) {
    return {
      label: "Recipe",
      to: "/dashboard/health/recipes/$id",
      params: { id: safeDecode(recipeEdit[1] ?? "") },
    };
  }
  if (RECIPE_PATH.test(pathname)) {
    return {
      label: "Recipes",
      to: "/dashboard/health",
      search: { tab: "recipes" },
    };
  }
  if (PLAYLIST_PATH.test(pathname)) {
    return {
      label: "Playlists",
      to: "/dashboard/music",
      search: { tab: "playlists" },
    };
  }
  const edit = EDIT_PATH.exec(pathname);
  if (edit) {
    return {
      label: "Workout",
      to: "/dashboard/fitness/workouts/$id",
      params: { id: safeDecode(edit[1]) },
      narrow: true,
    };
  }
  return null;
}

function safeDecode(segment: string): string {
  try {
    return decodeURIComponent(segment);
  } catch {
    return segment;
  }
}

const PAGE_NAMES: Record<string, string> = {
  "/dashboard": "Dashboard",
  "/dashboard/feed": "Feed",
  "/dashboard/fitness": "Fitness",
  "/dashboard/health": "Health",
  "/dashboard/health/foods": "My foods",
  "/dashboard/music": "Music",
  "/dashboard/books": "Books",
  "/dashboard/movies": "Movies & TV",
  "/dashboard/analytics": "Analytics",
  "/dashboard/productivity": "Productivity",
  // Redirects to Productivity; named in case the bar renders first.
  "/dashboard/tasks": "Productivity",
  "/dashboard/integrations": "Integrations",
  "/dashboard/profile": "Profile",
  "/dashboard/settings/account": "Account",
  "/dashboard/settings/notifications": "Notifications",
  "/dashboard/settings/fitness": "Fitness settings",
  "/dashboard/settings/weather": "Weather settings",
  "/dashboard/settings/social": "Social settings",
  "/dashboard/settings/connectors": "AI connectors",
};

/** The page's name in the phone bar. */
export function pageNameFor(pathname: string): string {
  const path =
    pathname.length > 1 && pathname.endsWith("/")
      ? pathname.slice(0, -1)
      : pathname;
  if (
    path.startsWith("/dashboard/fitness/workouts/") ||
    path.startsWith("/dashboard/fitness/live")
  ) {
    return "Workout";
  }
  if (path.startsWith("/dashboard/fitness/exercises/")) {
    return "Exercise";
  }
  if (path.startsWith("/dashboard/fitness/routines")) {
    return "Routine";
  }
  if (path === "/dashboard/health/recipes/new") {
    return "New recipe";
  }
  if (path === "/dashboard/health/recipes/import") {
    return "Recipe from a link";
  }
  if (/^\/dashboard\/health\/recipes\/[^/]+\/edit$/.test(path)) {
    return "Edit recipe";
  }
  if (path.startsWith("/dashboard/health/recipes/")) {
    return "Recipe";
  }
  if (path.startsWith("/dashboard/music/playlists/")) {
    return "Playlist";
  }
  const named = PAGE_NAMES[path];
  if (named) {
    return named;
  }
  if (path.startsWith("/dashboard/settings")) {
    return "Settings";
  }
  if (path.startsWith("/dashboard/fitness")) {
    return "Fitness";
  }
  return "Dashboard";
}
