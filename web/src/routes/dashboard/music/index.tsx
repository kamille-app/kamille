import { useProvider } from "@/lib/integrations/availability";
import { useQuery } from "@tanstack/react-query";
import {
  createFileRoute,
  Link,
  useLoaderData,
  useNavigate,
  useSearch,
} from "@tanstack/react-router";
import { Fragment, useState } from "react";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { PageHeader } from "@/components/layout/PageHeader";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { formatAppDateTime } from "@/lib/datetime";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import type { SpotifyData } from "@/integrations/spotify/cache";
import { InsightsPanel } from "@/components/music/InsightsPanel";
import { MUSIC_SHARING_ANCHOR } from "@/components/music/MusicSharingSettings";
import { PlaylistsPanel } from "@/components/music/PlaylistsPanel";
import {
  Cover,
  SpotifyLink,
  SpotifyMark,
  useUnexpired,
} from "@/components/music/spotify-bits";

const MUSIC_TABS = ["recent", "top", "playlists", "insights"] as const;
type MusicTab = (typeof MUSIC_TABS)[number];

function parseMusicTab(value: unknown): MusicTab | undefined {
  return MUSIC_TABS.find((tab) => tab === value);
}

/** As long as the server reads a search. */
const MAX_QUERY = 200;

export const Route = createFileRoute("/dashboard/music/")({
  // The tab and the playlist search are in the address, so going back from
  // a playlist returns to them.
  validateSearch: (
    search: Record<string, unknown>
  ): { tab?: MusicTab; q?: string } => {
    const tab = parseMusicTab(search.tab);
    const q =
      tab === "playlists" && typeof search.q === "string"
        ? search.q.slice(0, MAX_QUERY)
        : "";
    return {
      ...(tab && tab !== "recent" ? { tab } : {}),
      ...(q ? { q } : {}),
    };
  },
  component: MusicPage,
});

type Row = SpotifyData["plays"][number] | SpotifyData["lists"][number];
const ranges = [
  ["short_term", "4 weeks"],
  ["medium_term", "6 months"],
  ["long_term", "1 year"],
] as const;

function MusicList({ title, rows }: { title: string; rows: Row[] }) {
  // An open tab must stop showing expired content even if a refetch fails.
  const visible = useUnexpired(rows);
  return (
    <Card className="min-w-0">
      <CardHeader>
        <CardTitle>{title}</CardTitle>
      </CardHeader>
      <CardContent>
        {!visible.length && (
          <p className="text-muted-foreground text-sm">
            No items yet. Use Sync now in Integrations or wait for the next
            sync.
          </p>
        )}
        <ol className="divide-y">
          {visible.map((row) => {
            const art = row.album ?? row;
            return (
              <li
                className="flex items-center gap-3 py-3 text-sm"
                key={"playedAt" in row ? `${row.id}:${row.playedAt}` : row.id}
              >
                {art.image ? (
                  <a
                    href={art.url}
                    target="_blank"
                    rel="noreferrer"
                    aria-label={`Open ${art.name} on Spotify`}
                  >
                    <Cover src={art.image} />
                  </a>
                ) : (
                  <Cover src={null} />
                )}
                <div className="min-w-0 flex-1 break-words">
                  <div className="font-medium">
                    <SpotifyLink item={row} />
                  </div>
                  {row.album && (
                    <div className="text-muted-foreground">
                      {row.artists.map((artist, i) => (
                        <Fragment key={artist.id}>
                          {i > 0 && ", "}
                          <SpotifyLink item={artist} />
                        </Fragment>
                      ))}
                      {" · "}
                      <SpotifyLink item={row.album} />
                    </div>
                  )}
                  {row.count != null && (
                    <div className="text-muted-foreground">
                      {row.count} {row.count === 1 ? "track" : "tracks"}
                    </div>
                  )}
                  {"playedAt" in row && (
                    <time
                      className="text-muted-foreground text-xs"
                      dateTime={row.playedAt}
                    >
                      {formatAppDateTime(row.playedAt)}
                    </time>
                  )}
                </div>
                <SpotifyMark name={row.name} url={row.url} />
              </li>
            );
          })}
        </ol>
      </CardContent>
    </Card>
  );
}

function MusicPage() {
  if (!useProvider("spotify")) {
    return <p>Music is unavailable on this server.</p>;
  }
  return <SpotifyPage />;
}

