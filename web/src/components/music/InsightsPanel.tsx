import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { Fragment, type ReactNode } from "react";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import type { MusicInsights } from "@/integrations/spotify/insights";
import { Cover, SpotifyLink, SpotifyMark, useUnexpired } from "./spotify-bits";

type Song = MusicInsights["mostPlaylists"]["songs"][number];
type Playlist = MusicInsights["othersPlaylists"]["playlists"][number];

const day = 86_400_000;
/** Playlist names a song's row shows before "and 3 more". */
const NAMES = 3;

const amount = (count: number, one: string, many = `${one}s`) =>
  `${count.toLocaleString()} ${count === 1 ? one : many}`;

const shortDate = (iso: string) =>
  new Date(iso).toLocaleDateString(undefined, {
    month: "short",
    day: "numeric",
  });

function InsightCard({
  title,
  description,
  empty,
  children,
  footer,
}: {
  title: string;
  description: ReactNode;
  empty: string | null;
  children: ReactNode;
  footer?: ReactNode;
}) {
  return (
    <Card className="min-w-0">
      <CardHeader>
        <CardTitle>{title}</CardTitle>
        <CardDescription>{description}</CardDescription>
      </CardHeader>
      <CardContent>
        {empty ? (
          <p className="text-muted-foreground text-sm">{empty}</p>
        ) : (
          <ol className="divide-y">{children}</ol>
        )}
        {footer && (
          <p className="mt-3 text-muted-foreground text-xs">{footer}</p>
        )}
      </CardContent>
    </Card>
  );
}

function PlaylistLink({ id, name }: { id: string; name: string }) {
  return (
    <Link
      className="hover:underline"
      params={{ id }}
      to="/dashboard/music/playlists/$id"
    >
      {name}
    </Link>
  );
}

function SongRow({ song }: { song: Song }) {
  const shown = song.playlists.slice(0, NAMES);
  const more = song.playlistCount - shown.length;
  return (
    <li className="flex items-center gap-3 py-3 text-sm">
      {song.image ? (
        <a
          aria-label={`Open ${song.album.name} on Spotify`}
          href={song.album.url}
          rel="noreferrer"
          target="_blank"
        >
          <Cover src={song.image} />
        </a>
      ) : (
        <Cover src={null} />
      )}
      <div className="min-w-0 flex-1 break-words">
        <div className="font-medium">
          <SpotifyLink item={song} />
        </div>
        <div className="text-muted-foreground">
          {song.artists.map((artist, i) => (
            <Fragment key={artist.id}>
              {i > 0 && ", "}
              <SpotifyLink item={artist} />
            </Fragment>
          ))}
        </div>
        <div className="text-muted-foreground text-xs">
          <span className="font-medium text-foreground">
            {amount(song.playlistCount, "playlist")}
          </span>
          {shown.length > 0 && ": "}
          {shown.map((playlist, i) => (
            <Fragment key={playlist.id}>
              {i > 0 && ", "}
              <PlaylistLink {...playlist} />
            </Fragment>
          ))}
          {shown.length > 0 && more > 0 && ` and ${more.toLocaleString()} more`}
        </div>
      </div>
      <SpotifyMark name={song.name} url={song.url} />
    </li>
  );
}

function PlaylistRow({ playlist }: { playlist: Playlist }) {
  return (
    <li className="flex items-center gap-3 py-3 text-sm">
      {playlist.image ? (
        <a
          aria-label={`Open ${playlist.name} on Spotify`}
          href={playlist.url}
          rel="noreferrer"
          target="_blank"
        >
          <Cover crop src={playlist.image} />
        </a>
      ) : (
        <Cover src={null} />
      )}
      <div className="min-w-0 flex-1 break-words">
        <div className="font-medium">
          {playlist.listed ? (
            <PlaylistLink id={playlist.id} name={playlist.name} />
          ) : (
            <SpotifyLink item={playlist} />
          )}
        </div>
        {playlist.owner.name && (
          <div className="text-muted-foreground">
            by{" "}
            <SpotifyLink
              item={{ name: playlist.owner.name, url: playlist.owner.url }}
            />
          </div>
        )}
        <div className="text-muted-foreground text-xs">
          <span className="font-medium text-foreground">
            {amount(playlist.plays, "play")}
          </span>
          {` of ${amount(playlist.songs, "song")}, last on ${shortDate(playlist.lastPlayedAt)}`}
        </div>
      </div>
      <SpotifyMark name={playlist.name} url={playlist.url} />
    </li>
  );
}

