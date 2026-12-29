/**
 * Liked Songs is not a Spotify playlist: `me/playlists` does not return it,
 * and its id space is `[a-zA-Z0-9]+`. This reserved id cannot collide with
 * one, so the playlist tables, reader and view can treat it as one more
 * playlist.
 */
export const LIKED_SONGS_ID = "liked-songs";
export const LIKED_SONGS_NAME = "Liked Songs";
/** Spotify's own page for the library; not a playlist URL. */
export const LIKED_SONGS_URL = "https://open.spotify.com/collection/tracks";
export const USER_LIBRARY_READ = "user-library-read";

export function isLikedSongsId(id: string) {
  return id === LIKED_SONGS_ID;
}

/** True only when the stored grant includes the library scope. */
export function hasLibraryRead(scopes: string[] | null | undefined) {
  return scopes?.includes(USER_LIBRARY_READ) === true;
}
