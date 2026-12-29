import { act, cleanup, render, screen, within } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { FeedUpdateView } from "@/lib/feed/media-updates";
import { MediaUpdateRow, updateVerb } from "./MediaUpdateRow";

vi.mock("@tanstack/react-router", () => ({
  Link: ({ children, to }: { children: ReactNode; to: string }) => (
    <a href={to}>{children}</a>
  ),
}));

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

const reactions = {
  canInteract: true,
  likePending: false,
  commentsOpen: false,
  onLike: () => {},
  onToggleComments: () => {},
};

const link = (kind: string, id: string, name: string) => ({
  id,
  name,
  url: `https://open.spotify.com/${kind}/${id}`,
});

const later = Date.now() + 86_400_000;
const song = (n: number, expiresAt = later) => ({
  ...link("track", `t${n}`, `Song ${n}`),
  image: `https://i.scdn.co/image/c${n}`,
  album: link("album", `a${n}`, `Album ${n}`),
  artists: [link("artist", "ar1", "First"), link("artist", "ar2", "Second")],
  addedAt: new Date(Date.now() - n * 60_000).toISOString(),
  expiresAt,
});

const update: FeedUpdateView = {
  type: "playlist",
  event: "added",
  id: "spotify-playlist:0b7c2f4e-9d1a-4c3b-8e5f-1a2b3c4d5e6f",
  day: "2026-12-14",
  sortAt: new Date().toISOString(),
  playlist: { ...link("playlist", "p1", "Road Trip"), image: null },
  songCount: 6,
  songs: [1, 2, 3, 4, 5, 6].map((n) => song(n)),
  expiresAt: later,
  userId: "friend",
  authorName: "Sam",
  authorUsername: "sam",
  authorAvatarUrl: null,
  likesCount: 2,
  commentsCount: 1,
  didUserLike: false,
};

describe("playlist updates", () => {
  it("says who added how many songs to which playlist", () => {
    expect(updateVerb(update)).toBe("Added 6 songs to Road Trip");
    expect(updateVerb({ ...update, songCount: 1, songs: [song(1)] })).toBe(
      "Added a song to Road Trip"
    );
  });

  it("lists a few songs with Spotify's links and art, then how many more", () => {
    render(<MediaUpdateRow {...reactions} isOwn={false} update={update} />);
    const row = screen.getByTestId("feed-update");
    expect(row).toHaveAttribute("data-update", "playlist-added");
    expect(row).toHaveAccessibleName("Sam: Added 6 songs to Road Trip");
    expect(screen.getByRole("link", { name: "Road Trip" })).toHaveAttribute(
      "href",
      "https://open.spotify.com/playlist/p1"
    );
    expect(screen.getByRole("link", { name: "Song 1" })).toHaveAttribute(
      "href",
      "https://open.spotify.com/track/t1"
    );
    expect(screen.getAllByRole("link", { name: "Second" })[0]).toHaveAttribute(
      "href",
      "https://open.spotify.com/artist/ar2"
    );
    expect(screen.queryByText("Song 5")).toBeNull();
    expect(screen.getByText("and 2 more")).toBeInTheDocument();
    // Spotify's brand, linking back, with the words "Open Spotify".
    const open = screen.getByRole("link", { name: /Open Spotify/ });
    expect(open).toHaveAttribute(
      "href",
      "https://open.spotify.com/playlist/p1"
    );
    expect(within(open).getByAltText("Spotify")).toHaveAttribute(
      "src",
      "/assets/spotify.svg"
    );
    // Cover art stays square and uncropped, with nothing laid over it.
    const art = row.querySelector('img[src="https://i.scdn.co/image/c1"]')!;
    expect(art.className).toContain("object-contain");
    expect(art.className).not.toContain("object-cover");
    expect(art.parentElement?.childElementCount).toBe(1);
    expect(screen.getByText("Music")).toBeInTheDocument();
  });

  it("says so when the songs were liked too, with the playlist still linked", () => {
    const one = {
      ...update,
      songCount: 1,
      songs: [song(1)],
      likedUntil: later,
    };
    expect(updateVerb(one)).toBe("Liked a song and added it to Road Trip");
    expect(updateVerb({ ...update, likedUntil: later })).toBe(
      "Liked 6 songs and added them to Road Trip"
    );
    render(<MediaUpdateRow {...reactions} isOwn={false} update={one} />);
    const row = screen.getByTestId("feed-update");
    expect(row).toHaveAccessibleName(
      "Sam: Liked a song and added it to Road Trip"
    );
    expect(row).toHaveTextContent("Liked a song and added it to Road Trip");
    expect(screen.getByRole("link", { name: "Road Trip" })).toHaveAttribute(
      "href",
      "https://open.spotify.com/playlist/p1"
    );
  });

  it("stops saying they were liked when that part of the cache expires", () => {
    vi.useFakeTimers();
    render(
      <MediaUpdateRow
        {...reactions}
        isOwn
        update={{
          ...update,
          songCount: 1,
          songs: [song(1)],
          likedUntil: Date.now() + 1_000,
        }}
      />
    );
    expect(screen.getByText(/Liked a song and added it to/)).toBeVisible();
    act(() => vi.advanceTimersByTime(1_100));
    expect(screen.queryByText(/Liked/)).toBeNull();
    expect(screen.getByText(/Added a song to/)).toBeVisible();
  });

  it("drops songs when their cache expires and the row when none are left", () => {
    vi.useFakeTimers();
    const soon = Date.now() + 1_000;
    render(
      <MediaUpdateRow
        {...reactions}
        isOwn
        update={{
          ...update,
          songCount: 2,
          songs: [song(1, soon), song(2, soon + 1_000)],
        }}
      />
    );
    expect(screen.getByText("Song 1")).toBeInTheDocument();
    act(() => vi.advanceTimersByTime(1_100));
    expect(screen.queryByText("Song 1")).toBeNull();
    expect(screen.getByText("Song 2")).toBeInTheDocument();
    act(() => vi.advanceTimersByTime(1_000));
    expect(screen.queryByTestId("feed-update")).toBeNull();
  });
});
