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
import type { ComponentType, ReactNode } from "react";
import {
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from "vitest";
import { withFeedCommentsCount } from "@/lib/feed/feed-cache";
import {
  profileActivitiesKey,
  profileSettingsKey,
  updateProfilePages,
} from "@/lib/social/profile-cache";

const page = vi.hoisted(() => ({
  loaderData: undefined as unknown,
  viewer: null as { id: string } | null,
}));

vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  Link: ({ children }: { children: ReactNode }) => (
    <a href="#top">{children}</a>
  ),
  createFileRoute: () => (options: object) => ({
    options,
    useParams: () => ({ username: "ada" }),
    useLoaderData: () => page.loaderData,
  }),
}));

vi.mock("@/lib/auth/use-auth", () => ({
  useAuth: () => ({ user: page.viewer }),
}));

vi.mock("@/components/layout/AppShell", () => ({
  AppShell: ({ children }: { children: ReactNode }) => <>{children}</>,
}));

vi.mock("sonner", () => ({ toast: { error: vi.fn(), success: vi.fn() } }));

vi.mock("@/components/travel/ProfileTravelMap", () => ({
  default: ({ username }: { username: string }) => <p>Map of {username}</p>,
}));

import { Route } from "./$username";

/** Observers that are watching now. `scrollToEnd` tells them all. */
const watching = new Set<FakeObserver>();
class FakeObserver implements IntersectionObserver {
  readonly root = null;
  readonly rootMargin = "";
  readonly scrollMargin = "";
  readonly thresholds = [];
  constructor(readonly callback: IntersectionObserverCallback) {}
  observe() {
    watching.add(this);
  }
  unobserve() {}
  disconnect() {
    watching.delete(this);
  }
  takeRecords() {
    return [];
  }
}

function scrollToEnd() {
  for (const observer of [...watching]) {
    observer.callback(
      [{ isIntersecting: true } as IntersectionObserverEntry],
      observer
    );
  }
}

function activity(title: string, startTime: string | null, likesCount = 0) {
  return {
    id: `id-${title}`,
    userId: "ada-id",
    providerSlug: null,
    sport: "run",
    title,
    startTime,
    distanceM: 5000,
    durationSec: 1500,
    elevationGainM: null,
    likesCount,
    commentsCount: 0,
    didUserLike: false,
    createdAt: "2026-12-20T08:00:00.000Z",
  };
}

function body(
  activities: ReturnType<typeof activity>[] | undefined,
  nextCursor?: string,
  displayName = "Ada Lovelace"
) {
  return {
    user: { id: "ada-id", username: "ada", displayName, avatarUrl: null },
    settings: { visibility: "public" },
    counts: { friends: 1 },
    viewerState: {
      isOwner: false,
      relationship: page.viewer ? "friends" : null,
      canViewActivities: activities !== undefined,
    },
    ...(activities
      ? { activities, nextCursor, hasMore: nextCursor !== undefined }
      : {}),
  };
}

// The server puts rows with no start time first; the page shows them last.
const first = body(
  [
    activity("No date", null),
    activity("Newest", "2026-12-20T12:00:00.000Z"),
    activity("Noon", "2026-12-19T12:00:00.000Z"),
  ],
  "cursor-2"
);
// Starts on the first page's last day, and repeats its last row.
const second = body(
  [
    activity("Noon", "2026-12-19T12:00:00.000Z"),
    activity("Same day", "2026-12-19T11:59:00.000Z"),
    activity("Older", "2025-06-02T12:00:00.000Z", 4),
  ],
  "cursor-3",
  "Later Name"
);
const third = body([activity("Oldest", "2015-01-02T12:00:00.000Z")]);

const fetchMock = vi.fn();
type Answer = () => Response | Promise<Response>;

function serve(answers: Record<string, Answer> = {}) {
  const pages: Record<string, Answer> = {
    first: () => Response.json(first),
    "cursor-2": () => Response.json(second),
    "cursor-3": () => Response.json(third),
    ...answers,
  };
  fetchMock.mockImplementation(async (input: string) => {
    const url = new URL(input, "http://local");
    if (url.pathname.endsWith("/likes")) {
      return pages.like!();
    }
    if (!url.pathname.startsWith("/api/social/profile/")) {
      return Response.json({});
    }
    return pages[url.searchParams.get("cursor") ?? "first"]!();
  });
}

const requestsFor = (cursor: string) =>
  fetchMock.mock.calls.filter(([url]) => String(url).includes(cursor)).length;

const titles = () =>
  screen.getAllByRole("article").map((row) => row.getAttribute("aria-label"));

const loadMore = () => screen.queryByRole("button", { name: "Load more" });

async function renderProfile(loaderData: unknown = first) {
  page.loaderData = loaderData;
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  const Page = Route.options.component as ComponentType;
  render(
    <QueryClientProvider client={client}>
      <Page />
    </QueryClientProvider>
  );
  await screen.findByRole("heading", { name: "Ada Lovelace" });
  await settled(client);
  return client;
}

