import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
} from "@testing-library/react";
import type { ReactNode } from "react";
import {
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from "vitest";
import { toast } from "sonner";
import { Route } from "@/routes/dashboard/settings/social";

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: vi.fn() },
}));

const account = vi.hoisted(() => ({
  isLoading: false,
  username: "cameron" as string | null,
}));

vi.mock("@/lib/auth/use-auth", () => ({
  useAuth: () => ({
    isLoading: account.isLoading,
    user: account.isLoading
      ? null
      : {
          id: "me",
          name: "Cameron",
          username: account.username,
          email: "n@example.com",
        },
  }),
}));

vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  Link: ({
    children,
    className,
    to,
    params,
    onClick,
  }: {
    children: ReactNode;
    className?: string;
    to: string;
    params?: { username: string };
    onClick?: () => void;
  }) => (
    <a
      className={className}
      href={params ? to.replace("$username", params.username) : to}
      onClick={onClick}
    >
      {children}
    </a>
  ),
}));

vi.mock("@/components/AvatarImage", () => ({
  AvatarImageComponent: ({ name }: { name: string | null }) => (
    <span>{name?.slice(0, 1)}</span>
  ),
}));

function json(body: unknown, status = 200) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

function friend(index: number) {
  return {
    userId: `user-${index}`,
    username: `user${index}`,
    displayName: `Person ${index}`,
    avatarUrl: null,
    since: "2026-12-01T00:00:00.000Z",
  };
}

function maya(relationship: "none" | "requested" | "friends" = "none") {
  return {
    user: {
      id: "user-maya",
      username: "maya",
      displayName: "Maya Chen",
      avatarUrl: null,
    },
    settings: { visibility: "public" as const },
    viewerState: { isOwner: false, relationship },
  };
}

const fetchMock = vi.fn();

function installFetch(
  handler: (url: string, init?: RequestInit) => Response | Promise<Response>
) {
  fetchMock.mockImplementation((url: string, init?: RequestInit) =>
    handler(String(url), init)
  );
}

function base(url: string, init?: RequestInit): Response | Promise<Response> {
  const path = new URL(url, "http://local").pathname;
  if (path === "/api/settings/social") {
    return json({
      settings: {
        profile_visibility: "public",
        bio: null,
        location: null,
        website: null,
      },
    });
  }
  if (path === "/api/watching/sharing") {
    return json({
      sharing: {
        defaultVisibility: "private",
        counts: { private: 0, followers: 0, public: 0 },
      },
    });
  }
  if (path === "/api/recipes/sharing") {
    return json({
      sharing: {
        defaultVisibility: "private",
        counts: { private: 0, followers: 0 },
      },
    });
  }
  if (path === "/api/social/search") {
    return json({ people: [] });
  }
  if (path === "/api/social/blocks") {
    return json({ people: [], nextCursor: null });
  }
  if (path === "/api/social/friend-requests") {
    return json({ incoming: [], outgoing: [] });
  }
  if (path === "/api/social/friends" && init?.method === "POST") {
    return json({ relationship: "requested" });
  }
  if (path === "/api/social/friends") {
    return json({ friends: [friend(0)], total: 1 });
  }
  return json({});
}

/** Longer than the pause PeopleSearch waits for after the last letter. */
const PAST_SEARCH_DELAY_MS = 300;

let client: QueryClient;

/**
 * Moves the fake clock past the search delay, and again for as long as that
 * starts new requests, so every answer has been drawn. The tests look at the
 * page after this instead of polling for it, so a busy computer cannot make
 * one fail.
 */
async function settle() {
  let sent: number;
  do {
    sent = fetchMock.mock.calls.length;
    await act(() => vi.advanceTimersByTimeAsync(PAST_SEARCH_DELAY_MS));
  } while (
    fetchMock.mock.calls.length > sent ||
    client.isFetching() + client.isMutating() > 0
  );
}

function searchRequests() {
  return fetchMock.mock.calls
    .map(([url]) => String(url))
    .filter((url) => url.includes("/api/social/search"));
}

async function renderPage() {
  client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  const Page = Route.options.component!;
  const page = () => (
    <QueryClientProvider client={client}>
      <Page />
    </QueryClientProvider>
  );
  const { rerender } = render(page());
  await settle();
  return { redraw: () => rerender(page()) };
}

async function search(value: string) {
  fireEvent.change(screen.getByLabelText("Name or username"), {
    target: { value },
  });
  await settle();
}

