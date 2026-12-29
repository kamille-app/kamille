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
import type { ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type {
  BooksHalf,
  DashboardMedia,
  MusicHalf,
  WatchingHalf,
} from "@/lib/dashboard/media-view";
import { RecentMedia, RecentMediaBox } from "./RecentMedia";

vi.mock("@tanstack/react-router", () => ({
  Link: ({
    children,
    to,
    className,
    search,
  }: {
    children: ReactNode;
    to: string;
    className?: string;
    search?: Record<string, string | undefined>;
  }) => {
    const params = new URLSearchParams();
    for (const [key, value] of Object.entries(search ?? {})) {
      if (value != null) params.set(key, value);
    }
    const query = params.toString();
    return (
      <a className={className} href={query ? `${to}?${query}` : to}>
        {children}
      </a>
    );
  },
}));

const NOW = new Date("2026-12-13T20:00:00.000Z");

const music: MusicHalf = {
  recent: [
    {
      id: "kerala",
      name: "Kerala",
      artists: "Bonobo",
      imageUrl: "https://example.com/kerala.jpg",
      url: "https://open.spotify.com/track/kerala",
      playedAt: new Date(NOW.getTime() - 18 * 60_000).toISOString(),
    },
  ],
  topArtists: [
    {
      id: "with-genre",
      name: "Artist With Genre",
      imageUrl: "https://example.com/artist.jpg",
      genre: "Downtempo",
      url: "https://open.spotify.com/artist/with-genre",
    },
    {
      id: "no-genre",
      name: "Artist Without Genre",
      imageUrl: null,
      genre: null,
      url: null,
    },
  ],
  topTracks: [
    {
      id: "gloves",
      name: "White Gloves",
      artists: "Khruangbin",
      imageUrl: null,
      url: "https://open.spotify.com/track/gloves",
    },
  ],
};

const books: BooksHalf = {
  reading: [
    {
      id: "pages",
      title: "The Left Hand of Darkness",
      authors: "Ursula K. Le Guin",
      coverUrl: "https://example.com/left.jpg",
      pageCount: 304,
      progressPages: 196,
      progressPercent: null,
    },
    {
      id: "percent",
      title: "Percent Only",
      authors: "Ada Lovelace",
      coverUrl: null,
      pageCount: null,
      progressPages: null,
      progressPercent: 64,
    },
    {
      id: "none",
      title: "No Progress",
      authors: "Grace Hopper",
      coverUrl: null,
      pageCount: 200,
      progressPages: null,
      progressPercent: 40,
    },
  ],
  finished: [
    {
      id: "four",
      title: "Project Hail Mary",
      authors: "Andy Weir",
      coverUrl: "https://example.com/hail.jpg",
      finishedOn: "2026-11-24",
      finishPrecision: 1,
      rating: 4.5,
    },
    {
      id: "three",
      title: "Why We Sleep",
      authors: "Matthew Walker",
      coverUrl: null,
      finishedOn: "2026-11-11",
      finishPrecision: 1,
      rating: 3.5,
    },
    {
      id: "none-stars",
      title: "Unrated Book",
      authors: "Octavia Butler",
      coverUrl: null,
      finishedOn: "2026-12-06",
      finishPrecision: 1,
      rating: null,
    },
  ],
};

const watching: WatchingHalf = {
  films: [
    {
      id: "about-time",
      entryId: "20000000-0000-4000-8000-000000000010",
      title: "About Time",
      year: 2013,
      director: "Richard Curtis",
      posterUrl: "https://example.com/about.jpg",
      watchedOn: "2026-12-24",
      rewatch: true,
      liked: true,
      rating: 5,
    },
    {
      id: "unrated",
      entryId: "20000000-0000-4000-8000-000000000011",
      title: "Unrated Film",
      year: null,
      director: null,
      posterUrl: null,
      watchedOn: null,
      rewatch: false,
      liked: false,
      rating: null,
    },
    {
      id: "half",
      entryId: "20000000-0000-4000-8000-000000000012",
      title: "Half Stars",
      year: 2019,
      director: "Bong Joon-ho",
      posterUrl: null,
      watchedOn: "2025-11-08",
      rewatch: false,
      liked: false,
      rating: 4.5,
    },
  ],
  shows: [
    {
      id: "severance",
      title: "Severance",
      posterUrl: "https://example.com/severance.jpg",
      caption: "Season 2 · Ep 6 of 10",
      percent: 60,
    },
    {
      id: "no-progress",
      title: "No Episodes Yet",
      posterUrl: null,
      caption: null,
      percent: 0,
    },
  ],
};

function media(overrides: Partial<DashboardMedia> = {}): DashboardMedia {
  return {
    syncedAt: new Date(NOW.getTime() - 4 * 60_000).toISOString(),
    hardcover: true,
    music: null,
    books: null,
    watching: null,
    ...overrides,
  };
}

function queryClient() {
  return new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
}

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("RecentMedia", () => {
  it("renders nothing when there is no watch history and no connected source", async () => {
    const fetchMock = vi.fn(
      async () =>
        new Response(
          JSON.stringify({
            syncedAt: null,
            music: null,
            books: null,
            watching: null,
          }),
          { status: 200 }
        )
    );
    vi.stubGlobal("fetch", fetchMock);
    const { container } = render(
      <QueryClientProvider client={queryClient()}>
        <RecentMedia enabled />
      </QueryClientProvider>
    );
    await waitFor(() => {
      expect(fetchMock).toHaveBeenCalled();
    });
    await fetchMock.mock.results[0]?.value;
    await waitFor(() => {
      expect(container).toBeEmptyDOMElement();
    });
    expect(screen.queryByText(/Recent/)).not.toBeInTheDocument();
  });

  it("shows Movies and TV alone when that is the only half", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(
        async () =>
          new Response(
            JSON.stringify(
              media({ watching: { films: [], shows: [] }, syncedAt: null })
            ),
            { status: 200 }
          )
      )
    );
    render(
      <QueryClientProvider client={queryClient()}>
        <RecentMedia enabled />
      </QueryClientProvider>
    );
    expect(
      await screen.findByRole("heading", { name: "Recent watching" })
    ).toBeInTheDocument();
    expect(
      screen.getByRole("heading", { name: "Movies & TV" })
    ).toBeInTheDocument();
    expect(screen.queryByText("Spotify")).not.toBeInTheDocument();
    expect(screen.queryByText("Hardcover")).not.toBeInTheDocument();
    expect(screen.getByText("Nothing watched recently")).toBeInTheDocument();
    expect(screen.getByText("No shows in progress")).toBeInTheDocument();
  });

  describe("when the request fails", () => {
    const watching = media({ watching: { films: [], shows: [] } });
    let answer: DashboardMedia | null;
    const open = () => {
      vi.stubGlobal("fetch", async () =>
        answer ? Response.json(answer) : new Response("", { status: 503 })
      );
      const client = queryClient();
      render(
        <QueryClientProvider client={client}>
          <RecentMedia enabled />
        </QueryClientProvider>
      );
      return client;
    };
    const tryAgain = () => {
      answer = watching;
      fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    };

    it("says so when nothing was shown yet", async () => {
      answer = null;
      open();
      expect(await screen.findByRole("alert")).toHaveTextContent(
        "Couldn't load your recent media."
      );
      tryAgain();
      expect(await screen.findByText("Recent watching")).toBeInTheDocument();
      expect(screen.queryByRole("alert")).toBeNull();
    });

    it("keeps what was shown, and says that it may be old", async () => {
      answer = watching;
      const client = open();
      await screen.findByText("Recent watching");
      answer = null;
      await act(() => client.refetchQueries());
      expect(await screen.findByRole("alert")).toHaveTextContent(
        "Couldn't refresh your recent media, so it may be out of date."
      );
      expect(screen.getByText("Recent watching")).toBeInTheDocument();
      tryAgain();
      await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
      expect(screen.getByText("Recent watching")).toBeInTheDocument();
    });

    it("stays silent for someone without any", async () => {
      answer = media({});
      const client = open();
      await act(() => client.refetchQueries());
      answer = null;
      await act(() => client.refetchQueries());
      await waitFor(() =>
        expect(client.getQueryState(["dashboard", "media"])?.status).toBe(
          "error"
        )
      );
      await act(() => new Promise((resolve) => setTimeout(resolve, 10)));
      expect(screen.queryByRole("alert")).toBeNull();
    });
  });

  it("renders nothing while the dashboard is still loading", () => {
    const { container } = render(<RecentMedia enabled={false} />);
    expect(container).toBeEmptyDOMElement();
  });
});

