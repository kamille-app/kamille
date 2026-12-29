/**
 * What a page says when a request of its own fails: that it failed, with Try
 * again, and never "you have none" or somebody else's default.
 */
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { forwardRef, type ReactNode } from "react";
import {
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from "vitest";
import { streak } from "@/components/streak/streak-fixture";
import { mixedTrainingWeek } from "@/components/dashboard/week-fixture";
import { weeklyGoals } from "@/components/goals/goals-fixture";

vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<object>()),
  createFileRoute: () => (options: object) => ({
    options,
    useSearch: () => ({}),
  }),
  useNavigate: () => () => {},
  useMatch: () => undefined,
  Link: forwardRef<HTMLAnchorElement, { children?: ReactNode; to?: string }>(
    function Link({ children, to }, ref) {
      return (
        <a href={to} ref={ref}>
          {children}
        </a>
      );
    }
  ),
}));
const user = {
  id: "sam",
  name: "Sam",
  username: "sam",
  email: "sam@example.com",
  image: null,
};
vi.mock("@/lib/auth/use-auth", () => ({
  useAuth: () => ({ user, isLoading: false }),
}));
vi.mock("@/components/nutrition/NutritionCharts", () => ({
  NutritionCharts: () => null,
}));

import { BooksPage } from "@/components/books/BooksPage";
import { CommentsPanel } from "@/components/feed/CommentsPanel";
import { FeedPage } from "@/components/feed/FeedPage";
import { FitnessIntegrationsRail } from "@/components/fitness/FitnessIntegrationsRail";
import { WorkoutsTable } from "@/components/fitness/WorkoutsTable";
import { AddFoodDialog } from "@/components/nutrition/AddFoodDialog";
import { CustomFoodsManager } from "@/components/nutrition/CustomFoodsManager";
import { DailyFoodLog } from "@/components/nutrition/DailyFoodLog";
import { NutritionProfileGate } from "@/components/nutrition/NutritionProfileGate";
import { StrategyView } from "@/components/nutrition/StrategyView";
import type { ProfileResponse } from "@/components/nutrition/types";
import { RecipeForm } from "@/components/recipes/RecipeForm";
import { RecipeSharingSettings } from "@/components/recipes/RecipeSharingSettings";
import { RecipesList } from "@/components/recipes/RecipesList";
import { WeatherSettings } from "@/components/settings/WeatherSettings";
import type { TaskView } from "@/components/tasks/api";
import { TasksPage } from "@/components/tasks/TasksPage";
import { MoviesPage } from "@/components/watching/MoviesPage";
import { WatchSharingSettings } from "@/components/watching/WatchSharingSettings";
import { Route as DashboardRoute } from "@/routes/dashboard/index";
import { Route as FitnessRoute } from "@/routes/dashboard/fitness/index";
import { Route as AccountRoute } from "@/routes/dashboard/settings/account";
import { Route as SocialRoute } from "@/routes/dashboard/settings/social";

type SplitPage = (() => ReactNode) & { preload?: () => Promise<unknown> };
const pageOf = (route: unknown) =>
  (route as { options: { component: SplitPage } }).options.component;
const Dashboard = pageOf(DashboardRoute);
const Fitness = pageOf(FitnessRoute);
const Social = pageOf(SocialRoute);
const Account = pageOf(AccountRoute);
// The router's build plugin splits the pages off; load them before the tests.
beforeAll(async () => {
  await Promise.all(
    [Dashboard, Fitness, Social, Account].map((page) => page.preload?.())
  );
});

const ACCOUNTS = "/api/integrations/accounts";
const LIVE = "/api/fitness/live";
const SEARCH = "/api/nutrition/foods/search";
const OATS = {
  id: "oats",
  source: "custom",
  name: "Rolled oats",
  brand: null,
  caloriesKcal: 370,
  servings: [{ label: "100 g", gramWeight: 100, isDefault: true }],
};
const person = (name: string) => ({
  id: name,
  userId: name,
  username: name.toLowerCase(),
  displayName: name,
  avatarUrl: null,
});

