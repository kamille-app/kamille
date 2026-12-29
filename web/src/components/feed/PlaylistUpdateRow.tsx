import { Music } from "lucide-react";
import { Fragment, useEffect, useState, type ReactNode } from "react";
import { AuthorAvatar, AuthorName } from "@/components/feed/FeedAuthor";
import { ReactionButtons } from "@/components/feed/ReactionButtons";
import { Collapse } from "@/components/motion/Collapse";
import { Badge } from "@/components/ui/badge";
import type {
  FeedPlaylistUpdate,
  FeedUpdateView,
} from "@/lib/feed/media-updates";
import { isLikedSongsId } from "@/integrations/spotify/liked-songs";
import { cn } from "@/lib/utils";

/** Songs a row lists before "and N more". */
export const PLAYLIST_SONGS_SHOWN = 4;

type PlaylistUpdateRowProps = {
  update: FeedUpdateView & FeedPlaylistUpdate;
  anchorId: string;
  canInteract: boolean;
  likePending: boolean;
  commentsOpen: boolean;
  onLike: () => void;
  onToggleComments: () => void;
  comments?: ReactNode;
  /** Report and block, for someone else's post. */
  menu?: ReactNode;
};

/** "Added 3 songs to", before the playlist's name. */
export function playlistVerb(songCount: number): string {
  return songCount === 1 ? "Added a song to" : `Added ${songCount} songs to`;
}

/** "Liked 3 songs", for Liked Songs. */
export function likedSongsVerb(songCount: number): string {
  return songCount === 1 ? "Liked a song" : `Liked ${songCount} songs`;
}

/** "Liked 3 songs and added them to", before the playlist's name. */
export function likedAndAddedVerb(songCount: number): string {
  return `${likedSongsVerb(songCount)} and added ${songCount === 1 ? "it" : "them"} to`;
}

function SpotifyLink({
  item,
  className,
}: {
  item: { name: string; url: string };
  className?: string;
}) {
  return (
    <a className={className} href={item.url} rel="noreferrer" target="_blank">
      {item.name}
    </a>
  );
}

/**
 * Spotify content goes away when its cache expires, even in a page left
 * open. Re-renders at the next expiry and returns the current time.
 */
function useExpiryClock(expiries: readonly number[]): number {
  const [now, setNow] = useState(() => Date.now());
  const next = expiries.reduce(
    (soonest, at) => (at > now ? Math.min(soonest, at) : soonest),
    Number.POSITIVE_INFINITY
  );
  useEffect(() => {
    if (!Number.isFinite(next)) {
      return;
    }
    const timer = window.setTimeout(
      () => setNow(Date.now()),
      Math.min(Math.max(next - Date.now(), 0), 2_147_483_647)
    );
    return () => window.clearTimeout(timer);
  }, [next]);
  return now;
}

/**
 * Songs someone added to one of their public Spotify playlists on one day.
 * Same frame as the book and Movies & TV rows; the Spotify parts follow
 * Spotify's display rules as the Music page does: titles as given and
 * linked to Spotify, square art left uncropped with nothing over it, and
 * the Spotify logo with "Open Spotify".
 */
