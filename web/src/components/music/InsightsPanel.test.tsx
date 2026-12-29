import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen, within } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, expect, it, vi } from "vitest";
import type { MusicInsights } from "@/integrations/spotify/insights";
import { InsightsPanel } from "./InsightsPanel";

vi.mock("@tanstack/react-router", () => ({
  Link: ({
    children,
    to,
    params,
  }: {
    children: ReactNode;
    to: string;
    params: { id: string };
  }) => <a href={to.replace("$id", params.id)}>{children}</a>,
}));

afterEach(() => vi.unstubAllGlobals());

const day = 86_400_000;
const daysAgo = (days: number) =>
  new Date(Date.now() - days * day).toISOString();
const soon = () => Date.now() + 60_000;

const song = (name: string, playlistCount: number, expiresAt = soon()) => ({
  id: name,
  name,
  url: `https://open.spotify.com/track/${name}`,
  image: null,
  album: { name: "Record", url: "https://open.spotify.com/album/record" },
  artists: [
    { id: "band", name: "Band", url: "https://open.spotify.com/artist/band" },
  ],
  playlistCount,
  playlists: ["Gym", "Road", "Run", "Slow"].map((id) => ({ id, name: id })),
  expiresAt,
});
const playlist = (name: string, listed: boolean) => ({
  id: name,
  name,
  image: null,
  url: `https://open.spotify.com/playlist/${name}`,
  owner: { name: "Maya", url: "https://open.spotify.com/user/maya" },
  listed,
  plays: 12,
  songs: 1,
  lastPlayedAt: daysAgo(0),
  expiresAt: soon(),
});

async function show(
  most: Partial<MusicInsights["mostPlaylists"]> = {},
  others: Partial<MusicInsights["othersPlaylists"]> = {}
) {
  const answer: MusicInsights = {
    days: 30,
    mostPlaylists: {
      ownPlaylists: 4,
      countedPlaylists: 4,
      songs: [],
      ...most,
    },
    othersPlaylists: {
      since: daysAgo(3),
      spotifyPlays: 0,
      unknownPlays: 0,
      playlists: [],
      ...others,
    },
  };
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => Response.json(answer))
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <InsightsPanel userId="listener" />
    </QueryClientProvider>
  );
  await screen.findByText("Songs in the most playlists");
}

it("shows each song's playlists and links them to Kamille", async () => {
  await show({ songs: [song("Everywhere", 6), song("Gone", 3, 0)] });
  expect(
    screen.getByText("Counted across the 4 playlists you made.")
  ).toBeInTheDocument();
  const [row, ...rest] = screen.getAllByRole("listitem");
  // An expired row is never shown.
  expect(rest).toEqual([]);
  expect(row).toHaveTextContent("6 playlists: Gym, Road, Run and 3 more");
  expect(within(row).getByRole("link", { name: "Road" })).toHaveAttribute(
    "href",
    "/dashboard/music/playlists/Road"
  );
  expect(within(row).getByRole("link", { name: "Everywhere" })).toHaveAttribute(
    "href",
    "https://open.spotify.com/track/Everywhere"
  );
});

it("says when some playlists are still being read", async () => {
  await show({ countedPlaylists: 3 });
  expect(
    screen.getByText(/Counted in 3 of the 4 playlists you made so far/)
  ).toBeInTheDocument();
});

it("opens a playlist in Kamille only when it is in the library", async () => {
  await show(
    {},
    {
      spotifyPlays: 5,
      unknownPlays: 1,
      playlists: [playlist("Saved", true), playlist("Passing", false)],
    }
  );
  expect(screen.getByRole("link", { name: "Saved" })).toHaveAttribute(
    "href",
    "/dashboard/music/playlists/Saved"
  );
  expect(screen.getByRole("link", { name: "Passing" })).toHaveAttribute(
    "href",
    "https://open.spotify.com/playlist/Passing"
  );
  expect(screen.getAllByRole("listitem")[0]).toHaveTextContent(
    /12 plays of 1 song, last on/
  );
  expect(
    screen.getByText(
      "Not listed: 5 plays from Spotify’s own, and 1 play from playlists Spotify gives no details for."
    )
  ).toBeInTheDocument();
});

it("says it is still filling up until it holds the whole window", async () => {
  await show();
  expect(
    screen.getByText(/^Counting since .+ It fills up as you listen\.$/)
  ).toBeInTheDocument();
  expect(
    screen.getByText(/No plays from other people’s playlists yet/)
  ).toBeInTheDocument();
});

it("names the whole window once it is full", async () => {
  await show({}, { since: daysAgo(29.5) });
  expect(screen.getByText("From the last 30 days.")).toBeInTheDocument();
});
