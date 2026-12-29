import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";

/** Anchor of the card, for settings search and the Music page's link. */
export const MUSIC_SHARING_ANCHOR = "music-sharing";

export type PlaylistFeedState = {
  connected: boolean;
  enabled: boolean;
  likedSongs: { enabled: boolean; followsPlaylists: boolean };
};

const ENDPOINT = "/api/integrations/spotify/feed";

const emptyLiked = { enabled: false, followsPlaylists: true };

/**
 * Settings card: consent to show songs the owner adds to their public
 * playlists in the Feed (Spotify Developer Terms V.4), and a second switch
 * for newly liked songs. Off by default; nothing is recorded until it is
 * on, and turning it off removes the updates. Each change saves at once.
 */
export function MusicSharingSettings({ userId }: { userId: string }) {
  const queryClient = useQueryClient();
  const queryKey = ["spotify", userId, "feed-switch"];
  const query = useQuery<PlaylistFeedState>({
    queryKey,
    queryFn: async ({ signal }) => {
      const res = await fetch(ENDPOINT, { signal });
      if (!res.ok) throw new Error("Could not load the setting.");
      return res.json();
    },
  });
  const save = useMutation({
    mutationFn: async (
      next: { enabled: boolean } | { likedSongsEnabled: boolean }
    ) => {
      const res = await fetch(ENDPOINT, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(next),
      });
      if (!res.ok) throw new Error("Could not save the setting.");
      return (await res.json()) as PlaylistFeedState;
    },
    onSuccess: async (state) => {
      queryClient.setQueryData<PlaylistFeedState>(queryKey, {
        connected: true,
        enabled: state.enabled,
        likedSongs: state.likedSongs ?? emptyLiked,
      });
      await queryClient.invalidateQueries({ queryKey: ["feed"] });
    },
    // A refused save may mean Spotify was disconnected meanwhile.
    onError: () => queryClient.invalidateQueries({ queryKey }),
  });

  const state = query.data;
  const liked = state?.likedSongs ?? emptyLiked;
  // While saving, show the choice; after a failure, the saved state again.
  const playlistChecked = save.isPending
    ? "enabled" in (save.variables ?? {})
      ? Boolean((save.variables as { enabled: boolean }).enabled)
      : Boolean(state?.enabled)
    : Boolean(state?.enabled);
  const likedChecked = save.isPending
    ? "likedSongsEnabled" in (save.variables ?? {})
      ? Boolean(
          (save.variables as { likedSongsEnabled: boolean }).likedSongsEnabled
        )
      : liked.enabled
    : liked.enabled;

  return (
    <Card id={MUSIC_SHARING_ANCHOR}>
      <CardHeader>
        <CardTitle>Music sharing</CardTitle>
        <CardDescription>
          Who sees the songs you add to your public Spotify playlists, and the
          songs you like.
        </CardDescription>
      </CardHeader>
      <CardContent className="space-y-6">
        {query.isPending ? (
          <p className="text-muted-foreground text-sm">Loading…</p>
        ) : query.isError ? (
          <p className="text-destructive text-sm" role="alert">
            Couldn't load your music sharing setting.
          </p>
        ) : !state?.connected ? (
          <p className="text-muted-foreground text-sm">
            Connect Spotify in{" "}
            <Link
              className="font-medium text-foreground underline underline-offset-4"
              to="/dashboard/integrations"
            >
              Integrations
            </Link>{" "}
            to share songs you add to your public playlists.
          </p>
        ) : (
          <>
            <div className="flex items-start justify-between gap-4">
              <div className="space-y-1">
                <Label className="leading-snug" htmlFor="spotify-playlist-feed">
                  Show songs I add to my public playlists in the Feed
                </Label>
                <p className="text-muted-foreground text-sm">
                  Visible to your friends. Only songs you add after turning this
                  on count, and they appear within about half an hour. Turning
                  it off removes them from the Feed for everyone.
                </p>
              </div>
              <Switch
                checked={playlistChecked}
                disabled={save.isPending}
                id="spotify-playlist-feed"
                onCheckedChange={(next) => save.mutate({ enabled: next })}
              />
            </div>
            <div className="flex items-start justify-between gap-4">
              <div className="space-y-1">
                <Label
                  className="leading-snug"
                  htmlFor="spotify-liked-songs-feed"
                >
                  Show songs I like in the Feed
                </Label>
                <p className="text-muted-foreground text-sm">
                  Liked Songs is private on Spotify. This shows friends the
                  songs you like from now on. Only songs you like after this is
                  on count. Turning it off removes them from the Feed for
                  everyone.
                  {liked.followsPlaylists
                    ? " Until you change this, it follows the playlist switch above."
                    : null}
                </p>
              </div>
              <Switch
                checked={likedChecked}
                disabled={save.isPending}
                id="spotify-liked-songs-feed"
                onCheckedChange={(next) =>
                  save.mutate({ likedSongsEnabled: next })
                }
              />
            </div>
            {save.isError && (
              <p className="text-destructive text-sm" role="alert">
                Could not save the setting. Try again.
              </p>
            )}
          </>
        )}
      </CardContent>
    </Card>
  );
}
