export type Details = {
  name: string;
  image?: string;
  albumId?: string;
  artistIds?: string[];
  count?: number;
  /** A playlist's description, as plain text. */
  description?: string;
};
type Resource = Details & { id: string; url: string; expiresAt: number };
export type SpotifyData = {
  lists: {
    list: "track" | "artist" | "playlist";
    range: "short_term" | "medium_term" | "long_term" | "all";
    expiresAt: number;
    album: Resource | undefined;
    artists: Resource[];
    name: string;
    image?: string | undefined;
    albumId?: string | undefined;
    artistIds?: string[] | undefined;
    count?: number | undefined;
    description?: string | undefined;
    id: string;
    url: string;
  }[];
  likedSongs: {
    id: string;
    name: string;
    url: string;
    image: string | null;
    count: number | undefined;
    needsLibraryAccess: boolean;
    expiresAt: number;
    list: "playlist";
    range: "all";
  };
  next: string | null;
  plays: {
    playedAt: string;
    expiresAt: number;
    album: Resource | undefined;
    artists: Resource[];
    name: string;
    image?: string | undefined;
    albumId?: string | undefined;
    artistIds?: string[] | undefined;
    count?: number | undefined;
    description?: string | undefined;
    id: string;
    url: string;
  }[];
  days: number;
};