export function PlaylistUpdateRow({
  update,
  anchorId,
  canInteract,
  likePending,
  commentsOpen,
  onLike,
  onToggleComments,
  comments,
  menu,
}: PlaylistUpdateRowProps) {
  const now = useExpiryClock([
    update.expiresAt,
    ...(update.likedUntil == null ? [] : [update.likedUntil]),
    ...update.songs.map((song) => song.expiresAt),
  ]);
  const songs = update.songs.filter((song) => song.expiresAt > now);
  if (update.expiresAt <= now || songs.length === 0) {
    return null;
  }
  // Songs past the page's list are counted, not sent.
  const songCount = songs.length + (update.songCount - update.songs.length);
  const shown = songs.slice(0, PLAYLIST_SONGS_SHOWN);
  const more = songCount - shown.length;
  const liked = isLikedSongsId(update.playlist.id);
  const likedToo = update.likedUntil != null && update.likedUntil > now;
  const verb = liked
    ? likedSongsVerb(songCount)
    : likedToo
      ? likedAndAddedVerb(songCount)
      : playlistVerb(songCount);

  return (
    <article
      aria-label={
        liked
          ? `${update.authorName ?? "Someone"}: ${verb}`
          : `${update.authorName ?? "Someone"}: ${verb} ${update.playlist.name}`
      }
      className="flex gap-3 px-4 py-4 sm:px-5"
      data-testid="feed-update"
      data-update="playlist-added"
      data-update-key={update.id}
      id={anchorId}
    >
      <div className="hidden sm:block">
        <AuthorAvatar author={update} />
      </div>
      <div className="min-w-0 flex-1">
        <div
          className={cn(
            "flex min-w-0 items-center gap-1.5 text-sm",
            // On a phone the longer line goes under the name, or the
            // playlist's name would be cut off.
            likedToo && "max-sm:flex-wrap"
          )}
        >
          <div className="sm:hidden">
            <AuthorAvatar author={update} size="sm" />
          </div>
          <span
            className={likedToo ? "flex min-w-0 max-sm:flex-1" : "contents"}
          >
            <AuthorName author={update} />
          </span>
          <span
            className={cn(
              "min-w-0 truncate text-muted-foreground",
              likedToo && "max-sm:order-last max-sm:basis-full"
            )}
          >
            <span className={cn(likedToo && "max-sm:hidden")}>· </span>
            {verb}
            {liked ? null : (
              <>
                {" "}
                <SpotifyLink
                  className="font-medium text-foreground hover:underline"
                  item={update.playlist}
                />
              </>
            )}
          </span>
          <span className="ml-auto flex shrink-0 items-center gap-1.5">
            <Badge className="gap-1 text-xs" variant="outline">
              <Music className="size-3" />
              Music
            </Badge>
            {menu}
          </span>
        </div>

        <ul className="mt-2.5 flex flex-col gap-2.5">
          {shown.map((song) => (
            <li
              className="flex items-center gap-3"
              key={`${song.id}:${song.addedAt}`}
            >
              {song.image ? (
                <a
                  aria-label={`Open ${song.album?.name ?? song.name} on Spotify`}
                  className="shrink-0"
                  href={song.album?.url ?? song.url}
                  rel="noreferrer"
                  tabIndex={-1}
                  target="_blank"
                >
                  <img
                    alt=""
                    className="size-12 rounded-[5px] object-contain sm:size-14"
                    loading="lazy"
                    referrerPolicy="no-referrer"
                    src={song.image}
                  />
                </a>
              ) : (
                <span
                  aria-hidden="true"
                  className="block size-12 shrink-0 rounded-[5px] border border-border bg-muted sm:size-14"
                />
              )}
              <div className="min-w-0 flex-1">
                <p className="truncate font-semibold text-base leading-snug">
                  <SpotifyLink className="hover:underline" item={song} />
                </p>
                <p className="truncate text-muted-foreground text-sm">
                  {song.artists.map((artist, index) => (
                    <Fragment key={artist.id}>
                      {index > 0 ? ", " : null}
                      <SpotifyLink className="hover:underline" item={artist} />
                    </Fragment>
                  ))}
                </p>
              </div>
            </li>
          ))}
        </ul>
        {more > 0 ? (
          <p className="mt-2 text-muted-foreground text-sm">and {more} more</p>
        ) : null}

        <ReactionButtons
          canInteract={canInteract}
          commentsCount={update.commentsCount}
          commentsOpen={comments ? commentsOpen : undefined}
          likePending={likePending}
          liked={update.didUserLike}
          likesCount={update.likesCount}
          noun="updates"
          onLike={onLike}
          onToggleComments={onToggleComments}
          trailing={
            <a
              className="flex items-center gap-1.5 text-muted-foreground text-xs hover:text-foreground hover:underline"
              href={update.playlist.url}
              rel="noreferrer"
              target="_blank"
            >
              <img alt="Spotify" className="size-4" src="/assets/spotify.svg" />
              Open Spotify
            </a>
          }
        />
        {comments ? (
          <Collapse isOpen={commentsOpen}>{comments}</Collapse>
        ) : null}
      </div>
    </article>
  );
}
