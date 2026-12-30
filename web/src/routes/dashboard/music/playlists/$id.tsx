import { apiUrl } from "@/lib/http/api";
import { useProvider } from "@/lib/integrations/availability";
import { keepPreviousData, useInfiniteQuery } from "@tanstack/react-query";
import { createFileRoute, useLoaderData } from "@tanstack/react-router";
import { Fragment, useEffect, useRef, useState } from "react";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { PageHeader } from "@/components/layout/PageHeader";
import { PhoneBackLink } from "@/components/recipes/RecipePage";
import { SearchField } from "@/components/music/SearchField";
import {
  Cover,
  PlaylistCover,
  SpotifyLink,
  SpotifyMark,
  useDebounced,
  useUnexpired,
} from "@/components/music/spotify-bits";
import { Button } from "@/components/ui/button";
import { Card, CardContent } from "@/components/ui/card";
import type {
  PlaylistPage,
  PlaylistTrackView,
} from "@/integrations/spotify/playlist-tracks";
import { isLikedSongsId } from "@/integrations/spotify/liked-songs";

export const Route = createFileRoute("/dashboard/music/playlists/$id")({
  component: PlaylistPageView,
});

class NotFound extends Error {}

function countText(count: number) {
  return `${count.toLocaleString()} ${count === 1 ? "track" : "tracks"}`;
}

/** What a row says when it is not a song with details in the catalog. */
const KIND_NOTES: Record<
  Exclude<PlaylistTrackView["kind"], "track">,
  string
> = {
  episode: "Podcast episode",
  local: "Local file, not on Spotify",
  unavailable: "Not available on Spotify",
  missing: "Song details are being read again from Spotify",
};

function TrackRow({ track }: { track: PlaylistTrackView }) {
  const note = track.kind === "track" ? null : KIND_NOTES[track.kind];
  const muted = track.kind !== "track" && track.kind !== "episode";
  return (
    <li className="flex items-center gap-3 py-3 text-sm [content-visibility:auto] [contain-intrinsic-size:auto_4.5rem]">
      {track.image && track.album?.url ? (
        <a
          href={track.album.url}
          target="_blank"
          rel="noreferrer"
          aria-label={`Open ${track.album.name} on Spotify`}
        >
          <Cover src={track.image} />
        </a>
      ) : (
        <Cover src={track.image} />
      )}
      <div className="min-w-0 flex-1 break-words">
        <div
          className={
            muted ? "font-medium text-muted-foreground" : "font-medium"
          }
        >
          {track.name && track.url ? (
            <SpotifyLink item={{ name: track.name, url: track.url }} />
          ) : (
            (track.name ?? note)
          )}
        </div>
        {(track.artists.length > 0 || track.album) && (
          <div className="text-muted-foreground">
            {track.artists.map((artist, i) => (
              <Fragment key={`${artist.name}:${i}`}>
                {i > 0 && ", "}
                {artist.url ? (
                  <SpotifyLink item={{ name: artist.name, url: artist.url }} />
                ) : (
                  artist.name
                )}
              </Fragment>
            ))}
            {track.artists.length > 0 && track.album && " · "}
            {track.album &&
              (track.album.url ? (
                <SpotifyLink
                  item={{ name: track.album.name, url: track.album.url }}
                />
              ) : (
                track.album.name
              ))}
          </div>
        )}
        {track.show && (
          <div className="text-muted-foreground">{track.show}</div>
        )}
        {note && track.name && (
          <div className="text-muted-foreground text-xs">{note}</div>
        )}
      </div>
      {track.url && track.name ? (
        <SpotifyMark name={track.name} url={track.url} />
      ) : (
        <div aria-hidden className="size-6 shrink-0" />
      )}
    </li>
  );
}

