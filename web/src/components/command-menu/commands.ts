import {
  Activity,
  BarChart3,
  Bell,
  Bot,
  CloudSun,
  Dumbbell,
  HeartPulse,
  Home,
  type LucideIcon,
  Book,
  Clapperboard,
  Monitor,
  Moon,
  Music,
  Plug,
  Plus,
  Sun,
  User,
  Users,
} from "lucide-react";

export type CommandCategory = "actions" | "pages" | "settings";
/** "tasks" holds no commands: it shows task search results only. */
export type CommandTab = "all" | CommandCategory | "tasks";
export type ThemeChoice = "light" | "dark" | "system";

export type CommandRun =
  | {
      kind: "navigate";
      to: string;
      search?: Record<string, string | boolean>;
    }
  | { kind: "theme"; theme: ThemeChoice };

export type CommandEntry = {
  id: string;
  label: string;
  category: CommandCategory;
  icon: LucideIcon;
  keywords?: string[];
  run: CommandRun;
};

export const COMMAND_TABS: { id: CommandTab; label: string }[] = [
  { id: "all", label: "All" },
  { id: "actions", label: "Actions" },
  { id: "pages", label: "Pages" },
  { id: "settings", label: "Settings" },
  { id: "tasks", label: "Tasks" },
];

export const CATEGORY_HEADINGS: Record<CommandCategory, string> = {
  actions: "Actions",
  pages: "Pages",
  settings: "Settings",
};

const page = (
  id: string,
  label: string,
  to: string,
  icon: LucideIcon,
  keywords?: string[]
): CommandEntry => ({
  id: `page:${id}`,
  label,
  category: "pages",
  icon,
  keywords,
  run: { kind: "navigate", to },
});

const setting = (
  id: string,
  label: string,
  to: string,
  icon: LucideIcon,
  keywords?: string[]
): CommandEntry => ({
  id: `settings:${id}`,
  label,
  category: "settings",
  icon,
  keywords,
  run: { kind: "navigate", to },
});

export const COMMANDS: CommandEntry[] = [
  {
    id: "action:log-workout",
    label: "Log workout",
    category: "actions",
    icon: Dumbbell,
    keywords: ["exercise", "sets", "cardio", "strength", "fitness", "past"],
    run: { kind: "navigate", to: "/dashboard/fitness/log" },
  },
  {
    id: "action:start-workout",
    label: "Start workout",
    category: "actions",
    icon: Dumbbell,
    keywords: ["live", "gym", "sets", "exercise", "strength", "fitness"],
    run: {
      kind: "navigate",
      to: "/dashboard/fitness/live",
      search: { start: true },
    },
  },
  {
    id: "action:log-food",
    label: "Log food",
    category: "actions",
    icon: Plus,
    keywords: ["add", "meal", "eat", "calories", "nutrition"],
    run: {
      kind: "navigate",
      to: "/dashboard/health",
      search: { tab: "food", add: true },
    },
  },
  {
    id: "action:connect-ai",
    label: "Connect AI to Kamille",
    category: "actions",
    icon: Bot,
    keywords: ["mcp", "claude", "chatgpt", "connector", "setup"],
    run: { kind: "navigate", to: "/dashboard/settings/connectors" },
  },
  {
    id: "action:theme-light",
    label: "Switch to light theme",
    category: "actions",
    icon: Sun,
    keywords: ["theme", "appearance", "mode"],
    run: { kind: "theme", theme: "light" },
  },
  {
    id: "action:theme-dark",
    label: "Switch to dark theme",
    category: "actions",
    icon: Moon,
    keywords: ["theme", "appearance", "mode", "night"],
    run: { kind: "theme", theme: "dark" },
  },
  {
    id: "action:theme-system",
    label: "Use system theme",
    category: "actions",
    icon: Monitor,
    keywords: ["theme", "appearance", "mode", "auto"],
    run: { kind: "theme", theme: "system" },
  },
  page("dashboard", "Dashboard", "/dashboard", Home, ["home", "week"]),
  page("feed", "Feed", "/dashboard/feed", Activity, ["activity", "friends"]),
  page("fitness", "Fitness", "/dashboard/fitness", Dumbbell, [
    "workouts",
    "routines",
    "exercises",
  ]),
  page("health", "Health", "/dashboard/health", HeartPulse, [
    "nutrition",
    "food",
    "macros",
    "calories",
    "strategy",
    "targets",
    "weight",
    "measurements",
    "progress",
    "whoop",
    "sleep",
    "recovery",
  ]),
  page("music", "Music", "/dashboard/music", Music, [
    "spotify",
    "tracks",
    "artists",
    "playlists",
  ]),
  page("books", "Books", "/dashboard/books", Book, [
    "reading",
    "hardcover",
    "library",
    "shelf",
  ]),
  page("movies", "Movies & TV", "/dashboard/movies", Clapperboard, [
    "films",
    "tv",
    "letterboxd",
    "watchlist",
    "diary",
  ]),
  page("analytics", "Analytics", "/dashboard/analytics", BarChart3, [
    "charts",
    "trends",
  ]),
  page("integrations", "Integrations", "/dashboard/integrations", Plug, [
    "strava",
    "hevy",
    "whoop",
    "sync",
  ]),
  setting("account", "Account", "/dashboard/settings/account", User, [
    "profile",
    "email",
    "password",
  ]),
  setting(
    "notifications",
    "Notifications",
    "/dashboard/settings/notifications",
    Bell
  ),
  setting(
    "fitness",
    "Fitness settings",
    "/dashboard/settings/fitness",
    Dumbbell,
    ["units", "kg", "lbs"]
  ),
  setting(
    "weather",
    "Weather settings",
    "/dashboard/settings/weather",
    CloudSun,
    ["location", "city", "forecast", "fahrenheit", "celsius"]
  ),
  setting("social", "Social settings", "/dashboard/settings/social", Users, [
    "privacy",
    "friends",
  ]),
  setting(
    "connectors",
    "AI connectors",
    "/dashboard/settings/connectors",
    Bot,
    ["mcp", "tokens", "ai"]
  ),
];

