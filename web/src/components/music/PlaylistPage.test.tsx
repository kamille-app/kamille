import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, expect, it, vi } from "vitest";
import type { PlaylistPage } from "@/integrations/spotify/playlist-tracks";
import { LIKED_SONGS_ID } from "@/integrations/spotify/liked-songs";
import { Route } from "@/routes/dashboard/music/playlists/$id";

vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  useLoaderData: () => ({ user: { id: "listener" } }),
  // The phone back link; these tests render the page without a router.
  Link: ({
    children,
    to,
    search,
  }: {
    children: ReactNode;
    to: string;
    search: Record<string, string>;
  }) => <a href={`${to}?${new URLSearchParams(search)}`}>{children}</a>,
}));

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

const image = "https://mosaic.scdn.co/640/winter";

async function open(playlist: Partial<PlaylistPage["playlist"]> = {}) {
  const page: PlaylistPage = {
    playlist: {
      id: "winter",
      name: "Winter miles",
      url: "https://open.spotify.com/playlist/winter",
      image,
      description: null,
      count: 0,
      expiresAt: Date.now() + 60_000,
      ...playlist,
    },
    state: "ok",
    refreshing: false,
    stored: 0,
    total: 0,
    offset: 0,
    next: null,
    tracks: [],
    needsLibraryAccess: false,
  };
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => Response.json(page))
  );
  vi.spyOn(Route, "useParams").mockReturnValue({ id: page.playlist.id });
  const Page = Route.options.component!;
  await act(async () => {
    render(
      <QueryClientProvider client={new QueryClient()}>
        <Page />
      </QueryClientProvider>
    );
  });
  // The first test also waits for the page's own code to load.
  return screen.findByRole(
    "link",
    { name: /^Open .+ on Spotify$/ },
    { timeout: 5000 }
  );
}

it("shows the cover, linked to Spotify, and the description", async () => {
  const cover = await open({ description: "Rock & roll <3" });
  expect(cover).toHaveAttribute(
    "href",
    "https://open.spotify.com/playlist/winter"
  );
  expect(cover.querySelector("img")).toHaveAttribute("src", image);
  expect(screen.getByText("Rock & roll <3")).toBeInTheDocument();
  expect(screen.getByText("0 tracks")).toBeInTheDocument();
});

it("leads back to the Playlists tab", async () => {
  await open();
  expect(screen.getByRole("link", { name: "Playlists" })).toHaveAttribute(
    "href",
    "/dashboard/music?tab=playlists"
  );
});

it("crops a cover that is not square, as Spotify does", async () => {
  const cover = await open();
  expect(cover.querySelector("img")).toHaveClass("object-cover");
});

it("shows only the count without a description", async () => {
  await open();
  expect(screen.getByText("0 tracks").tagName).toBe("P");
});

it("shows a tile when there is no cover, or it no longer loads", async () => {
  const cover = await open();
  fireEvent.error(cover.querySelector("img")!);
  expect(cover.querySelector("img")).toBeNull();
  expect(
    cover.querySelector("[data-slot=cover-placeholder]")
  ).toBeInTheDocument();
});

it("draws its own heart for Liked Songs", async () => {
  const cover = await open({
    id: LIKED_SONGS_ID,
    name: "Liked Songs",
    image: null,
  });
  expect(
    cover.querySelector("[data-slot=liked-songs-cover]")
  ).toBeInTheDocument();
});