const NUTRITION_PROFILE = {
  profile: { timelineStartHour: 6, timelineEndHour: 22 },
} as ProfileResponse;
const INBOX = { id: "inbox", name: "Inbox", isInbox: true, openTaskCount: 0 };

const ANSWERS: Record<string, unknown> = {
  "/api/streak": streak(3, 0),
  "/api/training-week": mixedTrainingWeek(),
  "/api/weekly-goals": weeklyGoals(),
  [ACCOUNTS]: {
    accounts: [
      {
        id: "a",
        providerSlug: "hevy",
        status: "connected",
        provider: { category: "fitness", name: "Hevy" },
      },
    ],
  },
  "/api/dashboard/media": {
    syncedAt: null,
    hardcover: false,
    music: null,
    books: null,
    watching: null,
  },
  "/api/activities/a1/comments": {
    comments: [
      {
        id: "k",
        userId: "ada",
        body: "Strong!",
        likesCount: 0,
        createdAt: "2026-12-20T10:00:00.000Z",
        authorName: "Ada",
        authorImage: null,
      },
    ],
  },
  "/api/settings/social": { settings: { profile_visibility: "private" } },
  "/api/social/friend-requests": { incoming: [person("Ada")], outgoing: [] },
  "/api/settings/weather": {
    location: { name: "Oslo", since: "2026-12-01" },
    temperatureUnit: "f",
  },
  "/api/recipes/sharing": {
    sharing: { defaultVisibility: "private", counts: {} },
  },
  "/api/watching/sharing": {
    sharing: { defaultVisibility: "followers", counts: {} },
  },
  [LIVE]: { title: "Push" },
  "/api/nutrition/strategy": {
    profile: null,
    goal: null,
    program: null,
    weightUnit: "kg",
    referenceWeightKg: 80,
    expenditure: {
      caloriesKcal: 2400,
      confidence: "holding",
      loggedDaysLast7: 3,
      weighInsLast14: 2,
      points: [],
    },
    checkIn: null,
    history: [],
  },
  [SEARCH]: { foods: [OATS], sources: [] },
  "/api/nutrition/foods/recents": { items: [] },
  "/api/nutrition/foods/custom": { foods: [OATS] },
  "/api/profile/get-picture": {
    picture: { id: "p", fileId: "f", visibility: "private", original: "/f" },
  },
  "/api/feed": { items: [], updates: [], hasMore: false, nextCursor: null },
  "/api/fitness/summary": {
    items: [],
    pagination: { page: 1, limit: 20, totalCount: 0, totalPages: 0 },
    lastSyncedAt: {},
  },
  "/api/nutrition/profile": NUTRITION_PROFILE,
  "/api/nutrition/day": {
    date: "2026-12-23",
    status: "normal",
    totals: { caloriesKcal: 0, proteinG: 0, carbsG: 0, fatG: 0 },
    entries: [],
  },
  "/api/recipes": { recipes: [] },
  "/api/reading/entries": { entries: [] },
  "/api/watching/entries": { entries: [] },
  "/api/watching/diary": { logs: [] },
  "/api/tasks": { tasks: [] },
  "/api/tasks/projects": { projects: [INBOX] },
  "/api/tasks/sections": { sections: [] },
  "/api/tasks/labels": { labels: [] },
  "/api/tasks/filters": { filters: [{ id: "f", name: "P1", color: "red" }] },
  "/api/tasks/filters/f/tasks": { filter: {}, groups: [], error: null },
  "/api/tasks/history": { entries: [], nextCursor: null },
  "/api/tasks/karma": { connected: false },
  "/api/tasks/changes": { revision: 1 },
};

let answers: Record<string, unknown>;
let down: Set<string>;

beforeEach(() => {
  answers = { ...ANSWERS };
  down = new Set();
  window.matchMedia = (query: string) =>
    ({
      matches: false,
      media: query,
      addEventListener: () => {},
      removeEventListener: () => {},
    }) as unknown as MediaQueryList;
  // jsdom has none, and the switches measure themselves.
  vi.stubGlobal(
    "ResizeObserver",
    class {
      observe() {}
      unobserve() {}
      disconnect() {}
    }
  );
  vi.stubGlobal("fetch", async (input: string) => {
    const { pathname } = new URL(input, "http://localhost");
    if (down.has(pathname)) {
      return Response.json({ error: "down" }, { status: 503 });
    }
    return pathname in answers
      ? Response.json(answers[pathname])
      : Response.json({ error: "not found" }, { status: 404 });
  });
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  window.localStorage.clear();
});

