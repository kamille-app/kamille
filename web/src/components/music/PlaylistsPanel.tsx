import { apiUrl } from "@/lib/http/api";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useEffect, useRef, useState } from "react";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import type { SpotifyData } from "@/integrations/spotify/cache";
import type { PlaylistSongMatch } from "@/integrations/spotify/playlist-tracks";
import { cn } from "@/lib/utils";
import { foldText, foldedWords, matchesWords } from "@/lib/text/fold";
import { SearchField } from "./SearchField";
import {
  Cover,
  HeartCover,
  SpotifyMark,
  useDebounced,
  useUnexpired,
} from "./spotify-bits";
import { Button } from "@/components/ui/button";
import { LIKED_SONGS_ID } from "@/integrations/spotify/liked-songs";

type Playlist = SpotifyData["lists"][number] & {
  needsLibraryAccess?: boolean;
};
type LikedSongs = NonNullable<SpotifyData["likedSongs"]>;

/** Songs are matched on the server once typing pauses this long. */
const SONG_SEARCH_DELAY = 250;

const SCROLL_KEY = "kamille:music-playlists-scroll";

/** The browser history entry this page is, as the router marks it. */
function historyEntry() {
  if (typeof window === "undefined") return null;
  const state = window.history.state as { __TSR_key?: string } | null;
  return state?.__TSR_key ?? null;
}

/** Remembers where the list is, for this history entry only. */
function rememberScroll() {
  const key = historyEntry();
  if (!key) return;
  try {
    sessionStorage.setItem(
      SCROLL_KEY,
      JSON.stringify({ key, y: window.scrollY })
    );
  } catch {
    // Storage may be full or blocked; going back then starts at the top.
  }
}

/** Where to scroll back to, if this entry is the one remembered. */
function rememberedScroll(): number | null {
  const key = historyEntry();
  if (!key) return null;
  try {
    const saved = JSON.parse(sessionStorage.getItem(SCROLL_KEY) ?? "null") as {
      key?: string;
      y?: number;
    } | null;
    return saved?.key === key && typeof saved.y === "number" ? saved.y : null;
  } catch {
    return null;
  }
}

function trackCount(count: number | undefined) {
  if (count == null) return null;
  return `${count.toLocaleString()} ${count === 1 ? "track" : "tracks"}`;
}

function SongMatch({ match }: { match: PlaylistSongMatch }) {
  const { song } = match;
  const by = [song.artists.join(", "), song.album].filter(Boolean).join(" · ");
  const more = match.count - 1;
  return (
    <div className="text-muted-foreground">
      <span className="text-foreground">{song.name}</span>
      {by ? ` — ${by}` : null}
      {more > 0
        ? `, and ${more.toLocaleString()} more ${more === 1 ? "song" : "songs"}`
        : null}
    </div>
  );
}

/**
 * The Playlists tab: every playlist, searchable by name at once and by the
 * songs, artists and albums inside after a short pause. A row opens the
 * playlist in Kamille; the Spotify mark opens it on Spotify.
 *
 * The search is kept in the address (`onQueryChange`) and the scroll
 * position for the history entry, so going back from a playlist, by the
 * browser or the back link, shows the same search at the same place. Both
 * wait for fresh data: nothing expired is kept to get there.
 */
