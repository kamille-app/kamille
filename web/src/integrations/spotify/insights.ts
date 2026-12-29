export type MusicInsights = {
  days: number;
  mostPlaylists: {
    songs: {
      id: string;
      name: string;
      url: string;
      image: string | null;
      album: { name: string; url: string };
      artists: { id: string; name: string; url: string }[];
      playlistCount: number;
      playlists: { id: string; name: string }[];
      expiresAt: number;
    }[];
    ownPlaylists: number;
    countedPlaylists: number;
  };
  othersPlaylists: {
    since: string | null;
    spotifyPlays: number;
    unknownPlays: number;
    playlists: {
      id: string;
      name: string;
      image: string | null;
      url: string;
      owner: { name: string | null; url: string };
      listed: boolean;
      plays: number;
      songs: number;
      lastPlayedAt: string;
      expiresAt: number;
    }[];
  };
};
