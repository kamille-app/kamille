import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { type ReactNode, useState } from "react";
import { afterEach, expect, it, vi } from "vitest";
import { Route } from "@/routes/dashboard/music";
import { Route as LegacyRoute } from "@/routes/dashboard/spotify";

vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  useLoaderData: () => ({ user: { id: "listener" } }),
  useSearch: () => {
    const [search, setSearch] = useState<Record<string, string>>(
      router.initial
    );
    router.setSearch = setSearch;
    return search;
  },
  useNavigate:
    () =>
    ({ search }: { search: Record<string, string> }) => {
      router.navigated(search);
      router.setSearch(search);
    },
  Link: ({
    children,
    to,
    params,
    hash,
  }: {
    children: ReactNode;
    to: string;
    params?: Record<string, string>;
    hash?: string;
  }) => (
    <a
      href={
        to.replace(/\$(\w+)/g, (_, key: string) => params?.[key] ?? "") +
        (hash ? `#${hash}` : "")
      }
    >
      {children}
    </a>
  ),
}));

const router = vi.hoisted(() => ({
  initial: {} as Record<string, string>,
  setSearch: (_search: Record<string, string>) => {},
  navigated: (_search: Record<string, string>) => {},
}));

afterEach(() => {
  vi.unstubAllGlobals();
  router.initial = {};
  router.navigated = () => {};
});

async function renderMusic() {
  const Page = Route.options.component!;
  await act(async () => {
    render(
      <QueryClientProvider
        client={
          new QueryClient({ defaultOptions: { queries: { retry: false } } })
        }
      >
        <Page />
      </QueryClientProvider>
    );
  });
}

it("redirects old Spotify bookmarks to Music without adding a history entry", () => {
  expect(LegacyRoute.options.beforeLoad).toThrow(
    expect.objectContaining({
      options: expect.objectContaining({
        to: "/dashboard/music",
        replace: true,
      }),
    })
  );
});

it("links to Integrations when Spotify is disconnected or needs reconnecting", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => Response.json(null))
  );
  await renderMusic();
  // The first test also waits for the page's own code to load.
  expect(
    await screen.findByText(
      /Connect or reconnect Spotify/,
      {},
      { timeout: 5000 }
    )
  ).toBeInTheDocument();
  expect(screen.getByRole("heading", { name: "Music" })).toBeInTheDocument();
  expect(screen.getByRole("link", { name: "Integrations" })).toHaveAttribute(
    "href",
    "/dashboard/integrations"
  );
  expect(screen.queryByRole("tab")).not.toBeInTheDocument();
});

it("shows a load error rather than a connection prompt if the request fails", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => new Response(null, { status: 500 }))
  );
  await renderMusic();
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Could not load Spotify data"
  );
});

it("shows the configured window, Spotify links, time ranges and playlist counts without expired listens", async () => {
  const expiresAt = Date.now() + 60_000;
  const item = {
    id: "track",
    name: "Song",
    url: "https://open.spotify.com/track/track",
    expiresAt,
    album: {
      id: "album",
      name: "Record",
      url: "https://open.spotify.com/album/album",
      image: "https://i.scdn.co/image/art",
    },
    artists: [
      {
        id: "artist",
        name: "Band",
        url: "https://open.spotify.com/artist/artist",
      },
    ],
  };
  vi.stubGlobal(
    "fetch",
    vi.fn(async () =>
      Response.json({
        days: 12,
        plays: [
          { ...item, playedAt: new Date().toISOString() },
          {
            ...item,
            name: "Expired",
            expiresAt: 0,
            playedAt: new Date(0).toISOString(),
          },
        ],
        lists: [
          {
            ...item,
            list: "track",
            range: "medium_term",
            name: "Six month favorite",
          },
          {
            ...item.artists[0],
            expiresAt,
            list: "artist",
            range: "medium_term",
          },
          {
            id: "playlist",
            name: "Mix",
            url: "https://open.spotify.com/playlist/playlist",
            count: 3,
            expiresAt,
            list: "playlist",
            range: "all",
          },
        ],
      })
    )
  );
  await renderMusic();
  expect(await screen.findByText(/last 12 days/)).toBeTruthy();
  expect(screen.queryByText("Expired")).toBeNull();
  for (const link of [item, item.album, item.artists[0]]) {
    expect(
      screen.getByRole("link", { name: link.name }).getAttribute("href")
    ).toBe(link.url);
  }
  expect(screen.getByAltText("Spotify")).toBeTruthy();
  const tab = (name: string) =>
    fireEvent.mouseDown(screen.getByRole("tab", { name }), { button: 0 });
  tab("Top items");
  tab("6 months");
  await waitFor(() =>
    expect(screen.getByText("Six month favorite")).toBeTruthy()
  );
  tab("Playlists");
  expect(screen.getByText("3 tracks")).toBeTruthy();
  expect(screen.getByRole("link", { name: /^Mix/ }).getAttribute("href")).toBe(
    "/dashboard/music/playlists/playlist"
  );
  expect(
    screen
      .getByRole("link", { name: "View Mix on Spotify" })
      .getAttribute("href")
  ).toBe("https://open.spotify.com/playlist/playlist");
  // The Feed switch lives in Social settings; the tab only points there.
  expect(screen.queryByRole("switch")).toBeNull();
  expect(
    screen.getByRole("link", { name: "Feed sharing is in Social settings" })
  ).toHaveAttribute("href", "/dashboard/settings/social#music-sharing");
});