function songsDescription(data: MusicInsights["mostPlaylists"]) {
  const { ownPlaylists: own, countedPlaylists: counted } = data;
  if (!own) return "Counted across the playlists you made.";
  return counted < own
    ? `Counted in ${counted.toLocaleString()} of the ${amount(own, "playlist")} you made so far. The rest are still being read.`
    : `Counted across the ${amount(own, "playlist")} you made.`;
}

/**
 * Says what the plays cover. Kamille only knows a play's playlist from the
 * first sync with insights on, and Spotify hands over the last 50 plays, so
 * a new account starts with days, not a month.
 */
function playsDescription(
  since: string | null,
  days: number,
  now = Date.now()
) {
  if (!since) return "Counted from your recent listens.";
  // Filling up until the first play is about to leave the window.
  return now - new Date(since).getTime() < (days - 1) * day
    ? `Counting since ${shortDate(since)}, up to the last ${amount(days, "day")}. It fills up as you listen.`
    : `From the last ${amount(days, "day")}.`;
}

function uncounted({
  spotifyPlays,
  unknownPlays,
}: MusicInsights["othersPlaylists"]) {
  const parts = [
    spotifyPlays && `${amount(spotifyPlays, "play")} from Spotify’s own`,
    unknownPlays &&
      `${amount(unknownPlays, "play")} from playlists Spotify gives no details for`,
  ].filter(Boolean);
  return parts.length ? `Not listed: ${parts.join(", and ")}.` : null;
}

/** The Insights tab. Asks only while it is open. */
export function InsightsPanel({ userId }: { userId: string }) {
  const query = useQuery<MusicInsights | null>({
    queryKey: ["spotify", userId, "insights"],
    gcTime: 0,
    refetchInterval: 60_000,
    queryFn: async ({ signal }) => {
      const res = await fetch("/api/integrations/spotify/insights", { signal });
      if (!res.ok) throw new Error("Could not load music insights.");
      return res.json();
    },
  });
  // An open tab must stop showing expired content even if a refetch fails.
  const songs = useUnexpired(query.data?.mostPlaylists.songs ?? []);
  const playlists = useUnexpired(query.data?.othersPlaylists.playlists ?? []);
  if (query.isPending) return <p>Loading insights…</p>;
  if (!query.data)
    return <p role="alert">Could not load music insights. Try again later.</p>;
  const { days, mostPlaylists, othersPlaylists } = query.data;
  return (
    <div className="grid items-start gap-4 lg:grid-cols-2">
      <InsightCard
        description={songsDescription(mostPlaylists)}
        empty={
          songs.length
            ? null
            : "No song is in more than one of your playlists yet."
        }
        title="Songs in the most playlists"
      >
        {songs.map((song) => (
          <SongRow key={song.id} song={song} />
        ))}
      </InsightCard>
      <InsightCard
        description={playsDescription(othersPlaylists.since, days)}
        empty={
          playlists.length
            ? null
            : "No plays from other people’s playlists yet. They show here after you listen to one and Spotify syncs."
        }
        footer={uncounted(othersPlaylists)}
        title="Other people’s playlists you play most"
      >
        {playlists.map((playlist) => (
          <PlaylistRow key={playlist.id} playlist={playlist} />
        ))}
      </InsightCard>
    </div>
  );
}