async function show(page: ReactNode) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(<QueryClientProvider client={client}>{page}</QueryClientProvider>);
  await settled(client);
  return client;
}

async function settled(client: QueryClient) {
  await act(() => new Promise((resolve) => setTimeout(resolve, 20)));
  await waitFor(() => expect(client.isFetching()).toBe(0), { timeout: 8000 });
}

const searchOats = async () => {
  fireEvent.change(screen.getByPlaceholderText("Search foods"), {
    target: { value: "oats" },
  });
  await screen.findByRole("alert");
};
const dialog = (
  <AddFoodDialog date="2026-12-23" hour={8} onOpenChange={() => {}} open />
);

const tasks = (view: TaskView) => (
  <TasksPage onNavigate={() => {}} today="2026-12-23" view={view} />
);
/** A number of things, which nobody knows while they did not load. */
const A_COUNT = /^\d+$|\b0 (books?|films?|entries|shows?)\b/;

/** Page, the request that fails, what it says, and the lie it told before. */
const CASES: {
  name: string;
  page: ReactNode;
  request: string;
  says: string;
  never: RegExp;
  then: () => Promise<unknown>;
  open?: () => Promise<unknown>;
}[] = [
  {
    name: "Dashboard, connected services",
    page: <Dashboard />,
    request: ACCOUNTS,
    says: "Couldn't load your connected services.",
    never: /Connect Integrations/,
    then: () => waitFor(() => expect(screen.queryByRole("alert")).toBeNull()),
  },
  {
    name: "Fitness, connected services",
    page: <FitnessIntegrationsRail />,
    request: ACCOUNTS,
    says: "Couldn't load your connected services",
    never: /Loading/,
    then: () => screen.findByRole("button", { name: /Sync All/ }),
  },
  {
    name: "comments",
    page: (
      <CommentsPanel
        currentUserId="sam"
        target={{ type: "activity", id: "a1" }}
      />
    ),
    request: "/api/activities/a1/comments",
    says: "Couldn't load the comments.",
    never: /No comments yet/,
    then: () => screen.findByText("Strong!"),
  },
  {
    name: "friend requests",
    page: <Social />,
    request: "/api/social/friend-requests",
    says: "Couldn't load your friend requests.",
    never: /No friend requests/,
    then: () => screen.findByText("Received"),
  },
  {
    name: "strategy",
    page: (
      <StrategyView
        profile={{ profile: {} } as ProfileResponse}
        today="2026-12-23"
      />
    ),
    request: "/api/nutrition/strategy",
    says: "Couldn't load your strategy.",
    never: /Loading strategy/,
    then: () => screen.findByText("On hold until you log more"),
  },
  {
    name: "food search",
    page: dialog,
    request: SEARCH,
    says: "Couldn't load foods.",
    never: /No foods/,
    open: searchOats,
    then: () => screen.findByText("Rolled oats"),
  },
  {
    name: "recent foods",
    page: dialog,
    request: "/api/nutrition/foods/recents",
    says: "Couldn't load your recent foods.",
    never: /shows up here/,
    then: () => screen.findByText(/shows up here/),
  },
  {
    name: "the account's own foods in Add food",
    page: dialog,
    request: "/api/nutrition/foods/custom",
    says: "Couldn't load your foods.",
    never: /No foods of your own/,
    open: async () => {
      fireEvent.click(screen.getByRole("button", { name: "My foods" }));
      await screen.findByRole("alert");
    },
    then: () => screen.findByText("Rolled oats"),
  },
  {
    name: "custom foods",
    page: <CustomFoodsManager />,
    request: "/api/nutrition/foods/custom",
    says: "Couldn't load your foods.",
    never: /Rolled oats/,
    then: () => screen.findByText("Rolled oats"),
  },
  {
    name: "who sees the profile picture",
    page: <Account />,
    request: "/api/profile/get-picture",
    says: "Couldn't check who can see your picture.",
    never: /Checking who can see|will be (publicly )?visible/,
    then: () =>
      screen.findByText("Your profile picture will be visible only to you"),
  },
  {
    name: "the Feed",
    page: <FeedPage />,
    request: "/api/feed",
    says: "Couldn't load your Feed.",
    never: /Nothing here yet/,
    then: () => screen.findByText(/Nothing here yet/),
  },
  {
    name: "activities",
    page: <WorkoutsTable />,
    request: "/api/fitness/summary",
    says: "Couldn't load your activities.",
    never: /No (activities|workouts)/,
    then: () => screen.findByTestId("activities-filters"),
  },
  {
    name: "the day's food",
    page: (
      <DailyFoodLog
        date="2026-12-23"
        onDateChange={() => {}}
        profile={NUTRITION_PROFILE}
      />
    ),
    request: "/api/nutrition/day",
    says: "Couldn't load this day.",
    never: /No food logged/,
    then: () => screen.findByText("No food logged"),
  },
  {
    name: "nutrition",
    page: <NutritionProfileGate>{() => <p>Ready</p>}</NutritionProfileGate>,
    request: "/api/nutrition/profile",
    says: "Couldn't load nutrition.",
    never: /Ready/,
    then: () => screen.findByText("Ready"),
  },
  {
    name: "recipes",
    page: <RecipesList onChange={() => {}} query="" scope="mine" />,
    request: "/api/recipes",
    says: "Couldn't load recipes.",
    never: /recipes yet/,
    then: () => screen.findByRole("link", { name: /Paste a link/ }),
  },
  {
    name: "Books",
    page: <BooksPage onShelfChange={() => {}} shelf="currently_reading" />,
    request: "/api/reading/entries",
    says: "Couldn't load your books.",
    never: A_COUNT,
    then: () => screen.findByText("0 books on this shelf"),
  },
  ...["entries", "diary"].map((list) => ({
    name: `Movies & TV, ${list}`,
    page: <MoviesPage onSectionChange={() => {}} section="diary" />,
    request: `/api/watching/${list}`,
    says: "Couldn't load your films.",
    never: A_COUNT,
    then: () => screen.findByRole("button", { name: "Watched 0" }),
  })),
  ...(
    [
      ["projects", { kind: "inbox" }, "projects"],
      ["a list", { kind: "inbox" }, ""],
      ["a filter", { kind: "filter", filterId: "f" }, "filters/f/tasks"],
    ] as const
  ).map(([name, view, path]) => ({
    name: `Tasks, ${name}`,
    page: tasks(view),
    request: `/api/tasks${path && `/${path}`}`,
    says: "Couldn't load your tasks.",
    never: /No open tasks|0 open|down/,
    then: () =>
      path === "projects" || path === ""
        ? screen.findByText(/no tasks|no open tasks|nothing|clear/i)
        : screen.findByText("0 open tasks"),
  })),
  {
    name: "Tasks, history",
    page: tasks({ kind: "history" }),
    request: "/api/tasks/history",
    says: "Couldn't load your history.",
    never: /Nothing here yet|down/,
    then: () => screen.findByText("Nothing here yet."),
  },
  {
    name: "Tasks, karma",
    page: tasks({ kind: "karma" }),
    request: "/api/tasks/karma",
    says: "Couldn't load your karma.",
    never: /Connect Todoist/,
    // Its charts are a chunk of their own.
    open: () => screen.findByRole("alert", undefined, { timeout: 8000 }),
    then: () => screen.findByText("Connect Todoist"),
  },
];