// The router splits the page into a chunk that loads on first render. Loading
// it takes seconds on a busy computer, so do it before any test is timed.
beforeAll(async () => {
  await Route.options.component!.preload?.();
}, 60_000);

beforeEach(() => {
  vi.useFakeTimers();
  account.isLoading = false;
  account.username = "cameron";
  fetchMock.mockReset();
  vi.stubGlobal("fetch", fetchMock);
  vi.mocked(toast.success).mockReset();
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe("settings friends search", () => {
  it("puts search above the friends list and does not search an empty field", async () => {
    installFetch(base);
    await renderPage();
    const field = screen.getByLabelText("Name or username");
    const card = document.getElementById("friends");
    expect(card?.contains(field)).toBe(true);
    expect(screen.getByText("Person 0")).toBeTruthy();
    expect(card?.contains(screen.getByText("Person 0"))).toBe(true);
    expect(
      field.compareDocumentPosition(screen.getByText("Person 0")) &
        Node.DOCUMENT_POSITION_FOLLOWING
    ).toBeTruthy();
    expect(searchRequests()).toEqual([]);
    expect(screen.queryByText(/No friends yet/)).toBeNull();
  });

  it("keeps the search when you have no friends", async () => {
    installFetch((url, init) => {
      const path = new URL(url, "http://local").pathname;
      if (path === "/api/social/friends" && !init?.method) {
        return json({ friends: [], total: 0 });
      }
      return base(url, init);
    });
    await renderPage();
    expect(screen.getByLabelText("Name or username")).toBeTruthy();
    expect(
      screen.getByText("No friends yet. Search for someone to add.")
    ).toBeTruthy();
  });

  it("waits for two letters before searching", async () => {
    installFetch(base);
    await renderPage();
    await search("m");
    expect(searchRequests()).toEqual([]);
    await search("ma");
    expect(searchRequests()).toEqual(["/api/social/search?q=ma"]);
  });

  it("shows a match, a miss and a search error", async () => {
    installFetch((url, init) => {
      const path = new URL(url, "http://local").pathname;
      if (path === "/api/social/search") {
        const query = new URL(url, "http://local").searchParams.get("q");
        if (query === "nobody") {
          return json({ people: [] });
        }
        if (query === "down") {
          return json({ error: "nope" }, 500);
        }
        return json({ people: [maya("friends")] });
      }
      return base(url, init);
    });
    await renderPage();
    expect(screen.getByText("Person 0")).toBeTruthy();
    await search("maya");
    expect(screen.getByText("Maya Chen")).toBeTruthy();
    expect(
      screen.getByRole("button", { name: /^Friends with Maya Chen/ })
    ).toBeTruthy();
    expect(screen.queryByText("Person 0")).toBeNull();
    expect(fetchMock).toHaveBeenCalledWith("/api/social/search?q=maya");

    await search("");
    expect(screen.getByText("Person 0")).toBeTruthy();
    expect(screen.queryByText("Maya Chen")).toBeNull();

    await search("nobody");
    expect(screen.getByText(/No one on Kamille matches “nobody”/)).toBeTruthy();

    await search("down");
    expect(
      screen.getByText("Couldn't search right now. Please try again.")
    ).toBeTruthy();
  });

  it("says when the friends list fails to load", async () => {
    installFetch((url, init) => {
      const path = new URL(url, "http://local").pathname;
      if (path === "/api/social/friends" && !init?.method) {
        return json({ error: "nope" }, 500);
      }
      return base(url, init);
    });
    await renderPage();
    expect(
      screen.getByText("Couldn't load friends. Please try again.")
    ).toBeTruthy();
    expect(screen.getByLabelText("Name or username")).toBeTruthy();
  });

  it("updates the result and the requests list after adding a friend", async () => {
    let sent = false;
    installFetch((url, init) => {
      const path = new URL(url, "http://local").pathname;
      if (path === "/api/social/friends" && init?.method === "POST") {
        sent = true;
        return json({ relationship: "requested" });
      }
      if (path === "/api/social/search") {
        return json({
          people: [maya(sent ? "requested" : "none")],
        });
      }
      if (path === "/api/social/friend-requests") {
        return json({
          incoming: [],
          outgoing: sent
            ? [
                {
                  id: "req-1",
                  userId: "user-maya",
                  username: "maya",
                  displayName: "Maya Chen",
                  avatarUrl: null,
                  status: "pending",
                  createdAt: "2026-12-01T00:00:00.000Z",
                },
              ]
            : [],
        });
      }
      if (path === "/api/social/friends") {
        return json({ friends: [], total: 0 });
      }
      return base(url, init);
    });
    await renderPage();
    await search("maya");
    fireEvent.click(screen.getByRole("button", { name: "Add friend" }));
    await settle();
    expect(toast.success).toHaveBeenCalledWith(
      "Friend request sent to Maya Chen"
    );
    expect(
      screen.getAllByRole("button", { name: /^Requested/ }).length
    ).toBeGreaterThan(0);
    expect(screen.getByText("Sent")).toBeTruthy();
    expect(screen.getAllByText("Maya Chen").length).toBeGreaterThan(1);
  });

  it("says how many friends are shown and loads the rest", async () => {
    const all = Array.from({ length: 101 }, (_, index) => friend(index));
    installFetch((url, init) => {
      const path = new URL(url, "http://local").pathname;
      if (path === "/api/social/friends" && !init?.method) {
        const parsed = new URL(url, "http://local");
        const offset = Number(parsed.searchParams.get("offset") ?? 0);
        const limit = Number(parsed.searchParams.get("limit") ?? 100);
        return json({
          friends: all.slice(offset, offset + limit),
          total: all.length,
        });
      }
      return base(url, init);
    });
    await renderPage();
    expect(screen.getByText("Showing 100 of 101")).toBeTruthy();
    expect(screen.queryByText("Person 100")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Show more" }));
    await settle();
    expect(screen.getByText("Person 100")).toBeTruthy();
    expect(screen.queryByText(/Showing/)).toBeNull();
  });

  it("does not repeat an id or a field label", async () => {
    installFetch(base);
    await renderPage();
    const ids = [...document.querySelectorAll("[id]")].map((el) => el.id);
    expect(new Set(ids).size).toBe(ids.length);
    expect(ids.filter((id) => id === "friends-search")).toEqual([
      "friends-search",
    ]);
    const labelled = [...document.querySelectorAll("label[for]")].map((el) =>
      el.getAttribute("for")
    );
    expect(new Set(labelled).size).toBe(labelled.length);
    expect(screen.getAllByLabelText("Name or username")).toHaveLength(1);
  });
});

describe("sharing settings", () => {
  it("puts Music sharing right after Movies & TV sharing", async () => {
    installFetch((url, init) =>
      new URL(url, "http://local").pathname === "/api/integrations/spotify/feed"
        ? json({ connected: true, enabled: true })
        : base(url, init)
    );
    await renderPage();
    expect(
      screen.getByRole("switch", {
        name: "Show songs I add to my public playlists in the Feed",
      })
    ).toBeChecked();
    const watch = document.getElementById("watch-sharing");
    const music = document.getElementById("music-sharing");
    expect(watch?.nextElementSibling).toBe(music);
    expect(music).toHaveTextContent("Music sharing");
  });
});

it("asks once for each card when the account arrives after the page", async () => {
  installFetch(base);
  account.isLoading = true;
  const { redraw } = await renderPage();
  expect(screen.getByText("Loading settings...")).toBeInTheDocument();

  account.isLoading = false;
  redraw();
  await settle();

  expect(screen.getByText("Movies & TV sharing")).toBeInTheDocument();
  const asked = fetchMock.mock.calls.map(([url]) => String(url));
  for (const path of ["/api/watching/sharing", "/api/recipes/sharing"]) {
    expect(asked.filter((url) => url === path)).toHaveLength(1);
  }
});

describe("your own profile texts", () => {
  const stored = {
    profile_visibility: "private",
    bio: "I row on Sundays",
    location: "Bergen",
    website: null,
  };

  it("are there without a username, and saving keeps them", async () => {
    account.username = null;
    const saved: unknown[] = [];
    installFetch((url, init) => {
      if (new URL(url, "http://local").pathname === "/api/settings/social") {
        if (init?.method === "POST") {
          saved.push(JSON.parse(String(init.body)));
          return json({ success: true });
        }
        return json({ settings: stored });
      }
      return base(url, init);
    });
    await renderPage();
    expect(screen.getByLabelText("Bio")).toHaveValue("I row on Sundays");
    fireEvent.change(screen.getByLabelText("Location"), {
      target: { value: "Oslo" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Save Changes" }));
    await settle();
    expect(saved).toEqual([{ ...stored, location: "Oslo" }]);
  });

  it("are no empty form when they could not be loaded", async () => {
    installFetch((url, init) =>
      new URL(url, "http://local").pathname === "/api/settings/social"
        ? json({ error: "nope" }, 500)
        : base(url, init)
    );
    await renderPage();
    expect(screen.getByText(/Error loading settings/)).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Save Changes" })).toBeNull();
  });
});