/** Loads the next page when the end of the list comes into view. */
function LoadMore({
  onLoad,
  loading,
}: {
  onLoad: () => void;
  loading: boolean;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const load = useRef(onLoad);
  load.current = onLoad;
  useEffect(() => {
    const node = ref.current;
    if (!node || typeof IntersectionObserver === "undefined") return;
    const observer = new IntersectionObserver(
      (seen) => {
        if (seen.some((entry) => entry.isIntersecting)) load.current();
      },
      { rootMargin: "600px 0px" }
    );
    observer.observe(node);
    return () => observer.disconnect();
  }, []);
  return (
    <div className="flex justify-center pt-3" ref={ref}>
      <Button disabled={loading} onClick={onLoad} variant="outline">
        {loading ? "Loading…" : "Show more"}
      </Button>
    </div>
  );
}

function PlaylistPageView() {
  if (!useProvider("spotify")) {
    return <p>Music is unavailable on this server.</p>;
  }
  return <SpotifyPage />;
}

function SpotifyPage() {
  const { id } = Route.useParams();
  const { user } = useLoaderData({ from: "/dashboard" });
  const [filter, setFilter] = useState("");
  const query = useDebounced(filter.trim(), 250);
  const pages = useInfiniteQuery<PlaylistPage>({
    queryKey: ["spotify", user.id, "playlist", id, query],
    initialPageParam: 0,
    gcTime: 0,
    placeholderData: keepPreviousData,
    retry: (count, error) => !(error instanceof NotFound) && count < 2,
    queryFn: async ({ pageParam, signal }) => {
      const params = new URLSearchParams({ offset: String(pageParam) });
      if (query) params.set("q", query);
      const res = await fetch(
        `/api/integrations/spotify/playlists/${encodeURIComponent(id)}?${params}`,
        { signal }
      );
      if (res.status === 404) {
        // Finish the small JSON error before showing the missing playlist.
        // Chromium otherwise keeps this request open on the page.
        await res.text();
        throw new NotFound();
      }
      if (!res.ok) throw new Error("Could not load the playlist.");
      return res.json();
    },
    getNextPageParam: (last) => last.next ?? undefined,
  });
  const first = pages.data?.pages[0];
  const tracks = useUnexpired(
    pages.data?.pages.flatMap((page) => page.tracks) ?? []
  );
  const playlist =
    first && first.playlist.expiresAt > Date.now() ? first.playlist : null;

  if (pages.isPending) return <p>Loading playlist…</p>;
  if (pages.error instanceof NotFound || (first && !playlist))
    return (
      <div className="flex min-w-0 flex-1 flex-col gap-6">
        <DocumentTitle parts={["Playlist", "Music"]} />
        <div className="flex flex-col gap-4">
          <PhoneBackLink label="Playlists" to="playlists" />
          <PageHeader title="Playlist not found" />
        </div>
        <p className="text-muted-foreground">
          This playlist isn’t in your Spotify library in Kamille. It may have
          been removed, or Spotify may be disconnected.
        </p>
      </div>
    );
  if (!first || !playlist)
    return <p role="alert">Could not load the playlist. Try again later.</p>;

  const stored = first.stored;
  const likedRefused = isLikedSongsId(playlist.id) && first.state === "refused";
  const reconnectLiked = first.needsLibraryAccess || likedRefused;
  const subtitle = reconnectLiked
    ? "Needs one more Spotify permission"
    : first.state === "refused"
      ? "Spotify doesn’t share this playlist’s tracks"
      : first.state === "pending"
        ? playlist.count != null
          ? `${countText(playlist.count)} · not synced yet`
          : "Not synced yet"
        : countText(stored);
  const filtering = query.length > 0;
  return (
    <div className="flex min-w-0 flex-1 flex-col gap-6">
      <DocumentTitle parts={[playlist.name, "Music"]} />
      <div className="flex flex-col gap-4">
        <PhoneBackLink label="Playlists" to="playlists" />
        <div className="flex flex-col items-start gap-4 sm:flex-row sm:items-center sm:gap-6">
          <a
            aria-label={`Open ${playlist.name} on Spotify`}
            href={playlist.url}
            rel="noreferrer"
            target="_blank"
          >
            <PlaylistCover
              liked={isLikedSongsId(playlist.id)}
              src={playlist.image}
            />
          </a>
          <div className="w-full min-w-0 sm:flex-1">
            <PageHeader
              actions={
                <Button asChild variant="outline">
                  <a href={playlist.url} rel="noreferrer" target="_blank">
                    <img alt="" className="size-4" src="/assets/spotify.svg" />
                    Open Spotify
                  </a>
                </Button>
              }
              subtitle={
                playlist.description ? (
                  <>
                    <span className="my-1 block max-w-prose break-words text-foreground">
                      {playlist.description}
                    </span>
                    <span className="block">{subtitle}</span>
                  </>
                ) : (
                  subtitle
                )
              }
              title={playlist.name}
            />
          </div>
        </div>
      </div>
      <Card className="min-w-0">
        <CardContent className="space-y-3">
          {reconnectLiked ? (
            <div className="space-y-3">
              <p className="text-muted-foreground text-sm">
                {likedRefused
                  ? "Spotify refused to share Liked Songs. Reconnect Spotify to let Kamille read the songs you like."
                  : "Liked Songs needs one more Spotify permission. Reconnect Spotify to let Kamille read the songs you like."}
              </p>
              <Button asChild variant="outline">
                <a href={apiUrl("/api/integrations/spotify/connect")}>
                  Reconnect Spotify
                </a>
              </Button>
            </div>
          ) : first.state === "refused" ? (
            <p className="text-muted-foreground text-sm">
              Spotify doesn’t let Kamille read the tracks of this playlist,
              usually because someone else or Spotify made it. Open it in
              Spotify to see them. Kamille asks again when it changes.
            </p>
          ) : first.state === "pending" ? (
            <p className="text-muted-foreground text-sm">
              Kamille hasn’t read this playlist’s tracks yet. They appear after
              the next sync, usually within the hour.
            </p>
          ) : stored === 0 && !first.refreshing ? (
            <p className="text-muted-foreground text-sm">
              This playlist is empty.
            </p>
          ) : (
            <>
              <SearchField
                id="spotify-playlist-filter"
                label="Filter this playlist by song, artist or album"
                onChange={setFilter}
                placeholder="Filter by song, artist, album"
                value={filter}
              />
              <p
                aria-live="polite"
                className="text-muted-foreground text-sm empty:hidden"
              >
                {filtering
                  ? pages.isFetching && pages.isPlaceholderData
                    ? "Filtering…"
                    : first.total
                      ? `${countText(first.total)} match`
                      : `No tracks match “${query}”.`
                  : first.refreshing
                    ? "Updating from Spotify. Some tracks may be missing until the next sync."
                    : null}
              </p>
              {pages.isError && (
                <p className="text-destructive text-sm" role="alert">
                  Could not load more tracks. Try again.
                </p>
              )}
              <ol className="divide-y">
                {tracks.map((track) => (
                  <TrackRow key={track.position} track={track} />
                ))}
              </ol>
              {pages.hasNextPage && (
                <LoadMore
                  loading={pages.isFetchingNextPage}
                  onLoad={() => {
                    if (!pages.isFetchingNextPage) pages.fetchNextPage();
                  }}
                />
              )}
            </>
          )}
        </CardContent>
      </Card>
    </div>
  );
}