describe("a request that failed", () => {
  it.each(CASES)(
    "is not taken for an answer: $name",
    async ({ page, request, says, never, then, open }) => {
      down.add(request);
      await show(page);
      await open?.();
      const alert = screen.getByText(says, { exact: false }).closest("[role]")!;
      expect(alert).toHaveAttribute("role", "alert");
      expect(screen.queryByText(never)).toBeNull();

      down.clear();
      fireEvent.click(
        within(alert as HTMLElement).getByRole("button", { name: "Try again" })
      );
      await then();
      expect(screen.queryByText(says, { exact: false })).toBeNull();
    }
  );
});

describe("a refresh that failed", () => {
  it.each(CASES.filter(({ open, name }) => !open && name !== CASES[0]!.name))(
    "keeps what was shown: $name",
    async ({ page, request, says, then }) => {
      const client = await show(page);
      await then();
      down.add(request);
      await act(() => client.refetchQueries());
      await then();
      expect(screen.queryByText(says, { exact: false })).toBeNull();
    }
  );
});

describe("a setting that did not load", () => {
  it("shows no place and no temperature unit as chosen", async () => {
    down.add("/api/settings/weather");
    await show(<WeatherSettings />);
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Couldn't load your weather settings."
    );
    expect(screen.queryByText("Not set")).toBeNull();
    const unit = screen.getByRole("combobox", { name: /Temperature unit/ });
    expect(unit).toHaveTextContent("Not loaded");
    expect(unit).toBeDisabled();

    down.clear();
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByText("Oslo")).toBeInTheDocument();
    expect(unit).toHaveTextContent("Fahrenheit");
    expect(unit).toBeEnabled();
  });

  it("does not say who sees a new recipe", async () => {
    down.add("/api/recipes/sharing");
    await show(<RecipeForm />);
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Couldn't load who sees your new recipes."
    );
    for (const name of ["Friends", "Only me"]) {
      expect(screen.getByRole("radio", { name })).not.toBeChecked();
    }
    down.clear();
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() =>
      expect(screen.getByRole("radio", { name: "Only me" })).toBeChecked()
    );
  });

  it.each([
    ["recipes", <RecipeSharingSettings key="r" />, "/api/recipes/sharing"],
    ["Movies & TV", <WatchSharingSettings key="w" />, "/api/watching/sharing"],
  ])("marks no choice as the current one: %s", async (_name, page, path) => {
    down.add(path);
    await show(page);
    const radios = screen.getAllByRole("radio");
    for (const radio of radios) {
      expect(radio).not.toBeChecked();
    }
    down.clear();
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() =>
      expect(
        screen
          .getAllByRole("radio")
          .filter((radio) => (radio as HTMLInputElement).checked)
      ).toHaveLength(1)
    );
  });
});