const settled = (client: QueryClient) =>
  waitFor(() => expect(client.isFetching()).toBe(0));

// The route's component loads on demand; the first test must not wait for it.
beforeAll(async () => {
  const component = Route.options.component as {
    preload?: () => Promise<unknown>;
  };
  await component.preload?.();
});

beforeEach(() => {
  page.viewer = { id: "friend-id" };
  watching.clear();
  fetchMock.mockReset();
  vi.stubGlobal("fetch", fetchMock);
  vi.stubGlobal("IntersectionObserver", FakeObserver);
  serve();
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

it("has a travel map only when the server says it is shared", async () => {
  const shared = { ...first, travel: true };
  serve({ first: () => Response.json(shared) });
  await renderProfile(shared);
  expect(await screen.findByText("Map of ada")).toBeInTheDocument();
  cleanup();
  serve();
  await renderProfile();
  expect(screen.queryByText("Map of ada")).toBeNull();
});

describe("older activities on a profile", () => {
  it("asks again on opening, so a changed friendship shows", async () => {
    // The page's own data was read a moment ago, on hovering the link, and
    // the friendship ended since.
    const closed = { ...first, activities: [], nextCursor: null };
    serve({ first: () => Response.json(closed) });
    await renderProfile(first);
    await waitFor(() =>
      expect(screen.queryAllByRole("article")).toHaveLength(0)
    );
    expect(requestsFor("/api/social/profile/ada")).toBe(1);
  });

  it("adds each page in order, once, and stops at the end", async () => {
    await renderProfile();
    expect(titles()).toEqual(["Newest", "Noon"]);

    fireEvent.click(loadMore()!);
    await screen.findByText("Older");
    expect(titles()).toEqual(["Newest", "Noon", "Same day", "Older"]);

    fireEvent.click(await screen.findByRole("button", { name: "Load more" }));
    await screen.findByText("Oldest");
    expect(titles()).toEqual([
      "Newest",
      "Noon",
      "Same day",
      "Older",
      "Oldest",
      "No date",
    ]);
    expect(loadMore()).toBeNull();
    expect(watching.size).toBe(0);
    expect(requestsFor("cursor-2")).toBe(1);
    expect(requestsFor("cursor-3")).toBe(1);
  });

  it("asks once when the button is pressed, also with a scroll", async () => {
    await renderProfile();
    const button = loadMore()!;
    act(() => {
      button.click();
      button.click();
      scrollToEnd();
    });
    await screen.findByText("Older");
    expect(requestsFor("cursor-2")).toBe(1);
    expect(requestsFor("cursor-3")).toBe(0);
  });

  it("asks once per scroll to the end", async () => {
    const client = await renderProfile();
    expect(requestsFor("cursor")).toBe(0);
    act(() => {
      scrollToEnd();
      scrollToEnd();
    });
    await screen.findByText("Older");
    expect(requestsFor("cursor-2")).toBe(1);
    expect(requestsFor("cursor-3")).toBe(0);

    await settled(client);
    act(scrollToEnd);
    await screen.findByText("Oldest");
    expect(requestsFor("cursor-3")).toBe(1);
    act(scrollToEnd);
    expect(requestsFor("/api/social/profile/ada")).toBe(3);
  });

  it("keeps the header from the first page", async () => {
    await renderProfile();
    fireEvent.click(loadMore()!);
    await screen.findByText("Older");
    expect(screen.queryByText("Later Name")).toBeNull();
    expect(
      screen.getByRole("heading", { name: "Ada Lovelace" })
    ).toBeInTheDocument();
  });

  it("keeps what it has and offers a retry when a page fails", async () => {
    let fail = true;
    serve({
      "cursor-2": () =>
        fail ? new Response("no", { status: 500 }) : Response.json(second),
    });
    await renderProfile();
    act(scrollToEnd);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Couldn't load older activities. Please try again."
    );
    expect(titles()).toEqual(["Newest", "Noon"]);
    act(scrollToEnd);
    expect(requestsFor("cursor-2")).toBe(1);

    fail = false;
    fireEvent.click(screen.getByRole("button", { name: "Retry" }));
    await screen.findByText("Older");
    expect(screen.queryByRole("alert")).toBeNull();
    expect(titles()).toEqual(["Newest", "Noon", "Same day", "Older"]);
  });

  it("stops asking when the server refuses the cursor", async () => {
    serve({
      "cursor-2": () =>
        Response.json({ error: "Invalid cursor" }, { status: 400 }),
    });
    await renderProfile();
    act(scrollToEnd);
    expect(await screen.findByRole("status")).toHaveTextContent(
      "Reload the page"
    );
    expect(titles()).toEqual(["Newest", "Noon", "No date"]);
    expect(loadMore()).toBeNull();
    expect(screen.queryByRole("button", { name: "Retry" })).toBeNull();
    act(scrollToEnd);
    expect(requestsFor("cursor-2")).toBe(1);
  });

  it("shows no button when everything fits on one page", async () => {
    serve({ first: () => Response.json(third) });
    await renderProfile(third);
    expect(titles()).toEqual(["Oldest"]);
    expect(loadMore()).toBeNull();
    expect(watching.size).toBe(0);
  });

  it("shows neither activities nor a button on a closed profile", async () => {
    const closed = body(undefined);
    serve({ first: () => Response.json(closed) });
    await renderProfile(closed);
    expect(
      screen.getByText("Only friends can see this profile's activity.")
    ).toBeInTheDocument();
    expect(screen.queryAllByRole("article")).toHaveLength(0);
    expect(loadMore()).toBeNull();
  });

  it("loads older activities when signed out", async () => {
    page.viewer = null;
    const loaded = body(first.activities, "cursor-2");
    serve({ first: () => Response.json(loaded) });
    await renderProfile(loaded);
    act(scrollToEnd);
    expect(await screen.findByText("Older")).toBeInTheDocument();
  });
});

describe("likes and comments on a later page", () => {
  async function withSecondPage(answers: Record<string, Answer>) {
    serve(answers);
    const client = await renderProfile();
    fireEvent.click(loadMore()!);
    const row = await screen.findByRole("article", { name: "Older" });
    await settled(client);
    const heart = () => within(row).getAllByRole("button", { pressed: false });
    return { client, row, like: () => fireEvent.click(heart()[0]!) };
  }

  it("likes the row, and the like is there after a refetch", async () => {
    let liked = false;
    const { client, row, like } = await withSecondPage({
      "cursor-2": () =>
        Response.json({
          ...second,
          activities: second.activities!.map((item) =>
            item.title === "Older" && liked
              ? { ...item, didUserLike: true, likesCount: 6 }
              : item
          ),
        }),
      like: () => {
        liked = true;
        return Response.json({ liked: true, likesCount: 6 });
      },
    });
    like();
    await waitFor(() => expect(within(row).getByText("6")).toBeTruthy());
    await act(() => client.invalidateQueries({ queryKey: ["profile"] }));
    expect(requestsFor("cursor-2")).toBe(2);
    expect(within(row).getByText("6")).toBeTruthy();
    expect(within(row).getByRole("button", { pressed: true })).toBeTruthy();
    expect(titles()).toEqual(["Newest", "Noon", "Same day", "Older"]);
  });

  it("undoes only that row when the like fails, and keeps later pages", async () => {
    let failLike = () => {};
    const { client, row, like } = await withSecondPage({
      like: () =>
        new Promise<Response>((resolve) => {
          failLike = () => resolve(new Response("{}", { status: 500 }));
        }),
    });
    like();
    await waitFor(() => expect(within(row).getByText("5")).toBeTruthy());
    act(scrollToEnd);
    await screen.findByText("Oldest");
    await settled(client);
    await act(async () => failLike());
    await waitFor(() => expect(within(row).getByText("4")).toBeTruthy());
    expect(titles()).toContain("Oldest");
  });

  it("keeps a like made while the next page is loading", async () => {
    let sendThird = () => {};
    let slow = true;
    const { client, row, like } = await withSecondPage({
      "cursor-3": () =>
        slow
          ? new Promise<Response>((resolve) => {
              sendThird = () => resolve(Response.json(third));
            })
          : Response.json(third),
      like: () => Response.json({ liked: true, likesCount: 9 }),
    });
    act(scrollToEnd);
    await waitFor(() => expect(requestsFor("cursor-3")).toBe(1));
    slow = false;
    like();
    await waitFor(() => expect(within(row).getByText("9")).toBeTruthy());
    await act(async () => sendThird());
    expect(within(row).getByText("9")).toBeTruthy();
    // The cancelled page is asked for again and arrives beside the like.
    await waitFor(() => expect(watching.size).toBe(1));
    act(scrollToEnd);
    await screen.findByText("Oldest");
    await settled(client);
    expect(within(row).getByText("9")).toBeTruthy();
  });

  it("changes a comment count without touching what Settings keeps", async () => {
    const { client, row } = await withSecondPage({});
    const settings = { settings: { bio: "mine" } };
    client.setQueryData(profileSettingsKey("ada"), settings);
    await act(() =>
      updateProfilePages(client, (old) =>
        withFeedCommentsCount(
          old,
          { type: "activity", id: "id-Older" },
          () => 7
        )
      )
    );
    await waitFor(() => expect(within(row).getByText("7")).toBeTruthy());
    expect(client.getQueryData(profileSettingsKey("ada"))).toEqual(settings);
    expect(client.getQueryData(profileActivitiesKey("ada"))).toHaveProperty(
      "pages"
    );
  });
});