export function commandsForTab(
  commands: CommandEntry[],
  tab: CommandTab
): CommandEntry[] {
  return tab === "all"
    ? commands
    : commands.filter((command) => command.category === tab);
}

/** Whether a tab lists task search results. */
export function tabSearchesTasks(tab: CommandTab): boolean {
  return tab === "all" || tab === "tasks";
}

/** cmdk value of a task result, kept apart from command labels. */
export const TASK_VALUE_PREFIX = "task:";

/**
 * Where to go for a task picked from search: its project's list (or the
 * Inbox), with the task open.
 */
export function taskSearchTarget(hit: {
  task: { id: string; projectId: string };
  project: { isInbox: boolean };
}): { to: "/dashboard/productivity"; search: Record<string, string> } {
  return {
    to: "/dashboard/productivity",
    search: hit.project.isInbox
      ? { view: "inbox", task: hit.task.id }
      : { view: "project", projectId: hit.task.projectId, task: hit.task.id },
  };
}

export function groupByCategory(
  commands: CommandEntry[]
): { category: CommandCategory; items: CommandEntry[] }[] {
  const order: CommandCategory[] = ["actions", "pages", "settings"];
  return order
    .map((category) => ({
      category,
      items: commands.filter((command) => command.category === category),
    }))
    .filter((group) => group.items.length > 0);
}

export function nextTab(current: CommandTab, step: 1 | -1): CommandTab {
  const index = COMMAND_TABS.findIndex((tab) => tab.id === current);
  const next = (index + step + COMMAND_TABS.length) % COMMAND_TABS.length;
  return COMMAND_TABS.at(next)?.id ?? "all";
}

/**
 * A window event that opens the command menu, on a tab when `detail.tab`
 * names one, such as the Tasks page's "/" shortcut does.
 */
export const OPEN_COMMAND_MENU_EVENT = "kamille:open-command-menu";

/** Whether a command menu on the page took the request. */
export function openCommandMenu(tab?: CommandTab): boolean {
  return !window.dispatchEvent(
    new CustomEvent(OPEN_COMMAND_MENU_EVENT, {
      detail: { tab },
      cancelable: true,
    })
  );
}

export function isCommandMenuShortcut(event: {
  key: string;
  metaKey: boolean;
  ctrlKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
}): boolean {
  return (
    event.key.toLowerCase() === "k" &&
    (event.metaKey || event.ctrlKey) &&
    !event.altKey &&
    !event.shiftKey
  );
}
