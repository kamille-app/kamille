import { isCalendarDate } from "@/lib/nutrition/calendar";

/**
 * The Health page's tabs and search values, and where the old Nutrition
 * links now go. Kept free of React and the router so tests can cover them.
 */

export const HEALTH_TABS = [
  "food",
  "recipes",
  "strategy",
  "measurements",
  "whoop",
] as const;

export type HealthTab = (typeof HEALTH_TABS)[number];

export type HealthSearch = {
  tab?: HealthTab;
  /** The food day, `YYYY-MM-DD`. Missing means today. */
  date?: string;
  /** Opens the add-food dialog on the Food tab, e.g. from the command menu. */
  add?: boolean;
  /**
   * Entry ids to add one meal photo to, comma-separated in the address.
   * Opens the Add photo dialog on the Food tab. Assistants that cannot
   * upload a file hand people this link.
   */
  photo?: string[];
  /** Recipes tab: friends' recipes instead of your own. */
  scope?: "friends";
  /** Recipes tab: the search text. */
  q?: string;
};

const ENTRY_ID =
  /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

/** At most this many entries share one photo. */
export const MAX_PHOTO_LINK_ENTRIES = 20;

function parsePhoto(value: unknown): string[] | undefined {
  const raw = Array.isArray(value)
    ? value.join(",")
    : typeof value === "string"
      ? value
      : "";
  const ids = [
    ...new Set(
      raw
        .split(",")
        .map((part) => part.trim().toLowerCase())
        .filter((part) => ENTRY_ID.test(part))
    ),
  ].slice(0, MAX_PHOTO_LINK_ENTRIES);
  return ids.length > 0 ? ids : undefined;
}

/**
 * Path of the Food tab page that opens Add photo for these entries on their
 * day. Assistants give this to people when they cannot upload the file.
 */
export function foodPhotoPath(localDate: string, entryIds: string[]): string {
  const params = new URLSearchParams({
    tab: "food",
    date: localDate,
    photo: entryIds.join(","),
  });
  return `/dashboard/health?${params.toString()}`;
}

/**
 * Food unless the value names another tab. `progress` was the Measurements
 * tab's old name and still opens it.
 */
export function parseHealthTab(value: unknown): HealthTab {
  if (value === "progress") {
    return "measurements";
  }
  return HEALTH_TABS.find((tab) => tab === value) ?? "food";
}

function parseDate(value: unknown): string | undefined {
  return typeof value === "string" && isCalendarDate(value) ? value : undefined;
}

function parseAdd(value: unknown): true | undefined {
  return value === true || value === "true" ? true : undefined;
}

function parseScope(value: unknown): "friends" | undefined {
  return value === "friends" ? "friends" : undefined;
}

function parseQuery(value: unknown): string | undefined {
  if (typeof value !== "string") {
    return undefined;
  }
  const trimmed = value.slice(0, 100);
  return trimmed.trim().length > 0 ? trimmed : undefined;
}

export function validateHealthSearch(
  search: Record<string, unknown>
): HealthSearch {
  const tab = parseHealthTab(search.tab);
  return {
    tab,
    date: parseDate(search.date),
    add: parseAdd(search.add),
    photo: parsePhoto(search.photo),
    ...(tab === "recipes"
      ? { scope: parseScope(search.scope), q: parseQuery(search.q) }
      : {}),
  };
}

export type NutritionRedirect =
  | { to: "/dashboard/health"; search: HealthSearch }
  | { to: "/dashboard/health/foods" };

/**
 * Where an old `/dashboard/nutrition` link goes. `log` (or no tab) opens
 * Food and `strategy` opens Strategy, both keeping `date` and `add`. The old
 * Foods tab is now the My foods page.
 */
export function nutritionRedirect(
  search: Record<string, unknown>
): NutritionRedirect {
  if (search.tab === "foods") {
    return { to: "/dashboard/health/foods" };
  }
  const date = parseDate(search.date);
  const add = parseAdd(search.add);
  return {
    to: "/dashboard/health",
    search: {
      tab: search.tab === "strategy" ? "strategy" : "food",
      ...(date ? { date } : {}),
      ...(add ? { add } : {}),
    },
  };
}
