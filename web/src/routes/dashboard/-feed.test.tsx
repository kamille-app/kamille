import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { FeedPage } from "@/components/feed/FeedPage";

vi.mock("@tanstack/react-router", async (importOriginal) => {
  const actual =
    await importOriginal<typeof import("@tanstack/react-router")>();
  return {
    ...actual,
    Link: ({ children, to }: { children: ReactNode; to: string }) => (
      <a href={typeof to === "string" ? to : "#"}>{children}</a>
    ),
    createFileRoute: () => (options: unknown) => options,
  };
});

vi.mock("@/lib/auth/use-auth", () => ({
  useAuth: () => ({
    user: { id: "me", username: "ada" },
  }),
}));

vi.mock("@/components/feed/FindPeopleCard", () => ({
  FindPeopleCard: () => null,
}));

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

class FakeObserver implements IntersectionObserver {
  readonly root = null;
  readonly rootMargin = "";
  readonly scrollMargin = "";
  readonly thresholds = [];
  observe() {}
  unobserve() {}
  disconnect() {}
  takeRecords() {
    return [];
  }
}

function item(id: string, title: string, startTime: string, likesCount = 0) {
  return {
    id,
    userId: "me",
    providerSlug: null,
    sport: "run",
    title,
    startTime,
    distanceM: 5000,
    durationSec: 1500,
    elevationGainM: null,
    likesCount,
    commentsCount: 0,
    visibility: "followers",
    routePolyline: null,
    authorName: "Ada",
    authorUsername: "ada",
    authorImage: null,
    authorAvatarUrl: null,
    didUserLike: false,
  };
}

/** In the time zone of the page, which the days of the feed are in. */
const the19th = (hour: number) => new Date(2026, 11, 19, hour).toISOString();

const pageOne = {
  items: [
    item("a1", "Morning run", "2026-12-20T08:00:00.000Z"),
    item("a2", "Evening run", the19th(18), 1),
  ],
  updates: [
    {
      type: "book",
      event: "finished",
      id: "book:1:finished",
      day: "2026-12-20",
      sortAt: "2026-12-20T09:00:00.000Z",
      userId: "me",
      authorName: "Ada",
      authorUsername: "ada",
      authorAvatarUrl: null,
      likesCount: 0,
      commentsCount: 0,
      didUserLike: false,
      entryId: "e1",
      shelf: "read",
      title: "Page one book",
      authors: "Author",
      coverUrl: null,
      rating: null,
      review: null,
      reviewHasSpoilers: false,
    },
  ],
  nextCursor: "cursor-2",
  hasMore: true,
};

const pageTwo = {
  items: [
    item("a3", "Split day run", the19th(7)),
    item("a4", "Old import", "2020-01-02T08:00:00.000Z", 2),
  ],
  updates: [
    {
      type: "book",
      event: "finished",
      id: "book:2:finished",
      day: "2020-01-02",
      sortAt: "2020-01-02T09:00:00.000Z",
      userId: "me",
      authorName: "Ada",
      authorUsername: "ada",
      authorAvatarUrl: null,
      likesCount: 0,
      commentsCount: 0,
      didUserLike: false,
      entryId: "e2",
      shelf: "read",
      title: "Old book",
      authors: "Author",
      coverUrl: null,
      rating: null,
      review: null,
      reviewHasSpoilers: false,
    },
  ],
  nextCursor: null,
  hasMore: false,
};

function renderFeed() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <FeedPage />
    </QueryClientProvider>
  );
  return client;
}