describe("a workout in progress", () => {
  const link = (name: string) => screen.queryByRole("link", { name });

  it("may be running when the server does not say", async () => {
    down.add(LIVE);
    await show(<Fitness />);
    expect(link("Start or resume workout")).toHaveAttribute(
      "href",
      "/dashboard/fitness/live"
    );
    expect(link("Start workout")).toBeNull();
  });

  it("is offered to be resumed, or started when there is none", async () => {
    await show(<Fitness />);
    expect(link("Resume workout")).not.toBeNull();
    cleanup();
    delete answers[LIVE];
    await show(<Fitness />);
    expect(link("Start workout")).not.toBeNull();
  });
});

describe("a food search that one database did not answer", () => {
  it.each([
    ["with what was found", [OATS]],
    ["and nothing was found", []],
  ])("says so %s", async (_name, foods) => {
    answers[SEARCH] = {
      foods,
      sources: [
        { source: "usda", status: "no_answer" },
        { source: "open_food_facts", status: "answered" },
      ],
    };
    await show(dialog);
    await searchOats();
    expect(screen.getByRole("alert")).toHaveTextContent(
      "USDA didn't answer, so foods may be missing."
    );
    answers[SEARCH] = { foods, sources: [] };
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
  });

  it("says when it was not asked", async () => {
    answers[SEARCH] = {
      foods: [],
      sources: [{ source: "usda", status: "not_asked" }],
    };
    await show(dialog);
    fireEvent.change(screen.getByPlaceholderText("Search foods"), {
      target: { value: "oats" },
    });
    expect(
      await screen.findByText(/only foods Kamille already has are shown/)
    ).toBeInTheDocument();
  });
});