function SpotifyPage() {
  const { user } = useLoaderData({ from: "/dashboard" });
  const { tab: asked = "recent", q = "" } = useSearch({
    from: "/dashboard/music/",
  });
  const navigate = useNavigate();
  const [pages, setPages] = useState<string[]>([]);
  const before = pages.at(-1);
  const query = useQuery<(SpotifyData & { insights?: boolean }) | null>({
    queryKey: ["spotify", user.id, before],
    gcTime: 0,
    refetchInterval: 60_000,
    queryFn: async ({ signal }) => {
      const params = before ? `?before=${encodeURIComponent(before)}` : "";
      const res = await fetch(`/api/integrations/spotify/data${params}`, {
        signal,
      });
      if (!res.ok) throw new Error("Could not load Spotify data.");
      return res.json();
    },
  });
  const data = query.data;
  const next = data?.next;
  // The insights can be switched off (`SPOTIFY_INSIGHTS`).
  const tab = asked === "insights" && !data?.insights ? "recent" : asked;
  return (
    <div className="flex min-w-0 flex-1 flex-col gap-6">
      <DocumentTitle parts={["Music"]} />
      <PageHeader
        actions={
          <Button asChild variant="outline">
            <Link to="/dashboard/integrations">Integrations</Link>
          </Button>
        }
        subtitle="Recent listens, top tracks, and playlists from Spotify"
        title="Music"
      />
      {query.isPending ? (
        <p>Loading Spotify…</p>
      ) : query.isError ? (
        <p role="alert">Could not load Spotify data. Try again later.</p>
      ) : !data ? (
        <p>Connect or reconnect Spotify in Integrations to see your music.</p>
      ) : (
        <>
          <p className="text-muted-foreground">
            Recent listens from the last {data.days}{" "}
            {data.days === 1 ? "day" : "days"}. Only you can see this page. Top
            tracks and artists use Spotify’s own time ranges.
          </p>
          <Tabs
            className="gap-4"
            onValueChange={(value) => {
              const next = parseMusicTab(value);
              navigate({
                to: "/dashboard/music",
                search: next && next !== "recent" ? { tab: next } : {},
                replace: true,
              });
            }}
            value={tab}
          >
            <TabsList className="h-auto w-full">
              <TabsTrigger value="recent">Recent</TabsTrigger>
              <TabsTrigger value="top">Top items</TabsTrigger>
              <TabsTrigger value="playlists">Playlists</TabsTrigger>
              {data.insights && (
                <TabsTrigger value="insights">Insights</TabsTrigger>
              )}
            </TabsList>
            <TabsContent value="recent" className="space-y-4">
              <MusicList title="Recent listens" rows={data.plays} />
              {(before || next) && (
                <div className="flex justify-between">
                  <Button
                    variant="outline"
                    disabled={!before}
                    onClick={() => setPages(pages.slice(0, -1))}
                  >
                    Newer
                  </Button>
                  <Button
                    variant="outline"
                    disabled={!next}
                    onClick={() => next && setPages([...pages, next])}
                  >
                    Older
                  </Button>
                </div>
              )}
            </TabsContent>
            <TabsContent value="top">
              <Tabs defaultValue="short_term" className="gap-4">
                <TabsList aria-label="Spotify time range">
                  {ranges.map(([range, label]) => (
                    <TabsTrigger value={range} key={range}>
                      {label}
                    </TabsTrigger>
                  ))}
                </TabsList>
                {ranges.map(([range]) => (
                  <TabsContent
                    value={range}
                    key={range}
                    className="grid gap-4 lg:grid-cols-2"
                  >
                    <MusicList
                      title="Top tracks"
                      rows={data.lists.filter(
                        (i) => i.range === range && i.list === "track"
                      )}
                    />
                    <MusicList
                      title="Top artists"
                      rows={data.lists.filter(
                        (i) => i.range === range && i.list === "artist"
                      )}
                    />
                  </TabsContent>
                ))}
              </Tabs>
            </TabsContent>
            <TabsContent value="playlists">
              <PlaylistsPanel
                initialQuery={q}
                onQueryChange={(value) =>
                  navigate({
                    to: "/dashboard/music",
                    search: value ? { tab: "playlists", q: value } : { tab },
                    // Typing changes this entry; it neither scrolls nor
                    // animates.
                    replace: true,
                    resetScroll: false,
                    viewTransition: false,
                  })
                }
                likedSongs={data.likedSongs}
                playlists={data.lists.filter((i) => i.list === "playlist")}
                userId={user.id}
              />
              <p className="mt-6 text-muted-foreground text-sm">
                <Link
                  className="underline underline-offset-4 hover:text-foreground"
                  hash={MUSIC_SHARING_ANCHOR}
                  to="/dashboard/settings/social"
                >
                  Feed sharing is in Social settings
                </Link>
              </p>
            </TabsContent>
            {data.insights && (
              <TabsContent value="insights">
                <InsightsPanel userId={user.id} />
              </TabsContent>
            )}
          </Tabs>
        </>
      )}
    </div>
  );
}