describe("Feed page", () => {
  beforeEach(() => {
    vi.stubGlobal("IntersectionObserver", FakeObserver);
  });

  it("loads the second page and merges a split day", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo) => {
        const url = String(input);
        if (url.startsWith("/api/social/friends")) {
          return Response.json({ friends: [{ userId: "friend" }] });
        }
        if (url.includes("cursor=cursor-2")) {
          return Response.json(pageTwo);
        }
        if (url.startsWith("/api/feed")) {
          return Response.json(pageOne);
        }
        return Response.json({});
      })
    );
    renderFeed();
    expect(await screen.findByText("Morning run")).toBeTruthy();
    expect(screen.queryByText("Old import")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Load more" }));
    expect(await screen.findByText("Old import")).toBeTruthy();
    expect(screen.getByText("Split day run")).toBeTruthy();
    const evening = screen.getByText("Evening run").closest("section");
    const split = screen.getByText("Split day run").closest("section");
    expect(evening).toBe(split);
    expect(screen.getByText("Old book")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Load more" })).toBeNull();
  });

  it("likes a post from the second page in place", async () => {
    const fetchMock = vi.fn(async (input: RequestInfo, init?: RequestInit) => {
      const url = String(input);
      if (url.startsWith("/api/social/friends")) {
        return Response.json({ friends: [{ userId: "friend" }] });
      }
      if (url.includes("/likes") && init?.method === "POST") {
        return Response.json({ liked: true, likesCount: 3 });
      }
      if (url.includes("cursor=cursor-2")) {
        return Response.json(pageTwo);
      }
      if (url.startsWith("/api/feed")) {
        return Response.json(pageOne);
      }
      return Response.json({});
    });
    vi.stubGlobal("fetch", fetchMock);
    renderFeed();
    expect(await screen.findByText("Morning run")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Load more" }));
    const old = await screen.findByRole("article", { name: "Old import" });
    fireEvent.click(within(old).getByRole("button", { pressed: false }));
    await waitFor(() => {
      expect(within(old).getByText("3")).toBeTruthy();
    });
    expect(screen.getByText("Morning run")).toBeTruthy();
    expect(screen.getByText("Old import")).toBeTruthy();
  });

  it("keeps page one and offers retry when page two fails", async () => {
    let fail = true;
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo) => {
        const url = String(input);
        if (url.startsWith("/api/social/friends")) {
          return Response.json({ friends: [{ userId: "friend" }] });
        }
        if (url.includes("cursor=cursor-2")) {
          if (fail) {
            fail = false;
            return new Response("nope", { status: 500 });
          }
          return Response.json(pageTwo);
        }
        if (url.startsWith("/api/feed")) {
          return Response.json(pageOne);
        }
        return Response.json({});
      })
    );
    renderFeed();
    expect(await screen.findByText("Morning run")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Load more" }));
    expect(
      await screen.findByText("Couldn't load older posts. Please try again.")
    ).toBeTruthy();
    expect(screen.getByText("Morning run")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Retry" }));
    expect(await screen.findByText("Old import")).toBeTruthy();
  });

  it("tells a song liked and added to a playlist once, across pages", async () => {
    const at = (hour: number) => new Date(2026, 11, 20, hour).toISOString();
    const music = (id: string, listId: string, name: string, time: string) => ({
      type: "playlist",
      event: "added",
      id,
      day: "2026-12-20",
      sortAt: time,
      userId: "me",
      authorName: "Ada",
      authorUsername: "ada",
      authorAvatarUrl: null,
      likesCount: 0,
      commentsCount: 0,
      didUserLike: false,
      playlist: {
        id: listId,
        name,
        url: "https://open.spotify.com/x",
        image: null,
      },
      songCount: 1,
      songs: [
        {
          id: "t1",
          name: "Song",
          url: "https://open.spotify.com/track/t1",
          image: null,
          album: null,
          artists: [],
          addedAt: time,
          expiresAt: Date.now() + 86_400_000,
        },
      ],
      expiresAt: Date.now() + 86_400_000,
    });
    const added = music("spotify-playlist:added", "p1", "Road Trip", at(13));
    const liked = music(
      "spotify-playlist:liked",
      "liked-songs",
      "Liked Songs",
      at(12)
    );
    const requests: string[] = [];
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
        const url = String(input);
        if (url.startsWith("/api/social/friends")) {
          return Response.json({ friends: [{ userId: "friend" }] });
        }
        if (init?.method === "POST") {
          requests.push(url);
          return Response.json({ liked: true, likesCount: 1 });
        }
        if (url.includes("cursor=")) {
          return Response.json({
            items: [],
            updates: [liked],
            nextCursor: null,
            hasMore: false,
          });
        }
        return Response.json({
          items: [],
          updates: [added],
          nextCursor: "cursor-2",
          hasMore: true,
        });
      })
    );
    renderFeed();
    await screen.findByLabelText("Ada: Added a song to Road Trip");
    fireEvent.click(screen.getByRole("button", { name: "Load more" }));
    const row = await screen.findByLabelText(
      "Ada: Liked a song and added it to Road Trip"
    );
    expect(screen.getAllByTestId("feed-update")).toHaveLength(1);
    expect(screen.getByText("1 update")).toBeInTheDocument();
    // A new like goes to the playlist row's own key.
    fireEvent.click(within(row).getByRole("button", { name: /likes/ }));
    await waitFor(() => expect(requests).toHaveLength(1));
    expect(decodeURIComponent(requests[0])).toBe(
      "/api/feed/updates/spotify-playlist:added/likes"
    );
  });
});