it("has no Feed switch or Feed link above the tabs", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => Response.json({ days: 30, plays: [], lists: [] }))
  );
  await renderMusic();
  expect(await screen.findByText(/last 30 days/)).toBeTruthy();
  expect(screen.queryByRole("switch")).toBeNull();
  expect(screen.queryByText(/public playlists in the Feed/)).toBeNull();
  // Recent is the open tab: the pointer shows only on Playlists.
  expect(
    screen.queryByRole("link", { name: "Feed sharing is in Social settings" })
  ).toBeNull();
});

it("keeps the playlist search in the address and starts from it", async () => {
  const expiresAt = Date.now() + 60_000;
  const list = (id: string, name: string) => ({
    id,
    name,
    url: `https://open.spotify.com/playlist/${id}`,
    count: 1,
    expiresAt,
    list: "playlist",
    range: "all",
  });
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: string) =>
      input.includes("playlist-search")
        ? Response.json({ matches: [] })
        : Response.json({
            days: 30,
            plays: [],
            lists: [list("kites", "Kites at dusk"), list("road", "Road trip")],
          })
    )
  );
  router.initial = { tab: "playlists", q: "kites" };
  const navigate = vi.fn();
  router.navigated = navigate;
  await renderMusic();
  const box = await screen.findByRole("searchbox", {
    name: "Search playlists by name, song, artist or album",
  });
  expect(box).toHaveValue("kites");
  expect(screen.getByText("Kites at dusk")).toBeInTheDocument();
  expect(screen.queryByText("Road trip")).toBeNull();
  fireEvent.change(box, { target: { value: "road" } });
  expect(navigate).toHaveBeenLastCalledWith({ tab: "playlists", q: "road" });
  fireEvent.change(box, { target: { value: "" } });
  expect(navigate).toHaveBeenLastCalledWith({ tab: "playlists" });
});

it("shows the Insights tab only while insights are on", async () => {
  const answer = { days: 30, plays: [], lists: [], insights: false };
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => Response.json(answer))
  );
  router.initial = { tab: "insights" };
  await renderMusic();
  // Off: an old link falls back to Recent.
  expect(await screen.findByRole("tab", { name: "Recent" })).toHaveAttribute(
    "data-state",
    "active"
  );
  expect(screen.queryByRole("tab", { name: "Insights" })).toBeNull();
});

it("opens Insights from the address", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: string) =>
      input.endsWith("/insights")
        ? Response.json({
            days: 30,
            mostPlaylists: { ownPlaylists: 0, countedPlaylists: 0, songs: [] },
            othersPlaylists: {
              since: null,
              spotifyPlays: 0,
              unknownPlays: 0,
              playlists: [],
            },
          })
        : Response.json({ days: 30, plays: [], lists: [], insights: true })
    )
  );
  router.initial = { tab: "insights" };
  await renderMusic();
  expect(
    await screen.findByText("Songs in the most playlists")
  ).toBeInTheDocument();
});
