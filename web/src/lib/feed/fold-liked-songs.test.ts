import { describe, expect, it } from "vitest";
import { foldLikedSongs } from "./fold-liked-songs";
import type { FeedPlaylistUpdate, FeedUpdateView } from "./media-updates";

type Row = FeedUpdateView & FeedPlaylistUpdate;

// Local wall-clock instants, so the tests pass in any time zone.
const at = (hour: number, minute = 0, day = 20) =>
  new Date(2026, 11, day, hour, minute).toISOString();
const LATER = 2_000_000_000_000;

/** `songs`: song id to when it was liked or added. */
function row(
  id: string,
  playlistId: string,
  songs: Record<string, string>,
  extra: Partial<Row> = {}
): Row {
  const list = Object.entries(songs)
    .map(([songId, addedAt]) => ({
      id: songId,
      name: songId,
      url: `https://open.spotify.com/track/${songId}`,
      image: null,
      album: null,
      artists: [],
      addedAt,
      expiresAt: LATER,
    }))
    .sort((a, b) => (a.addedAt < b.addedAt ? 1 : -1));
  return {
    type: "playlist",
    event: "added",
    id,
    day: "2026-12-20",
    sortAt: list[0].addedAt,
    playlist: {
      id: playlistId,
      name: playlistId,
      url: `https://open.spotify.com/playlist/${playlistId}`,
      image: null,
    },
    songCount: list.length,
    songs: list,
    expiresAt: LATER,
    userId: "sam",
    authorName: "Sam",
    authorUsername: "sam",
    authorAvatarUrl: null,
    likesCount: 0,
    commentsCount: 0,
    didUserLike: false,
    ...extra,
  };
}

const liked = (songs: Record<string, string>, extra?: Partial<Row>) =>
  row("liked", "liked-songs", songs, extra);
const added = (songs: Record<string, string>, extra?: Partial<Row>) =>
  row("added", "road", songs, extra);

/** "added+liked: a b" for a row that says both. */
const summary = (updates: readonly FeedUpdateView[]) =>
  updates.map((update) => {
    const it = update as Row;
    const songs = it.songs.map((song) => song.id).sort();
    return `${it.id}${it.likedUntil ? "+liked" : ""}: ${songs.join(" ")}`;
  });

describe("foldLikedSongs", () => {
  it("makes one row of a song liked and added, whichever came first", () => {
    const [both, ...rest] = foldLikedSongs([
      liked({ a: at(9) }),
      added({ a: at(15) }),
    ]) as Row[];
    expect(rest).toEqual([]);
    expect(both).toMatchObject({
      id: "added",
      songCount: 1,
      sortAt: at(15),
      likedUntil: LATER,
      playlist: { name: "road" },
    });
    // Liked after: the row takes the later time.
    const [after] = foldLikedSongs([added({ a: at(9) }), liked({ a: at(15) })]);
    expect(after).toMatchObject({ id: "added", sortAt: at(15) });
  });

  it("does it for several songs, with other rows between them", () => {
    const other = row("other", "gym", { z: at(12) });
    expect(
      summary(
        foldLikedSongs([
          added({ a: at(15), b: at(14) }),
          other,
          liked({ a: at(9), b: at(8) }),
        ])
      )
    ).toEqual(["added+liked: a b", "other: z"]);
  });

  it("keeps the other liked songs in their own row", () => {
    const [both, rest] = foldLikedSongs([
      added({ a: at(15) }),
      liked({ a: at(14), b: at(9), c: at(8) }),
    ]) as Row[];
    expect(summary([both, rest])).toEqual(["added+liked: a", "liked: b c"]);
    // Placed by its newest song that is left.
    expect(rest).toMatchObject({ songCount: 2, sortAt: at(9) });
  });

  it("changes nothing when a song on the playlist row was not liked", () => {
    const updates = [added({ a: at(15), b: at(14) }), liked({ a: at(14) })];
    expect(foldLikedSongs(updates)).toEqual(updates);
  });

  it("tells a like once when the song went to two playlists", () => {
    expect(
      summary(
        foldLikedSongs([
          row("late", "gym", { a: at(20) }),
          row("soon", "road", { a: at(10) }),
          liked({ a: at(9) }),
        ])
      )
    ).toEqual(["late: a", "soon+liked: a"]);
  });

  it("combines each song with its own playlist", () => {
    expect(
      summary(
        foldLikedSongs([
          row("one", "gym", { a: at(10) }),
          row("two", "road", { b: at(11) }),
          liked({ a: at(9), b: at(9) }),
        ])
      )
    ).toEqual(["one+liked: a", "two+liked: b"]);
  });

  it("goes by the viewer's day, not by the hours between", () => {
    const sameDay = [liked({ a: at(0, 5) }), added({ a: at(23, 55) })];
    expect(foldLikedSongs(sameDay)).toHaveLength(1);
    const overMidnight = [
      liked({ a: at(23, 55, 19) }),
      added({ a: at(0, 5, 20) }),
    ];
    expect(foldLikedSongs(overMidnight)).toEqual(overMidnight);
  });

  it("finds likes in either of two Liked Songs rows of one day", () => {
    // The server cuts days at UTC midnight, so one local day can have two.
    expect(
      summary(
        foldLikedSongs([
          row("evening", "liked-songs", { b: at(20) }),
          added({ a: at(21), b: at(21) }),
          row("morning", "liked-songs", { a: at(9), c: at(9) }),
        ])
      )
    ).toEqual(["added+liked: a b", "morning: c"]);
  });

  it("never combines two people's rows", () => {
    const updates = [
      liked({ a: at(9) }),
      added({ a: at(10) }, { userId: "maya" }),
    ];
    expect(foldLikedSongs(updates)).toEqual(updates);
  });

  it("loses no like or comment", () => {
    const onPlaylist = foldLikedSongs([
      added({ a: at(15) }, { likesCount: 2, commentsCount: 1 }),
      liked({ a: at(9) }),
    ]);
    expect(onPlaylist).toHaveLength(1);
    expect(onPlaylist[0]).toMatchObject({ likesCount: 2, commentsCount: 1 });
    for (const reaction of [
      { likesCount: 1 },
      { commentsCount: 1 },
      { didUserLike: true, likesCount: 1 },
    ]) {
      const updates = [added({ a: at(15) }), liked({ a: at(9) }, reaction)];
      expect(foldLikedSongs(updates)).toEqual(updates);
    }
  });

  it("leaves a row whole when the page asks for it", () => {
    const updates = [added({ a: at(15) }), liked({ a: at(9) })];
    expect(foldLikedSongs(updates, (id) => id === "liked")).toEqual(updates);
  });

  it("leaves a row alone when not all of its songs were sent", () => {
    const long = [added({ a: at(15) }, { songCount: 60 }), liked({ a: at(9) })];
    expect(foldLikedSongs(long)).toEqual(long);
  });

  it("says liked only for as long as the like may be shown", () => {
    const like = liked({ a: at(9) }, { expiresAt: LATER - 500 });
    like.songs[0].expiresAt = LATER - 1_000;
    expect(foldLikedSongs([added({ a: at(15) }), like])[0]).toMatchObject({
      likedUntil: LATER - 1_000,
      expiresAt: LATER,
    });
  });
});