describe("RecentMediaBox", () => {
  it("renders both halves when both sources are connected", () => {
    const { container } = render(
      <RecentMediaBox data={media({ music, books })} now={NOW} />
    );
    expect(
      screen.getByRole("heading", { name: "Recent media" })
    ).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Music" })).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Books" })).toBeInTheDocument();
    expect(screen.getByText("Spotify")).toBeInTheDocument();
    expect(screen.getByText("Hardcover")).toBeInTheDocument();
    expect(screen.getByText("Synced 4m ago")).toBeInTheDocument();
    expect(screen.getByText("18m ago")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Open Music" })).toHaveAttribute(
      "href",
      "/dashboard/music"
    );
    expect(screen.getByRole("link", { name: "Open Books" })).toHaveAttribute(
      "href",
      "/dashboard/books"
    );
    expect(container.querySelector("[data-layout='split']")).not.toBeNull();
    expect(
      container.querySelector(
        "[data-media-half='music'] [data-section-gap='16']"
      )
    ).not.toBeNull();
    expect(
      container.querySelector(
        "[data-media-half='books'] [data-section-gap='16']"
      )
    ).not.toBeNull();
    expect(container.querySelector("[data-media-half='music']")).not.toBeNull();
    expect(container.querySelector("[data-media-half='books']")).not.toBeNull();
    expect(container.querySelector("[data-split='columns']")).toBeNull();
  });

  it("gives Spotify the full width when Hardcover is not connected", () => {
    const { container } = render(
      <RecentMediaBox data={media({ music, books: null })} now={NOW} />
    );
    expect(
      screen.getByRole("heading", { name: "Recent music" })
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("heading", { name: "Books" })
    ).not.toBeInTheDocument();
    expect(screen.queryByText("Hardcover")).not.toBeInTheDocument();
    expect(container.querySelector("[data-layout='single']")).not.toBeNull();
    expect(container.querySelector("[data-split='columns']")).not.toBeNull();
    expect(container.querySelector("[data-section-gap='24']")).not.toBeNull();
    expect(container.querySelector("[data-media-half='books']")).toBeNull();
    expect(
      container.querySelector("[data-tops='regular']")?.className
    ).toContain("@min-[420px]/pane:grid-cols-2");
    expect(
      container.querySelector("[data-tops='regular']")?.className
    ).not.toContain("280px");
    expect(screen.getByText("Top artists · 4 weeks")).toBeInTheDocument();
    expect(screen.getByText("Top tracks · 4 weeks")).toBeInTheDocument();
  });

  it("gives Hardcover the full width when Spotify is not connected", () => {
    const { container } = render(
      <RecentMediaBox data={media({ music: null, books })} now={NOW} />
    );
    expect(
      screen.getByRole("heading", { name: "Recent reading" })
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("heading", { name: "Music" })
    ).not.toBeInTheDocument();
    expect(container.querySelector("[data-layout='single']")).not.toBeNull();
    expect(container.querySelector("[data-split='columns']")).not.toBeNull();
    expect(container.querySelector("[data-media-half='music']")).toBeNull();
  });

  it("shows a shelf kept without Hardcover without the Hardcover chip", () => {
    render(
      <RecentMediaBox
        data={media({ music: null, books, hardcover: false, syncedAt: null })}
        now={NOW}
      />
    );
    expect(
      screen.getByRole("heading", { name: "Recent reading" })
    ).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Books" })).toBeInTheDocument();
    expect(screen.queryByText("Hardcover")).not.toBeInTheDocument();
  });

  it("renders nothing when neither half is present", () => {
    const { container } = render(<RecentMediaBox data={media()} now={NOW} />);
    expect(container).toBeEmptyDOMElement();
  });

  it("shows a quiet line when a connected source has no rows yet", () => {
    render(
      <RecentMediaBox
        data={media({
          syncedAt: null,
          music: { recent: [], topArtists: [], topTracks: [] },
          books: { reading: [], finished: [] },
        })}
        now={NOW}
      />
    );
    expect(screen.getByText("Nothing played recently")).toBeInTheDocument();
    expect(
      screen.getByText("No books on your shelves yet")
    ).toBeInTheDocument();
    expect(screen.queryByText(/Synced/)).not.toBeInTheDocument();
  });

  it("formats page progress, percent only, and no progress", () => {
    render(<RecentMediaBox data={media({ music: null, books })} now={NOW} />);
    expect(screen.getByText("p. 196 / 304 (64%)")).toBeInTheDocument();
    expect(screen.getByText("64%")).toBeInTheDocument();
    expect(screen.getAllByRole("progressbar")).toHaveLength(2);
    expect(
      screen
        .getByText("No Progress")
        .closest(".flex")
        ?.querySelector("[role='progressbar']")
    ).toBeNull();
  });

  it("draws half-star ratings and skips unrated books", () => {
    render(<RecentMediaBox data={media({ music: null, books })} now={NOW} />);
    const four = screen.getByLabelText("4.5 out of 5 stars");
    expect(four.querySelectorAll("[data-star='full']")).toHaveLength(4);
    expect(four.querySelectorAll("[data-star='half']")).toHaveLength(1);
    const three = screen.getByLabelText("3.5 out of 5 stars");
    expect(three.querySelectorAll("[data-star='full']")).toHaveLength(3);
    expect(three.querySelectorAll("[data-star='half']")).toHaveLength(1);
    expect(three.querySelectorAll("[data-star='empty']")).toHaveLength(1);
    expect(
      screen
        .getByText("Unrated Book")
        .closest(".flex")
        ?.querySelector("[data-star]")
    ).toBeNull();
    expect(screen.getByText("Andy Weir · Nov 24")).toBeInTheDocument();
  });

  it("shows a month or a year when the finish is not known to the day", () => {
    render(
      <RecentMediaBox
        data={media({
          music: null,
          books: {
            reading: [],
            finished: [
              {
                id: "month",
                title: "Month Book",
                authors: "Ada Lovelace",
                coverUrl: null,
                finishedOn: "2026-11-01",
                finishPrecision: 2,
                rating: null,
              },
              {
                id: "year",
                title: "Year Book",
                authors: "Grace Hopper",
                coverUrl: null,
                finishedOn: "2025-01-01",
                finishPrecision: 3,
                rating: null,
              },
            ],
          },
        })}
        now={NOW}
      />
    );
    expect(screen.getByText("Ada Lovelace · Nov 2026")).toBeInTheDocument();
    expect(screen.getByText("Grace Hopper · 2025")).toBeInTheDocument();
    expect(screen.queryByText(/Nov 1/)).not.toBeInTheDocument();
    expect(screen.queryByText(/Jan 1/)).not.toBeInTheDocument();
  });

  it("renders movies and tv beside music and books", () => {
    const { container } = render(
      <RecentMediaBox data={media({ music, books, watching })} now={NOW} />
    );
    expect(
      screen.getByRole("heading", { name: "Recent media" })
    ).toBeInTheDocument();
    expect(
      screen.getByRole("heading", { name: "Movies & TV" })
    ).toBeInTheDocument();
    expect(screen.queryByText("TMDB")).not.toBeInTheDocument();
    expect(screen.getByText("Spotify")).toBeInTheDocument();
    expect(screen.getByText("Hardcover")).toBeInTheDocument();
    expect(
      screen.getByRole("link", { name: "Open Movies & TV" })
    ).toHaveAttribute("href", "/dashboard/movies");
    expect(
      screen.getByRole("link", { name: /The Left Hand of Darkness/ })
    ).toHaveAttribute(
      "href",
      "/dashboard/books?book=pages&detail=open&shelf=currently_reading"
    );
    expect(
      screen.getByRole("link", { name: /Project Hail Mary/ })
    ).toHaveAttribute(
      "href",
      "/dashboard/books?book=four&detail=open&shelf=read"
    );
    expect(screen.getByRole("link", { name: /About Time/ })).toHaveAttribute(
      "href",
      "/dashboard/movies?detail=open&entry=20000000-0000-4000-8000-000000000010&section=diary"
    );
    expect(screen.getByRole("link", { name: /Severance/ })).toHaveAttribute(
      "href",
      "/dashboard/movies?detail=open&entry=severance&section=tv-watching"
    );
    expect(container.querySelector("[data-layout='triple']")).not.toBeNull();
    expect(container.querySelector("[data-tops='dense']")?.className).toContain(
      "@min-[280px]/pane:grid-cols-2"
    );
    expect(container.querySelector("[data-tops='dense']")?.className).toContain(
      "gap-2.5"
    );
    expect(screen.getByText("Top artists · 4w")).toBeInTheDocument();
    expect(screen.getByText("Top tracks · 4w")).toBeInTheDocument();
    expect(screen.queryByText("Top artists · 4 weeks")).not.toBeInTheDocument();
    expect(
      container.querySelector(
        "[data-media-half='music'] [data-split='columns']"
      )
    ).toBeNull();
    const pane = container.querySelector("[data-media-half='watching']");
    expect(pane).not.toBeNull();
    const movies = within(pane as HTMLElement);
    expect(movies.getByText("2013 · Richard Curtis")).toBeInTheDocument();
    expect(movies.getByText("Dec 24")).toBeInTheDocument();
    expect(movies.getByLabelText("Rewatch")).toBeInTheDocument();
    expect(movies.getByLabelText("Liked")).toBeInTheDocument();
    expect(movies.getByLabelText("5.0 out of 5 stars")).toBeInTheDocument();
    expect(movies.getByText("Season 2 · Ep 6 of 10")).toBeInTheDocument();
    expect(
      movies.getByRole("progressbar", { name: "Severance progress" })
    ).toHaveAttribute("aria-valuenow", "60");
    const half = movies.getByLabelText("4.5 out of 5 stars");
    expect(half.querySelectorAll("[data-star='full']")).toHaveLength(4);
    expect(half.querySelectorAll("[data-star='half']")).toHaveLength(1);
    expect(movies.getByText("Nov 8, 2025")).toBeInTheDocument();
    expect(
      movies
        .getByText("Unrated Film")
        .closest(".flex")
        ?.querySelector("[data-star]")
    ).toBeNull();
    expect(
      movies
        .getByText("No Episodes Yet")
        .closest(".flex")
        ?.querySelector("[role='progressbar']")
    ).toBeNull();
  });

  it("keeps the card unchanged when there are no watch entries", () => {
    const { container } = render(
      <RecentMediaBox data={media({ music, books })} now={NOW} />
    );
    expect(
      screen.getByRole("heading", { name: "Recent media" })
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("heading", { name: "Movies & TV" })
    ).not.toBeInTheDocument();
    expect(container.querySelector("[data-layout='split']")).not.toBeNull();
    expect(container.querySelector("[data-media-half='watching']")).toBeNull();
  });

  it("gives an empty movies section a quiet line", () => {
    const { container } = render(
      <RecentMediaBox
        data={media({
          syncedAt: null,
          watching: { films: [], shows: [] },
        })}
        now={NOW}
      />
    );
    expect(
      screen.getByRole("heading", { name: "Recent watching" })
    ).toBeInTheDocument();
    expect(container.querySelector("[data-layout='single']")).not.toBeNull();
    expect(screen.getByText("Nothing watched recently")).toBeInTheDocument();
    expect(screen.getByText("No shows in progress")).toBeInTheDocument();
    expect(screen.queryByText(/Synced/)).not.toBeInTheDocument();
  });

  it("shows an artist genre only when one is stored", () => {
    render(<RecentMediaBox data={media({ music, books: null })} now={NOW} />);
    const kerala = screen.getByRole("link", { name: /Kerala Bonobo 18m ago/ });
    expect(kerala).toHaveAttribute(
      "href",
      "https://open.spotify.com/track/kerala"
    );
    expect(kerala).toHaveAttribute("target", "_blank");
    expect(kerala).toHaveAttribute("rel", "noreferrer");
    expect(
      screen.getByRole("link", { name: /Artist With Genre Downtempo/ })
    ).toHaveAttribute("href", "https://open.spotify.com/artist/with-genre");
    expect(
      screen.getByRole("link", { name: /White Gloves Khruangbin/ })
    ).toHaveAttribute("href", "https://open.spotify.com/track/gloves");
    expect(screen.getByText("Artist Without Genre").closest("a")).toBeNull();
    expect(screen.getByText("Downtempo")).toBeInTheDocument();
    expect(
      screen.getByText("Artist Without Genre").parentElement?.childElementCount
    ).toBe(1);
    expect(
      screen.getByText("Artist With Genre").parentElement?.childElementCount
    ).toBe(2);
  });
});