export function PlaylistsPanel({
  userId,
  playlists,
  likedSongs,
  initialQuery = "",
  onQueryChange,
}: {
  userId: string;
  playlists: Playlist[];
  likedSongs?: LikedSongs | null;
  initialQuery?: string;
  onQueryChange?: (query: string) => void;
}) {
  const [query, setQuery] = useState(initialQuery);
  const words = foldedWords(query);
  const searching = words.length > 0;
  const settled = useDebounced(query.trim(), SONG_SEARCH_DELAY);
  const songs = useQuery<{ matches: PlaylistSongMatch[] }>({
    queryKey: ["spotify", userId, "playlist-search", settled],
    enabled: settled.length > 0,
    // Asked again when the tab opens again, like the lists.
    gcTime: 0,
    placeholderData: keepPreviousData,
    queryFn: async ({ signal }) => {
      const res = await fetch(
        `/api/integrations/spotify/playlist-search?q=${encodeURIComponent(settled)}`,
        { signal }
      );
      if (!res.ok) throw new Error("Could not search songs.");
      return res.json();
    },
  });
  const visible = useUnexpired(playlists);
  // Song matches answer an earlier query until the new one arrives.
  const songsCurrent = settled === query.trim() && !songs.isPlaceholderData;
  const songMatches = new Map(
    (searching && songs.data?.matches ? songs.data.matches : []).map((m) => [
      m.playlistId,
      m,
    ])
  );
  const likedVisible =
    likedSongs && likedSongs.expiresAt > Date.now() ? likedSongs : null;
  const likedMatchesSearch =
    likedVisible &&
    (!searching ||
      matchesWords(foldText(likedVisible.name), words) ||
      songMatches.has(likedVisible.id));
  const shown = searching
    ? visible.filter(
        (playlist) =>
          matchesWords(foldText(playlist.name), words) ||
          songMatches.has(playlist.id)
      )
    : visible;
  const pendingSongs = searching && (!songsCurrent || songs.isFetching);
  // Back to where the list was, once the rows it had are there again.
  const [restoreTo] = useState(rememberedScroll);
  const restored = useRef(false);
  const ready = !pendingSongs || songs.isError;
  useEffect(() => {
    if (restoreTo === null || restored.current || !ready) return;
    const frame = requestAnimationFrame(() => {
      restored.current = true;
      window.scrollTo({ top: restoreTo });
    });
    return () => cancelAnimationFrame(frame);
  }, [ready, restoreTo]);
  let status: string | null = null;
  if (searching) {
    if (songs.isError && songsCurrent)
      status = "Couldn't search inside playlists. Matching names only.";
    else if (shown.length)
      status = `${shown.length.toLocaleString()} ${shown.length === 1 ? "playlist" : "playlists"}${pendingSongs ? ", searching songs…" : ""}`;
    else if (pendingSongs) status = "Searching songs…";
  }
  return (
    <Card className="min-w-0">
      <CardHeader>
        <CardTitle>Playlists</CardTitle>
      </CardHeader>
      <CardContent className="space-y-3">
        {playlists.length > 0 && (
          <SearchField
            id="spotify-playlist-search"
            label="Search playlists by name, song, artist or album"
            onChange={(value) => {
              setQuery(value);
              onQueryChange?.(value.trim() ? value : "");
            }}
            placeholder="Search playlists and songs"
            value={query}
          />
        )}
        <p
          aria-live="polite"
          className="text-muted-foreground text-sm empty:hidden"
        >
          {status}
        </p>
        {!visible.length && !likedVisible && (
          <p className="text-muted-foreground text-sm">
            No items yet. Use Sync now in Integrations or wait for the next
            sync.
          </p>
        )}
        {searching &&
          !shown.length &&
          !likedMatchesSearch &&
          !pendingSongs &&
          (visible.length > 0 || likedVisible) && (
            <p className="text-muted-foreground text-sm">
              No playlist names, songs, artists or albums match “{query.trim()}
              ”.
            </p>
          )}
        <ol className="divide-y">
          {likedMatchesSearch && likedVisible && (
            <li
              className={cn(
                "flex items-center gap-3 py-3 text-sm",
                likedVisible.needsLibraryAccess &&
                  "max-sm:flex-col max-sm:items-start"
              )}
            >
              <Link
                className="flex min-w-0 flex-1 items-center gap-3"
                onClick={rememberScroll}
                params={{ id: LIKED_SONGS_ID }}
                state={{ fromPlaylists: true }}
                to="/dashboard/music/playlists/$id"
              >
                <HeartCover />
                <div className="min-w-0 flex-1 break-words">
                  <div className="font-medium hover:underline">
                    {likedVisible.name}
                  </div>
                  {songMatches.get(likedVisible.id) ? (
                    <SongMatch match={songMatches.get(likedVisible.id)!} />
                  ) : null}
                  {trackCount(likedVisible.count) && (
                    <div className="text-muted-foreground">
                      {trackCount(likedVisible.count)}
                    </div>
                  )}
                  {likedVisible.needsLibraryAccess && (
                    <div className="text-muted-foreground">
                      Liked Songs needs one more Spotify permission.
                    </div>
                  )}
                </div>
              </Link>
              {likedVisible.needsLibraryAccess ? (
                <Button
                  asChild
                  className="max-sm:ml-15"
                  size="sm"
                  variant="outline"
                >
                  <a href={apiUrl("/api/integrations/spotify/connect")}>
                    Reconnect Spotify
                  </a>
                </Button>
              ) : (
                <SpotifyMark name={likedVisible.name} url={likedVisible.url} />
              )}
            </li>
          )}
          {shown.map((playlist) => {
            const match = songMatches.get(playlist.id);
            const count = trackCount(playlist.count);
            return (
              <li
                className="flex items-center gap-3 py-3 text-sm"
                key={playlist.id}
              >
                <Link
                  className="flex min-w-0 flex-1 items-center gap-3"
                  onClick={rememberScroll}
                  params={{ id: playlist.id }}
                  // Its back link then goes back to this entry.
                  state={{ fromPlaylists: true }}
                  to="/dashboard/music/playlists/$id"
                >
                  <Cover crop src={playlist.image} />
                  <div className="min-w-0 flex-1 break-words">
                    <div className="font-medium hover:underline">
                      {playlist.name}
                    </div>
                    {match ? <SongMatch match={match} /> : null}
                    {count && (
                      <div className="text-muted-foreground">{count}</div>
                    )}
                  </div>
                </Link>
                <SpotifyMark name={playlist.name} url={playlist.url} />
              </li>
            );
          })}
        </ol>
      </CardContent>
    </Card>
  );
}
