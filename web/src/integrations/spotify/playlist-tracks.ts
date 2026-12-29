type SpotifyPlaylistTrackKind = "track" | "episode" | "local" | "unavailable";
type PlaylistState = "ok" | "pending" | "refused";
export type PlaylistTrackView = {
  position: number;
  kind: SpotifyPlaylistTrackKind | "missing";
  name: string | null;
  url: string | null;
  image: string | null;
  artists: { name: string; url: string | null }[];
  album: { name: string; url: string | null } | null;
  show: string | null;
  addedAt: string | null;
  expiresAt: number;
};
export type PlaylistPage = {
  playlist: {
    id: string;
    name: string;
    url: string;
    image: string | null;
    description: string | null;
    count: number | null;
    expiresAt: number;
  };
  state: PlaylistState;
  refreshing: boolean;
  stored: number;
  total: number;
  offset: number;
  next: number | null;
  tracks: PlaylistTrackView[];
  needsLibraryAccess: boolean;
};
export type PlaylistSongMatch = {
  playlistId: string;
  count: number;
  song: {
    name: string;
    artists: string[];
    album: string | null;
    kind: SpotifyPlaylistTrackKind | "missing";
  };
};
