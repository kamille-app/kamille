import { isLikedSongsId } from "@/integrations/spotify/liked-songs";
import { localDayKey } from "@/lib/feed/group-by-day";
import type {
  FeedPlaylistUpdate,
  FeedUpdateView,
} from "@/lib/feed/media-updates";

type PlaylistView = FeedUpdateView & FeedPlaylistUpdate;
type Song = FeedPlaylistUpdate["songs"][number];

/** A liked song not yet told by a playlist row, and the row it is on. */
type Like = { row: PlaylistView; song: Song };

const instant = (value: string) => new Date(value).getTime();

function hasReactions(update: FeedUpdateView): boolean {
  return (
    update.likesCount > 0 || update.commentsCount > 0 || update.didUserLike
  );
}

/** The page knows every song of the row, and none is on it twice. */
function isComplete(update: PlaylistView): boolean {
  return (
    update.songCount > 0 &&
    new Set(update.songs.map((song) => song.id)).size === update.songCount
  );
}

function newestLike(likes: readonly Like[]): number {
  return Math.max(...likes.map((like) => instant(like.song.addedAt)));
}

/**
 * Tells a song that was liked and added to a playlist once: "Liked a song
 * and added it to Road Trip", not a row for each.
 *
 * Within one person's day on the page, a playlist row whose every song was
 * also liked says both. The Liked Songs row keeps its other songs, and goes
 * when none are left. A like is told by one playlist row only: the one it is
 * closest to in time.
 *
 * Likes and comments stay with the row they were left on. The playlist row
 * keeps its key, so what is on it stays and new ones go there. A Liked Songs
 * row that has any is left whole.
 *
 * It works from the rows the viewer was sent, so it cannot tell them of a like
 * or a playlist that they may not see.
 */
export function foldLikedSongs(
  updates: readonly FeedUpdateView[],
  /** Rows to leave whole, such as one whose comments are open. */
  keepWhole: (updateId: string) => boolean = () => false
): FeedUpdateView[] {
  const likesByDay = new Map<string, Map<string, Like>>();
  const playlists: PlaylistView[] = [];
  const dayOf = (update: PlaylistView) =>
    `${localDayKey(new Date(update.sortAt))}:${update.userId}`;

  for (const update of updates) {
    if (update.type !== "playlist" || !isComplete(update)) {
      continue;
    }
    if (!isLikedSongsId(update.playlist.id)) {
      playlists.push(update);
    } else if (!hasReactions(update) && !keepWhole(update.id)) {
      const likes = likesByDay.get(dayOf(update)) ?? new Map<string, Like>();
      likesByDay.set(dayOf(update), likes);
      for (const song of update.songs) {
        likes.set(song.id, { row: update, song });
      }
    }
  }

  const matches = playlists
    .flatMap((update) => {
      const pool = likesByDay.get(dayOf(update));
      const likes = update.songs.flatMap((song) => pool?.get(song.id) ?? []);
      return pool && likes.length === update.songs.length
        ? [{ update, pool, likes }]
        : [];
    })
    .map((match) => ({
      ...match,
      gap: Math.abs(instant(match.update.sortAt) - newestLike(match.likes)),
    }))
    .sort((a, b) => a.gap - b.gap);

  const replaced = new Map<string, PlaylistView>();
  const told = new Map<string, Set<string>>();
  for (const { update, pool, likes } of matches) {
    // Another playlist row has told one of these likes already.
    if (likes.some((like) => !pool.has(like.song.id))) {
      continue;
    }
    for (const { row, song } of likes) {
      pool.delete(song.id);
      told.set(row.id, (told.get(row.id) ?? new Set()).add(song.id));
    }
    replaced.set(update.id, {
      ...update,
      sortAt: new Date(
        Math.max(instant(update.sortAt), newestLike(likes))
      ).toISOString(),
      likedUntil: Math.min(
        ...likes.flatMap(({ row, song }) => [row.expiresAt, song.expiresAt])
      ),
    });
  }
  if (replaced.size === 0) {
    return [...updates];
  }

  return updates.flatMap((update): FeedUpdateView[] => {
    const gone = told.get(update.id);
    if (update.type !== "playlist" || !gone) {
      return [replaced.get(update.id) ?? update];
    }
    const songs = update.songs.filter((song) => !gone.has(song.id));
    return songs.length > 0
      ? [
          {
            ...update,
            songs,
            songCount: songs.length,
            // Newest first, as the server places the row.
            sortAt: songs[0].addedAt,
          },
        ]
      : [];
  });
}
