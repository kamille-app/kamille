# Kamille API v1: Music

What the signed-in account listens to on Spotify: recent plays, top tracks and artists,
playlists and Liked Songs. The rules in [`../api-v1.md`](../api-v1.md) apply to every route
here, and so do [Spotify's](#spotify). Read those before building a screen.

**What works today.** Every route, all of them **Tier 1**. The examples are checked against
real answers of the server for a test account. There is no **Tier 2** so far;
[Not here](#not-here) lists what was left out.

| Route                                      | Tier | Does                                                     |
| ------------------------------------------ | ---- | -------------------------------------------------------- |
| `GET /api/v1/music/connection`             | 1    | Whether Spotify is connected, and where to change that   |
| `POST /api/v1/music/sync`                  | 1    | Read Spotify again now                                   |
| `GET /api/v1/music/summary`                | 1    | A few recent plays and top items, for the Home screen    |
| `GET /api/v1/music/plays`                  | 1    | What was played, newest first                            |
| `GET /api/v1/music/top`                    | 1    | Top tracks and artists of a period                       |
| `GET /api/v1/music/playlists`              | 1    | Liked Songs and all playlists; also searches inside them |
| `GET /api/v1/music/playlists/{playlistId}` | 1    | One playlist with its tracks, or its latest additions    |
| `GET /api/v1/music/feed-sharing`           | 1    | Whether friends see added and liked songs in the Feed    |
| `PATCH /api/v1/music/feed-sharing`         | 1    | Change that                                              |

- Everything here is the account's **own**. Friends see only what
  [Feed sharing](#feed-sharing) puts in the Feed, as [`music` posts](social.md#type-music).
- Kamille only reads from Spotify. Nothing here changes anything there.
- Except for `sync`, no route asks Spotify while you wait. They answer from Kamille's
  [short-lived copy](#how-fresh-it-is-and-when-it-expires).
- Every field is always there. The tables say which can be `null`.
- Names in `status`, `problem`, `kind` and the like can gain values. Show an item with an
  unknown `kind` by its `title`, and treat an unknown `status` as `needs_reconnect`.

## Spotify

Spotify's [Developer Terms](https://developer.spotify.com/terms),
[Developer Policy](https://developer.spotify.com/policy) and
[Design Guidelines](https://developer.spotify.com/documentation/design) apply to everything
these routes send, whatever the app that shows it. They hold for the iPhone app and for
any other client. "Spotify content" below means every name, picture, address, time and
list from the routes here, and `music` posts in the Feed.

**Keep it for a short time only**

- Keep Spotify content **in memory only**. Do not write it to a database, a file, a
  disk cache of requests or pictures, a backup, or a widget's saved timeline. Drop it when
  the app ends, and at once when the person signs out.
- Every item has an `expiresAt`. **Remove the item at that time**, also from a screen that
  stays open, and even when a new request fails. See
  [below](#how-fresh-it-is-and-when-it-expires) for what to do next.
- When a route answers `spotify_not_connected` or `spotify_reconnect`, remove all Spotify
  content at once. Someone who disconnects wants it gone.

**Show where it comes from**

- Every screen, card or post with Spotify content shows the **Spotify logo**: the full
  one at least 70 points wide, or where there is no room for it the icon, at least 21
  points. Use Spotify's own files, unchanged. The green logo goes on black or white only;
  use the black or white one on any other background.
- Every track, artist, album, playlist and episode **links to Spotify** with the
  `spotifyUrl` sent for it. A picture links to what it shows: a song's picture to
  `album.spotifyUrl`. A row can open a screen in the app instead, as a playlist does,
  when the logo or a button in the row still opens Spotify.
- Open the address as it is. It opens the Spotify app where that is installed. A button
  says `Open Spotify`, or `Get Spotify Free` when the app is not installed.

**Show it as it is**

- Names stay as they are. They may be cut off for space when the whole name can be seen
  somewhere, such as on the next screen.
- Pictures are never cropped, covered, blurred, tinted or animated, and carry no text,
  button or logo. Round their corners by 4 points, or 8 on a large screen. No picture is
  fine too; do not take one from elsewhere.
- Load pictures from `imageUrl` directly. The addresses are Spotify's: do not send the
  token to them, do not copy the pictures, and do not keep them longer than the rest.
- Do not mix Spotify content into one row or list with another music service's.
- Undecided: the guidelines, under
  ["Browsing Spotify content"](https://developer.spotify.com/documentation/design#browsing-spotify-content),
  say to show at most 20 items in a set and then link to Spotify. The website shows up to 50
  top items, so `top` sends 50 as well, until the owner decides otherwise.

**Do not use it for anything else**

- **Never send it to an AI model**, on the device or elsewhere, or to a system feature that
  may do so. Kamille's AI connector never gets it either.
- Do not send it to analytics, crash reports, advertising or any other service.
- Do not work out figures of your own from it, such as play counts, minutes listened or
  yearly reviews, or a profile of someone's taste. Rankings come from Spotify, as `top`
  sends them.
- Other people see it only through [Feed sharing](#feed-sharing). Do not offer another way,
  such as sharing a picture of the screen's contents.

**What Kamille never sends**: Spotify's tokens, the Spotify account's id, email address or
country, audio, previews of songs, and lyrics.

**Someone else's app.** Tokens come only from signing in to Kamille itself today. Spotify
does not let Kamille pass its content on to another company. So before a token can belong
to someone else's app, every route here except `connection` must refuse it, and `music`
posts must be left out of its Feed.

## How fresh it is, and when it expires

Kamille reads Spotify in the background and keeps a copy for a limited time.
Each thing is deleted a fixed number of days after Kamille **first** read it:
`historyDays` of the [connection](#get-apiv1musicconnection-tier-1), 30 unless Kamille
changes it, and never more than 183. Reading it again does not make it last longer. A song goes when the first of its
own details, its album's or its artists' does, so `expiresAt` can be soon even for a new
play.

| What                                   | Read from Spotify                                                                                                                                    |
| -------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| Recent plays                           | Every 30 minutes. Spotify only gives the last 50, so some are missing when Kamille could not read for a while                                        |
| Top tracks and artists, playlist names | Every 6 hours. Spotify decides itself when its rankings change                                                                                       |
| Tracks in playlists                    | After Kamille sees that the playlist changed: within 6 hours, or 30 minutes while sharing is on. A large library takes several rounds the first time |
| Liked Songs                            | Every 30 minutes                                                                                                                                     |

`POST /music/sync` reads all of it now, but stops reading tracks after about 15 seconds and
leaves the rest to the next rounds. `lastSyncedAt` is the end of the last sync that did not
fail as a whole. A part of it, such as Liked Songs, can have failed.

**What the app does when something expires**

1. Remove it at `expiresAt`.
2. Load the same route again when the person next opens or refreshes the screen. The server
   never sends anything that has expired. What is still on Spotify comes back, with a new
   `expiresAt`, once Kamille has read it again, usually within half an hour. An old play
   does not come back.
3. Until then show what is left, or the empty state: "Nothing here yet. Sync now, or wait
   for the next sync." Do not start a sync by yourself; offer it as a button.

Load a screen again when it is opened, and at most once a minute while it stays open.

## Shared values

**A song**:

| Field        | Type   | Null | Meaning                                             |
| ------------ | ------ | ---- | --------------------------------------------------- |
| `title`      | text   | no   |                                                     |
| `spotifyUrl` | text   | no   |                                                     |
| `imageUrl`   | text   | yes  | The album's picture. `null` when there is none      |
| `album`      | object | no   | `name` and `spotifyUrl`, both text and never `null` |
| `artists`    | list   | no   | Each has `name` and `spotifyUrl`, never `null`      |
| `expiresAt`  | time   | no   | Remove it then                                      |

It is the song of a [`music` post](social.md#type-music) without `addedAt`. A song has no id:
use `spotifyUrl` to tell songs apart, with `playedAt` in a list of plays.

**A playlist**:

| Field         | Type         | Null | Meaning                                                                                  |
| ------------- | ------------ | ---- | ---------------------------------------------------------------------------------------- |
| `id`          | text         | no   | The `playlistId` in the addresses. `liked-songs` for Liked Songs                         |
| `kind`        | text         | no   | `playlist` or `liked_songs`                                                              |
| `name`        | text         | no   | `Liked Songs` for `liked_songs`                                                          |
| `spotifyUrl`  | text         | no   |                                                                                          |
| `imageUrl`    | text         | yes  | Always `null` for `liked_songs`: draw a heart of your own, do not copy Spotify's picture |
| `trackCount`  | whole number | yes  | By Spotify's count. `null` when it is not known yet                                      |
| `tracksState` | text         | no   | Whether Kamille has its tracks. See below                                                |
| `expiresAt`   | time         | no   | Remove it then, with its tracks                                                          |

**`tracksState`**:

| Value             | Meaning                                                                            | What the app shows                                                                           |
| ----------------- | ---------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------- |
| `ready`           | Kamille has them                                                                   | The tracks                                                                                   |
| `not_read_yet`    | Kamille has not read them yet, or they expired                                     | "Kamille hasn't read this playlist's tracks yet. They appear after one of the next syncs."   |
| `refused`         | Spotify does not let Kamille read them, usually because someone else made the list | "Spotify doesn't share this playlist's tracks", with a button to open it in Spotify          |
| `needs_reconnect` | Only for Liked Songs: Kamille lacks the permission, or Spotify refused it          | "Liked Songs needs one more Spotify permission", with a button to `webUrl` of the connection |

## Errors

They have the shape described in [`../api-v1.md`](../api-v1.md#errors). Every route here can
send 401 `unauthorized`, 422 `invalid_request`, 429 `rate_limited` and 500
`internal_error`. Besides those:

| Status | `code`                  | When                                                                                |
| ------ | ----------------------- | ----------------------------------------------------------------------------------- |
| 404    | `not_found`             | The playlist is not in this account's Spotify library in Kamille, or it has expired |
| 409    | `spotify_not_connected` | Spotify is not connected                                                            |
| 409    | `spotify_reconnect`     | It was, but Spotify ended Kamille's access. The person has to connect it again      |
| 409    | `sync_in_progress`      | Only from `sync`: Kamille is reading Spotify already                                |
| 503    | `unavailable`           | Kamille is busy, see [when a 503 says when](../api-v1.md#when-a-503-says-when). From `sync` also when Spotify did not answer |

Every route except `connection` answers the first two 409s, also the `GET` routes. No
Spotify content is sent then, even while Kamille still has some.

<!-- example: music-not-connected-error -->

```json
{
  "error": {
    "code": "spotify_not_connected",
    "message": "Spotify is not connected."
  }
}
```

Another account's playlist is a 404 like any other id that is not found.

`message` is English. Decide by `code`, and use the texts in this file.

## The connection

### `GET /api/v1/music/connection` (Tier 1)

Whether Spotify is connected. It holds no Spotify content, so the app may store it. It
never sends 409.

<!-- example: music-connection -->

```json
{
  "status": "connected",
  "problem": null,
  "canReadLikedSongs": true,
  "lastSyncedAt": "2026-12-22T18:00:12.000Z",
  "isSyncing": false,
  "canSyncAt": null,
  "historyDays": 30,
  "webUrl": "https://kamille.app/dashboard/integrations#spotify"
}
```

| Field               | Type         | Null | Meaning                                                                                                          |
| ------------------- | ------------ | ---- | ---------------------------------------------------------------------------------------------------------------- |
| `status`            | text         | no   | `connected`, `needs_reconnect` or `not_connected`                                                                |
| `problem`           | text         | yes  | What is wrong. `null` when nothing is, and for `not_connected`. See below                                        |
| `canReadLikedSongs` | true/false   | no   | `false`: connected before Liked Songs existed. Connecting again asks for the permission                          |
| `lastSyncedAt`      | time         | yes  | The end of the last sync that did not fail as a whole. A part of it can have failed. `null` before the first one |
| `isSyncing`         | true/false   | no   | Kamille is reading Spotify now                                                                                   |
| `canSyncAt`         | time         | yes  | `sync` is refused before this time. `null` when it is not                                                        |
| `historyDays`       | whole number | no   | How many days Kamille keeps Spotify content. Show it: "Recent listens from the last 30 days"                     |
| `webUrl`            | text         | no   | The page on the website to connect, reconnect or disconnect                                                      |

`canReadLikedSongs` and `isSyncing` are `false`, and `lastSyncedAt` and `canSyncAt` are
`null`, unless `status` is `connected`; `lastSyncedAt` is also sent for `needs_reconnect`.

| `status`          | `problem`       | What it means, and what the app shows                                                                                                                        |
| ----------------- | --------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `connected`       | `null`          | The music                                                                                                                                                    |
| `connected`       | `rate_limited`  | Spotify asked Kamille to wait. The music, with "Spotify asked Kamille to slow down. Sync continues later"                                                    |
| `connected`       | `sync_failed`   | The last sync failed, was cut off, or could not read a part, such as Liked Songs. The music, with "The last sync didn't work completely", and Sync now       |
| `needs_reconnect` | `access_ended`  | No music. "Reconnect Spotify to see your music", with a button to `webUrl`                                                                                   |
| `needs_reconnect` | `access_denied` | No music. Spotify refuses this Spotify account: "Spotify denied access. Ask the app owner to add your Spotify email." Connecting again helps only after that |
| `not_connected`   | `null`          | No music. "Connect Spotify to see your music", with a button to `webUrl`                                                                                     |

**Connecting and reconnecting happen on the website.** Spotify asks for the
permission in a browser, and the website's own sign-in decides which Kamille account it is
for. So:

- Open `webUrl` in the browser, without the token. Someone who is not signed in there is
  asked to, and then comes to the same page. Say which account to use, as in "Sign in as
  @samrivera", because the browser can be signed in to another one.
- Load the connection again when the app comes back to the front.
- While Spotify is connected, always show a way to disconnect it, because Spotify requires that
  this is easy to find: in the app with [`DELETE`](connections.md#delete-apiv1connectionsservice), or
  `webUrl`, called "Manage or disconnect Spotify". It deletes everything Kamille has from Spotify
  at once, with the `music` posts and their likes and comments.

### `POST /api/v1/music/sync` (Tier 1)

Reads Spotify again. It answers when that is done, or after about 7 seconds while it goes on
by itself. No body and no `Idempotency-Key`: a second request within a minute is refused, so
a retry does no harm.

**200** with the [connection](#get-apiv1musicconnection-tier-1) as it is now:

1. While `isSyncing` is `true`, it is still reading, which can take more than a minute. Ask for
   the connection every 5 seconds until it is `false`.
2. Once `isSyncing` is `false`, also when it was in the first answer, it is over but **can have
   failed**. See what happened in the table below.
3. Load the screen again in every case, because a part may have been read.

**What happened.** Remember `lastSyncedAt` from before the request, and take the first line that
fits. A later `lastSyncedAt` alone does not mean that the sync worked.

| `isSyncing` | `status`    | `problem`      | `lastSyncedAt` | What happened                                                                                                  |
| ----------- | ----------- | -------------- | -------------- | -------------------------------------------------------------------------------------------------------------- |
| `true`      | any         | any            | any            | It is still running. `problem` is about the sync before                                                        |
| `false`     | another one | any            | any            | Spotify has to be connected again, or is not connected. Kamille does not try again by itself                   |
| `false`     | `connected` | `rate_limited` | any            | It failed: Spotify asked Kamille to wait. It goes on by itself after `canSyncAt`                               |
| `false`     | `connected` | `sync_failed`  | later          | It worked in part: a part could not be read. Kamille tries again by itself                                     |
| `false`     | `connected` | `sync_failed`  | the same       | It failed or was cut off. Kamille tries again by itself                                                        |
| `false`     | `connected` | `null`         | later          | It worked, as far as is known. A part can still have failed, or wait for another try, without being named here |
| `false`     | `connected` | `null`         | the same       | Not known. Do not say that it worked                                                                           |

Treat a `problem` that you do not know as `sync_failed`. "Tries again by itself" is at the next
half hour, and an hour after the failure for Liked Songs and the tracks of a playlist.

When Kamille restarts during a sync, `isSyncing` can stay `true` for up to 15 minutes, and
`problem` is `sync_failed` after that. So let the person go on using the screen meanwhile.

<!-- example: music-sync -->

```json
{
  "status": "connected",
  "problem": null,
  "canReadLikedSongs": true,
  "lastSyncedAt": "2026-12-22T18:21:40.000Z",
  "isSyncing": false,
  "canSyncAt": "2026-12-22T18:22:31.000Z",
  "historyDays": 30,
  "webUrl": "https://kamille.app/dashboard/integrations#spotify"
}
```

- When no answer comes, do not send it again: ask for the connection as above.
- Use this one on the Music screen, and [the one for all services](connections.md) on a screen
  about all of them. They do the same. A sync that was started elsewhere, by the website or by
  Kamille itself, shows in `isSyncing` too.
- It is limited to **one a minute** for the account, on all devices and the website
  together, also when it failed. Turn the button off until `canSyncAt`.
- 409 `spotify_not_connected` or `spotify_reconnect`, also when that turns out before the
  answer
- 409 `sync_in_progress`: Kamille is reading Spotify already, also when that began less than a
  minute ago. Ask for the connection as above
- 429 `rate_limited`: less than a minute since the last one, or Spotify asked Kamille to
  wait. That can be hours, a day at most, and the error has the time as `canSyncAt` then,
  [as for all services](connections.md#post-apiv1connectionsservicesync). Follow
  `Retry-After`, and show the time rather than retrying by yourself
- 503 `unavailable`: Spotify did not answer, or Kamille is busy. Part may have been read; load
  the screen again. With `Retry-After` the sync did not begin, and you can send it again

## Home

### `GET /api/v1/music/summary` (Tier 1)

The music of the website's Home page: the last 3 plays, and the top 3 artists and tracks of
the last 4 weeks.

<!-- example: music-summary -->

```json
{
  "lastSyncedAt": "2026-12-22T18:00:12.000Z",
  "recentPlays": [
    {
      "title": "First Light",
      "spotifyUrl": "https://open.spotify.com/track/exampleFirstLight",
      "imageUrl": "https://i.scdn.co/image/exampleAlbum",
      "album": {
        "name": "Northern Rooms",
        "spotifyUrl": "https://open.spotify.com/album/exampleAlbum"
      },
      "artists": [
        {
          "name": "The Fjords",
          "spotifyUrl": "https://open.spotify.com/artist/exampleArtist"
        }
      ],
      "playedAt": "2026-12-22T17:41:09.000Z",
      "expiresAt": "2027-01-18T06:00:08.000Z"
    }
  ],
  "topArtists": [
    {
      "rank": 1,
      "name": "The Fjords",
      "spotifyUrl": "https://open.spotify.com/artist/exampleArtist",
      "imageUrl": "https://i.scdn.co/image/exampleArtist",
      "expiresAt": "2027-01-18T06:00:08.000Z"
    }
  ],
  "topTracks": [
    {
      "rank": 1,
      "title": "First Light",
      "spotifyUrl": "https://open.spotify.com/track/exampleFirstLight",
      "imageUrl": "https://i.scdn.co/image/exampleAlbum",
      "album": {
        "name": "Northern Rooms",
        "spotifyUrl": "https://open.spotify.com/album/exampleAlbum"
      },
      "artists": [
        {
          "name": "The Fjords",
          "spotifyUrl": "https://open.spotify.com/artist/exampleArtist"
        }
      ],
      "expiresAt": "2027-01-18T06:00:08.000Z"
    }
  ]
}
```

- The items are those of [`plays`](#get-apiv1musicplayslimitcursor-tier-1) and
  [`top`](#get-apiv1musictopperiod-tier-1). Each list can be empty; when all are, say
  "Nothing played recently".
- On either Spotify 409 leave the card out, without an error.
- This is for the Home screen inside the app. A widget on the phone's own Home Screen saves
  what it shows, so it may not show Spotify content.

[`GET /home/media`](social.md#get-apiv1homemedia-tier-1) is for books, films and
shows only. All music on Home comes from here.

## Listening

### `GET /api/v1/music/plays?limit=&cursor=` (Tier 1)

What was played in the last `historyDays` days, newest first. Songs only, not podcasts.

<!-- example: music-plays -->

```json
{
  "items": [
    {
      "title": "First Light",
      "spotifyUrl": "https://open.spotify.com/track/exampleFirstLight",
      "imageUrl": "https://i.scdn.co/image/exampleAlbum",
      "album": {
        "name": "Northern Rooms",
        "spotifyUrl": "https://open.spotify.com/album/exampleAlbum"
      },
      "artists": [
        {
          "name": "The Fjords",
          "spotifyUrl": "https://open.spotify.com/artist/exampleArtist"
        }
      ],
      "playedAt": "2026-12-22T17:41:09.000Z",
      "expiresAt": "2027-01-18T06:00:08.000Z"
    }
  ],
  "nextCursor": null
}
```

- Each item is a song with `playedAt` (time, never `null`). The same song is there once for
  each time it was played.
- A page can hold fewer items than `limit`, even none, and still have a `nextCursor`: plays
  of songs whose details expired are left out. Only `"nextCursor": null` is the end.
- 409 `spotify_not_connected` or `spotify_reconnect`

### `GET /api/v1/music/top?period=` (Tier 1)

Spotify's ranking of what the person listened to most, up to 50 tracks and 50 artists.

| `period`     | Meaning                                    | Spotify's name |
| ------------ | ------------------------------------------ | -------------- |
| `four_weeks` | About the last 4 weeks. Used when left out | `short_term`   |
| `six_months` | About the last 6 months                    | `medium_term`  |
| `one_year`   | About the last year                        | `long_term`    |

<!-- example: music-top -->

```json
{
  "period": "four_weeks",
  "tracks": [
    {
      "rank": 1,
      "title": "First Light",
      "spotifyUrl": "https://open.spotify.com/track/exampleFirstLight",
      "imageUrl": "https://i.scdn.co/image/exampleAlbum",
      "album": {
        "name": "Northern Rooms",
        "spotifyUrl": "https://open.spotify.com/album/exampleAlbum"
      },
      "artists": [
        {
          "name": "The Fjords",
          "spotifyUrl": "https://open.spotify.com/artist/exampleArtist"
        }
      ],
      "expiresAt": "2027-01-18T06:00:08.000Z"
    }
  ],
  "artists": [
    {
      "rank": 1,
      "name": "The Fjords",
      "spotifyUrl": "https://open.spotify.com/artist/exampleArtist",
      "imageUrl": "https://i.scdn.co/image/exampleArtist",
      "expiresAt": "2027-01-18T06:00:08.000Z"
    }
  ]
}
```

- A track is a song with `rank`. An artist has `rank`, `name`, `spotifyUrl`, `imageUrl` and
  `expiresAt`; only `imageUrl` can be `null`.
- `rank` is the place in Spotify's ranking, 1 first. A number can be missing when that item
  expired. Keep the numbers; do not count again.
- There are no pages. Both lists can be empty, also for someone who listens little.
- 422 when `period` is not one of these
- 409 `spotify_not_connected` or `spotify_reconnect`

## Playlists

Kamille shows **every** playlist in the person's Spotify library, private ones and ones they
follow too. The person does not choose playlists in Kamille, so there is no route for it.

### `GET /api/v1/music/playlists?q=&limit=&cursor=` (Tier 1)

Liked Songs first, then the playlists in Spotify's order.

`q` is optional, at most 200 characters. With it, only playlists are sent whose name matches
or that hold a matching song, artist, album or podcast. Every word has to be found, as part
of a word is enough, and capitals and accents do not matter. Searching reads every track, so
wait until typing pauses (a quarter of a second).

<!-- example: music-playlists -->

```json
{
  "items": [
    {
      "id": "liked-songs",
      "kind": "liked_songs",
      "name": "Liked Songs",
      "spotifyUrl": "https://open.spotify.com/collection/tracks",
      "imageUrl": null,
      "trackCount": 1,
      "tracksState": "ready",
      "expiresAt": "2027-01-18T06:00:11.000Z",
      "match": null
    },
    {
      "id": "examplePlaylist",
      "kind": "playlist",
      "name": "Winter miles",
      "spotifyUrl": "https://open.spotify.com/playlist/examplePlaylist",
      "imageUrl": "https://mosaic.scdn.co/640/examplePlaylist",
      "trackCount": 3,
      "tracksState": "ready",
      "expiresAt": "2027-01-18T06:00:09.000Z",
      "match": null
    }
  ],
  "nextCursor": null
}
```

With `?q=fjords`:

<!-- example: music-playlists-search -->

```json
{
  "items": [
    {
      "id": "examplePlaylist",
      "kind": "playlist",
      "name": "Winter miles",
      "spotifyUrl": "https://open.spotify.com/playlist/examplePlaylist",
      "imageUrl": "https://mosaic.scdn.co/640/examplePlaylist",
      "trackCount": 3,
      "tracksState": "ready",
      "expiresAt": "2027-01-18T06:00:09.000Z",
      "match": {
        "count": 1,
        "track": {
          "position": 0,
          "kind": "song",
          "title": "First Light",
          "spotifyUrl": "https://open.spotify.com/track/exampleFirstLight",
          "imageUrl": "https://i.scdn.co/image/exampleAlbum",
          "album": {
            "name": "Northern Rooms",
            "spotifyUrl": "https://open.spotify.com/album/exampleAlbum"
          },
          "artists": [
            {
              "name": "The Fjords",
              "spotifyUrl": "https://open.spotify.com/artist/exampleArtist"
            }
          ],
          "podcast": null,
          "addedAt": "2026-12-20T09:14:02.000Z",
          "expiresAt": "2027-01-18T06:00:08.000Z"
        }
      }
    }
  ],
  "nextCursor": null
}
```

- Each item is a [playlist](#shared-values) with `match`: which tracks inside it match `q`.
  It is `null` without `q`, and when only the name matches.
- `match.count` is how many tracks match. `match.track` is the first of them, a
  [track of a playlist](#get-apiv1musicplaylistsplaylistidqsortlimitcursor-tier-1), to show
  under the name. When it expires, show the playlist without it.
- Liked Songs is always there without `q`, also before it was read.
- Send the same `q` with every `cursor`. When Kamille reads the library between two pages,
  a playlist can be missing or there twice: go by `id`.
- 409 `spotify_not_connected` or `spotify_reconnect`

### `GET /api/v1/music/playlists/{playlistId}?q=&sort=&limit=&cursor=` (Tier 1)

One playlist and its tracks. `liked-songs` is Liked Songs.

| Parameter | Meaning                                                                                                                             |
| --------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| `sort`    | `playlist`: the order it has on Spotify, used when left out. `recently_added`: the latest additions first, ones without a date last |
| `q`       | Only tracks whose title, artists, album or podcast match, as in the list of playlists. At most 200 characters                       |

For "Recently added", ask for `sort=recently_added` with a small `limit`.

<!-- example: music-playlist -->

```json
{
  "playlist": {
    "id": "examplePlaylist",
    "kind": "playlist",
    "name": "Winter miles",
    "spotifyUrl": "https://open.spotify.com/playlist/examplePlaylist",
    "imageUrl": "https://mosaic.scdn.co/640/examplePlaylist",
    "trackCount": 3,
    "tracksState": "ready",
    "expiresAt": "2027-01-18T06:00:09.000Z"
  },
  "isUpdating": false,
  "total": 3,
  "items": [
    {
      "position": 0,
      "kind": "song",
      "title": "First Light",
      "spotifyUrl": "https://open.spotify.com/track/exampleFirstLight",
      "imageUrl": "https://i.scdn.co/image/exampleAlbum",
      "album": {
        "name": "Northern Rooms",
        "spotifyUrl": "https://open.spotify.com/album/exampleAlbum"
      },
      "artists": [
        {
          "name": "The Fjords",
          "spotifyUrl": "https://open.spotify.com/artist/exampleArtist"
        }
      ],
      "podcast": null,
      "addedAt": "2026-12-20T09:14:02.000Z",
      "expiresAt": "2027-01-18T06:00:08.000Z"
    },
    {
      "position": 1,
      "kind": "episode",
      "title": "Running in the dark",
      "spotifyUrl": "https://open.spotify.com/episode/exampleEpisode",
      "imageUrl": "https://i.scdn.co/image/exampleEpisode",
      "album": null,
      "artists": [],
      "podcast": "The Long Run",
      "addedAt": "2026-12-19T20:02:47.000Z",
      "expiresAt": "2027-01-19T18:00:14.000Z"
    },
    {
      "position": 2,
      "kind": "local_file",
      "title": "Garage demo",
      "spotifyUrl": null,
      "imageUrl": null,
      "album": null,
      "artists": [{ "name": "Sam Rivera", "spotifyUrl": null }],
      "podcast": null,
      "addedAt": "2026-12-19T20:03:10.000Z",
      "expiresAt": "2027-01-19T18:00:14.000Z"
    }
  ],
  "nextCursor": null
}
```

| Field        | Type         | Null | Meaning                                                                                                    |
| ------------ | ------------ | ---- | ---------------------------------------------------------------------------------------------------------- |
| `playlist`   | playlist     | no   | On every page. When it expires, leave the screen                                                           |
| `isUpdating` | true/false   | no   | Kamille is reading it again. Say "Updating from Spotify. Some tracks may be missing until the next sync."  |
| `total`      | whole number | no   | How many tracks the pages hold together: all that Kamille has, or those that match `q`                     |
| `items`      | list         | no   | `[]` unless `tracksState` is `ready`. `ready`, not updating and `total` 0 without `q` is an empty playlist |

**A track of a playlist** is not always a song:

| Field        | Type         | Null | Meaning                                                                             |
| ------------ | ------------ | ---- | ----------------------------------------------------------------------------------- |
| `position`   | whole number | no   | Its place in the playlist, 0 first. Tells tracks apart: one song can be there twice |
| `kind`       | text         | no   | See below                                                                           |
| `title`      | text         | yes  |                                                                                     |
| `spotifyUrl` | text         | yes  | `null` when there is no page on Spotify for it. Then show it without a link         |
| `imageUrl`   | text         | yes  |                                                                                     |
| `album`      | object       | yes  | `name`, never `null`, and `spotifyUrl`, which can be                                |
| `artists`    | list         | no   | Each has `name`, never `null`, and `spotifyUrl`, which can be                       |
| `podcast`    | text         | yes  | The podcast's name. Only for `episode`                                              |
| `addedAt`    | time         | yes  | When it was added on Spotify, or liked. `null` when Spotify does not know           |
| `expiresAt`  | time         | no   | Remove it then                                                                      |

| `kind`        | What it is                                            | What can be there, and what to say                                                   |
| ------------- | ----------------------------------------------------- | ------------------------------------------------------------------------------------ |
| `song`        | A song                                                | `title`, `spotifyUrl` and `album` are not `null`                                     |
| `episode`     | An episode of a podcast                               | `title` and `podcast`, on two lines. "Podcast episode"                               |
| `local_file`  | A file on the person's computer                       | No links and no picture. "Local file, not on Spotify"                                |
| `unavailable` | Spotify no longer has it                              | `title`, `artists` and `album` when known. "Not available on Spotify"                |
| `pending`     | A song whose details expired and are being read again | Nothing but the position and times. "Song details are being read again from Spotify" |

- Send the same `q` and `sort` with every `cursor`. When Kamille reads a new version of the
  playlist between two pages, tracks can be missing or there twice. Start from the first
  page again on a refresh.
- 404 `not_found` when the playlist is not in the person's library, was removed, belongs to
  another account, or expired. An id in another form is a 404 too
- 422 when `sort` is not one of these
- 409 `spotify_not_connected` or `spotify_reconnect`

## Feed sharing

Two switches decide what friends see in the Feed. They are the ones under Settings, Social on
the website. There is no switch for a single playlist.

The Settings contract has the same two switches as `music` in
[`/settings/privacy`](settings.md). They are one setting: a change in one place shows in
the other.

- **Playlists**: songs the person adds to playlists that are **their own and public** on
  Spotify. Off until they turn it on. Private playlists, and ones by someone else, are never
  shared.
- **Liked Songs**: songs they like. It follows the first switch until the person sets it, so
  turning on the first one turns this on too.

Only songs added or liked **after** a switch went on count; they show within about half an
hour, as [`music` posts](social.md#type-music). Turning a switch off deletes its posts for
everyone, with their likes and comments, and turning it on again does not bring them back.

**This is the person's consent, which Spotify's terms require.** Change a switch only when
they do so themselves, never by default, in a set-up step or for them, and show the text
with it:

| Switch                                              | Text                                                                                                                                                                                                                                                                     |
| --------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Show songs I add to my public playlists in the Feed | Visible to your friends. Only songs you add after turning this on count, and they appear within about half an hour. Turning it off removes them from the Feed for everyone.                                                                                              |
| Show songs I like in the Feed                       | Liked Songs is private on Spotify. This shows friends the songs you like from now on. Only songs you like after this is on count. Turning it off removes them from the Feed for everyone. While it follows: Until you change this, it follows the playlist switch above. |

### `GET /api/v1/music/feed-sharing` (Tier 1)

It holds no Spotify content.

<!-- example: music-feed-sharing -->

```json
{
  "sharesPlaylists": true,
  "sharesLikedSongs": true,
  "likedSongsFollowPlaylists": true
}
```

- All three are true/false and never `null`. `likedSongsFollowPlaylists` is `true` until
  the person sets the second switch themselves. There is no way back to following.
- 409 `spotify_not_connected` or `spotify_reconnect`: show no switches, but a button to
  `webUrl` of the connection. Nothing is shared meanwhile.

### `PATCH /api/v1/music/feed-sharing` (Tier 1)

Needs an `Idempotency-Key`, so that a late retry can not undo what was chosen since.

<!-- example: music-feed-sharing-body -->

```json
{ "sharesLikedSongs": false }
```

`sharesPlaylists`, `sharesLikedSongs` or both. **Send only the switch that was touched**: any
`sharesLikedSongs`, also an unchanged one, ends the following. With both, the first is
changed first. Sending the state it has already changes nothing else and keeps the posts.

**200** with the body of the `GET`:

<!-- example: music-feed-sharing-changed -->

```json
{
  "sharesPlaylists": true,
  "sharesLikedSongs": false,
  "likedSongsFollowPlaylists": false
}
```

- 422 when neither is sent, or one is not true or false
- 409 `spotify_not_connected` or `spotify_reconnect`

Load the Feed again afterwards.

## Not here

- Connecting in the app. See
  [the connection](#get-apiv1musicconnection-tier-1).
- Choosing which playlists Kamille shows, or sharing a single one. The website has neither.
- Playing music, song previews, audio and lyrics.
- Liking a song or changing a playlist. Kamille has no permission to write to Spotify.
- Whether a song is explicit. Kamille does not keep Spotify's marker, so the app can not
  show one. Spotify's guidelines ask for it in South Korea.
- Genres. Kamille does not keep them either.
- What friends listen to. Only their [`music` posts](social.md#type-music) are shown.
