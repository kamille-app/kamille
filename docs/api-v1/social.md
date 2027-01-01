# Kamille API v1: Feed, notifications, profiles, friends and Home

What the signed-in account sees of itself and of other people. The rules in
[`../api-v1.md`](../api-v1.md) apply to every route here.

**What works today.** Every route marked **Tier 1**. Their examples are checked against
real answers of the server for test accounts; only the picture addresses are shortened.
**Tier 2** comes later, so its examples are written by hand. Until a route is there, its
address answers 404 `not_found`.

| Route                                                     | Tier | Does                                    |
| --------------------------------------------------------- | ---- | --------------------------------------- |
| `GET /api/v1/feed`                                        | 1    | Posts by the account and its friends    |
| `GET /api/v1/posts/{postId}`                              | 1    | One post                                |
| `PUT /api/v1/posts/{postId}/like`                         | 1    | Like a post                             |
| `DELETE /api/v1/posts/{postId}/like`                      | 1    | Take the like back                      |
| `GET /api/v1/posts/{postId}/comments`                     | 1    | Comments, newest first                  |
| `POST /api/v1/posts/{postId}/comments`                    | 1    | Add a comment                           |
| `DELETE /api/v1/posts/{postId}/comments/{commentId}`      | 1    | Delete an own comment                   |
| `PUT /api/v1/posts/{postId}/comments/{commentId}/like`    | 1    | Like a comment                          |
| `DELETE /api/v1/posts/{postId}/comments/{commentId}/like` | 1    | Take the like back                      |
| `PATCH /api/v1/posts/{postId}/comments/{commentId}`       | 1    | Edit an own comment                     |
| `GET /api/v1/notifications`                               | 1    | Notifications, newest first             |
| `GET /api/v1/notifications/unread-count`                  | 1    | How many are unread                     |
| `POST /api/v1/notifications/read`                         | 1    | Mark some or all as read                |
| `GET /api/v1/profiles/{username}`                         | 1    | A profile. `me` is the account's own    |
| `GET /api/v1/profiles/{username}/posts`                   | 1    | The workouts on a profile, newest first |
| `GET /api/v1/profiles/{username}/friends`                 | 1    | The friends of a friend                 |
| `GET /api/v1/friends`                                     | 1    | The account's friends                   |
| `DELETE /api/v1/friends/{userId}`                         | 1    | Stop being friends                      |
| `GET /api/v1/friend-requests`                             | 1    | Requests received and sent              |
| `PUT /api/v1/friend-requests/{userId}`                    | 1    | Send a request                          |
| `POST /api/v1/friend-requests/{userId}/accept`            | 1    | Accept their request                    |
| `POST /api/v1/friend-requests/{userId}/decline`           | 1    | Decline their request                   |
| `POST /api/v1/friend-requests/{userId}/cancel`            | 1    | Cancel the account's own request        |
| `GET /api/v1/people`                                      | 1    | Find people by username or name         |
| `GET /api/v1/blocked-people`                              | 1    | The people the account blocked          |
| `PUT /api/v1/blocked-people/{userId}`                     | 1    | Block someone                           |
| `DELETE /api/v1/blocked-people/{userId}`                  | 1    | Unblock them                            |
| `POST /api/v1/reports`                                    | 1    | Report a person, a post or a comment    |
| `GET /api/v1/home`                                        | 1    | Everything for the Home screen          |
| `GET /api/v1/training-week`                               | 1    | An earlier week                         |
| `GET /api/v1/home/media`                                  | 1    | Recent books, films and shows           |
| `GET /api/v1/weather`                                     | 2    | Weather at the saved place              |

## Who sees what

The server decides, with the same checks as the website. The app needs no privacy
rules of its own: show what arrives.

- People are friends only when one asked and the other accepted. There is no
  following.
- The Feed holds only the account's own posts and its friends'.
- A workout is private, for friends, or public. Public ones are open to strangers
  only when the profile is public too.
- Books, films, shows, music and GitHub weeks reach friends at most, and only while
  their owner shares them. Strangers never get them.
- Something the account may not see gets 404 `not_found`, the same as something
  that does not exist.
- Access can end at any time: a friendship ends, or a workout is made private. On a
  404 for a post, remove it from the screen and from any cache.
- When one of two people [blocked](#blocking-and-reporting) the other, neither sees
  anything of the other on any route here, and the numbers of likes, comments and
  friends leave the other out. Every answer is the one for a person who does not exist.
- Strava's rules are in [`fitness.md`](fitness.md#strava) and hold here too. A Strava
  workout is only ever in its owner's Feed, profile and Home, never in anyone else's.
  Before a token can belong to someone else's app, those routes must leave Strava out.
- When someone signs out, delete everything stored from these routes.

## Shared values

- **Every field is always there.** The tables say which can be `null`.
- **`day`**, `date` and other calendar days are text such as `2026-12-21`, with no
  time zone. Do not convert them.
- **`timeZone`** is an optional parameter: the device's IANA zone, such as
  `Europe/Oslo`. It decides which day something falls on. Without it the account's
  saved zone is used. Send it, percent-encoded, with every request that lists it. An
  unknown zone gets 422.
- **`limit` and `cursor`** work as in [`../api-v1.md`](../api-v1.md#rules-for-every-route).
  A page can hold fewer items than `limit`, even none, and still have a `nextCursor`.
  Only `"nextCursor": null` is the end. Send the same other parameters with every
  `cursor`.
- **Picture addresses** load without the token; do not send it to them. The address of
  **another person's picture stops working after 10 to 20 minutes**, so that it ends
  soon after they hide or change it; the account's own and a book cover's after 3 days.
  See [what the app does with them](#what-the-app-does-with-picture-addresses). `null`
  means there is no picture, it is not shown to this account, storage did not
  answer, or this API is read-only. `avatarUrl` is a small square picture, 64 pixels wide today. A profile also
  has `largeAvatarUrl`, 256 pixels wide. A picture that was uploaded smaller, or comes
  from Google, can have another size.

### What the app does with picture addresses

This is for every address of a picture of a person. `coverId` and `posterId` do the same for
[books and films](media.md#pictures).

1. **Never store an address**, not in the database of the app either: it is signed and ends
   within minutes. Store the picture itself, or nothing.
2. **Keep a loaded picture by the part of its address before the `?`.** That is the stable id of
   the picture (each size has its own): the same in every response, for as long as the picture is
   the same and shown. With the whole address as the key, a picture would be loaded
   again every 10 minutes.
3. **Show a kept picture only while a response still has it.** When `avatarUrl` is `null` or has
   another part before the `?`, forget the one that was kept: the person hid, replaced or
   removed it.
4. **For a picture that is not kept, load it right after the response.** When that answers 403
   or 404, ask the route that the address came from again, such as
   `GET /api/v1/profiles/{username}`, once, and load the address in that answer. When it still
   fails, show the initial. A list that has been open for more than 10 minutes, or an app that
   comes back from the background, asks again first.

**A person** has the same shape everywhere it says "person":

| Field         | Type | Null | Meaning                                                       |
| ------------- | ---- | ---- | ------------------------------------------------------------- |
| `id`          | text | no   | The `userId` for the friend routes. Stays the same            |
| `username`    | text | yes  | For `/profiles/{username}`. `null` when they have not set one |
| `displayName` | text | no   | The name to show                                              |
| `avatarUrl`   | text | yes  | See picture addresses                                         |

**`relationship`** is how the account stands with someone:

| Value              | Meaning                             | What the app can offer |
| ------------------ | ----------------------------------- | ---------------------- |
| `self`             | It is the account itself            |                        |
| `friends`          | They are friends                    | Remove                 |
| `request_sent`     | The account asked and waits         | Cancel                 |
| `request_received` | They asked and wait for the account | Accept, decline        |
| `none`             | None of these                       | Send a request         |

## Errors

They have the shape described in [`../api-v1.md`](../api-v1.md#errors).

| Status | `code`                   | When                                                                                                          |
| ------ | ------------------------ | ------------------------------------------------------------------------------------------------------------- |
| 401    | `unauthorized`           | No token, or it has ended. On every route                                                                     |
| 403    | `forbidden`              | Changing someone else's comment, or the posts of a profile that is only for friends                           |
| 404    | `not_found`              | It does not exist, the account may not see it, or the id is not in the form of our ids                        |
| 409    | `idempotency_key_reused` | See [Retrying safely](../api-v1.md#retrying-safely)                                                           |
| 409    | `id_taken`               | The `id` for a new comment or report is already in use                                                        |
| 422    | `invalid_request`        | A parameter, the body or the `Idempotency-Key` is wrong. `issues` names each one                              |
| 429    | `rate_limited`           | Too many likes, comments, friend requests, searches for people, reports or blocks. Wait `Retry-After` seconds |
| 500    | `internal_error`         | Our fault. Try again                                                                                          |

<!-- example: error-not-found -->

```json
{
  "error": {
    "code": "not_found",
    "message": "Post not found."
  }
}
```

Likes and unlikes share a limit of 300 an hour, and there can be 120 new comments, 20
reports, and 100 blocks and unblocks an hour. An account can ask 40 people an hour and 100
a day to be friends; asking the same person again is not one more, and accepting is not
asking. The website counts towards the same limits. `error.message` is a sentence to show.

Unknown parameters are ignored. A list with nothing in it is a 200 with an empty
`items`. The routes below list only errors that need an explanation.

An edit of a comment counts as a new comment towards the limit. It can also answer 409
`version_conflict`: see [editing](#patch-apiv1postspostidcommentscommentid-tier-1).

## Writing

The rules for every write are in [Sending a change](../api-v1.md#sending-a-change) and
[Retrying safely](../api-v1.md#retrying-safely). Which writes here need the
`Idempotency-Key` header:

| Write                                                             | Key                                                               |
| ----------------------------------------------------------------- | ----------------------------------------------------------------- |
| Add or edit a comment                                             | **Needed**                                                        |
| Send, accept, decline or cancel a friend request; remove a friend | **Needed**, so that a late retry can not undo what happened since |
| Block or unblock someone                                          | **Needed**, for the same reason                                   |
| Send a report                                                     | **Needed**                                                        |
| Like or unlike a post or a comment                                | Not needed: it sets a state. Liking twice is one like             |
| Delete a comment                                                  | Not needed: one that is already gone is a success                 |
| Mark notifications as read                                        | Not needed: it sets a state                                       |

A key sent where none is needed is ignored. Without keys the order matters: when
someone taps the heart twice, send one request at a time, and after it only the state
they ended with.

The last write wins. Only [editing a comment](#patch-apiv1postspostidcommentscommentid-tier-1)
can take a `version`.

## Posts

The Feed, a single post and a profile all use the same post object.

| Field          | Type         | Null | Meaning                                                                                  |
| -------------- | ------------ | ---- | ---------------------------------------------------------------------------------------- |
| `id`           | text         | no   | The `postId` in the addresses below. It can hold `:`, so percent-encode it in an address |
| `type`         | text         | no   | What kind of post this is. Decides the shape of `content`                                |
| `author`       | person       | no   |                                                                                          |
| `isOwn`        | true/false   | no   | The account's own post                                                                   |
| `day`          | day          | yes  | The day to show it under. `null` only for a workout without a start time                 |
| `postedAt`     | time         | yes  | Orders posts within a day. `null` when `day` is                                          |
| `likeCount`    | whole number | no   |                                                                                          |
| `commentCount` | whole number | no   |                                                                                          |
| `isLiked`      | true/false   | no   | The account likes it                                                                     |
| `content`      | object       | no   | Depends on `type`                                                                        |

**A `type` the app does not know: leave the post out**, without an error, and go on
with the rest of the page. New kinds of post will appear, and `content` can then have
any shape, so read `type` before `content`. An unknown value inside a known type, such
as a new `sport` or `event`, is not a reason to leave the post out: show the post
without that detail.

**Show a time of day only for `workout` and `music`.** For the others `postedAt` is
when it was written down, not when it happened.

### `type: "workout"`

| Field                           | Type         | Null | Unit and meaning                                                                                                                                         |
| ------------------------------- | ------------ | ---- | -------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `content.workoutId`             | text         | no   | For [`/fitness/workouts/{id}`](fitness.md), which answers only when `isOwn` is `true`                                                                    |
| `content.title`                 | text         | yes  |                                                                                                                                                          |
| `content.sport`                 | text         | no   | `run`, `ride`, `walk`, `hike`, `strength` or `other`                                                                                                     |
| `content.source`                | text         | no   | `manual` (logged in Kamille), `hevy`, `strava` or another service                                                                                        |
| `content.startedAt`             | time         | yes  |                                                                                                                                                          |
| `content.durationSeconds`       | whole number | yes  | Seconds                                                                                                                                                  |
| `content.distanceMeters`        | whole number | yes  | Meters                                                                                                                                                   |
| `content.elevationGainMeters`   | whole number | yes  | Meters climbed                                                                                                                                           |
| `content.routePolyline`         | text         | yes  | The route, in Google's encoded polyline format with 5 decimals                                                                                           |
| `content.whoop`                 | object       | yes  | Whoop's numbers for that day, [the day the person woke up](health.md#what-a-day-is). Only on the account's own workouts; always `null` on someone else's |
| `content.whoop.recoveryPercent` | whole number | yes  | 0 to 100                                                                                                                                                 |
| `content.whoop.strain`          | number       | yes  | 0 to 21                                                                                                                                                  |

**This is all that other people can see of a workout.** Exercises and sets, notes,
heart rate, calories and photos are only for its owner, in the app and on the website.
A friend's connected AI apps get no more than this either.
So a friend's workout opens on this post and its comments, and an own workout can open
on `/fitness/workouts/{id}`.

### `type: "book"`

| Field                       | Type       | Null | Meaning                                      |
| --------------------------- | ---------- | ---- | -------------------------------------------- |
| `content.event`             | text       | no   | `started` or `finished`                      |
| `content.title`             | text       | no   |                                              |
| `content.authors`           | text       | yes  | Names with commas between them               |
| `content.coverUrl`          | text       | yes  | See picture addresses. About 2:3             |
| `content.coverId`           | text       | yes  | [What to keep it by](media.md#pictures)      |
| `content.rating`            | number     | yes  | Stars, 0.5 to 5. Only for `finished`         |
| `content.review`            | text       | yes  | Can have several lines. Only for `finished`  |
| `content.reviewHasSpoilers` | true/false | no   | Hide the review until the reader asks for it |

### `type: "watch"`

A film, or a TV show.

| Field                  | Type         | Null | Meaning                                                                                                 |
| ---------------------- | ------------ | ---- | ------------------------------------------------------------------------------------------------------- |
| `content.event`        | text         | no   | `watched`: a film, show or season in the diary. `episodes`: the episodes of one show watched on one day |
| `content.kind`         | text         | no   | `movie` or `tv`                                                                                         |
| `content.title`        | text         | no   |                                                                                                         |
| `content.year`         | whole number | yes  |                                                                                                         |
| `content.posterUrl`    | text         | yes  | From TMDB, 2:3. TMDB asks apps that use its pictures to credit it                                       |
| `content.posterId`     | text         | yes  | [What to keep it by](media.md#pictures)                                                                 |
| `content.seasonNumber` | whole number | yes  | The season, for `watched` when the diary names one. 0 is the specials                                   |
| `content.episodeCount` | whole number | yes  | Only for `episodes`                                                                                     |
| `content.episodeLabel` | text         | yes  | Such as `S2 E1–E5`. Only for `episodes`                                                                 |
| `content.rating`       | number       | yes  | Stars, 0.5 to 5                                                                                         |
| `content.isFavorite`   | true/false   | no   | The author marked the title with a heart. Not the same as a like on the post                            |
| `content.isRewatch`    | true/false   | no   |                                                                                                         |
| `content.review`       | text         | yes  | Can have several lines                                                                                  |

### `type: "music"`

Songs the author added on one day to one of their public Spotify playlists, or to
their Liked Songs.

| Field                         | Type         | Null | Meaning                                                      |
| ----------------------------- | ------------ | ---- | ------------------------------------------------------------ |
| `content.event`               | text         | no   | `playlist_songs_added` or `songs_liked`                      |
| `content.playlist.name`       | text         | no   | `Liked Songs` for `songs_liked`                              |
| `content.playlist.spotifyUrl` | text         | no   |                                                              |
| `content.playlist.imageUrl`   | text         | yes  |                                                              |
| `content.songCount`           | whole number | no   | All songs added that day, also those not in `songs`          |
| `content.songs`               | list         | no   | Newest first, at least 1 and at most 50                      |
| `content.songs[].title`       | text         | no   |                                                              |
| `content.songs[].spotifyUrl`  | text         | no   |                                                              |
| `content.songs[].imageUrl`    | text         | yes  | The album's picture                                          |
| `content.songs[].album`       | object       | yes  | `name` and `spotifyUrl`, both text and never `null`          |
| `content.songs[].artists`     | list         | no   | Each has `name` and `spotifyUrl`, both text and never `null` |
| `content.songs[].addedAt`     | time         | no   |                                                              |
| `content.songs[].expiresAt`   | time         | no   | See below                                                    |
| `content.expiresAt`           | time         | no   | See below                                                    |

Spotify's terms come with this content:

- Remove a song at its `expiresAt`, and the whole post at `content.expiresAt` or when
  no song is left, also from a cache and from a screen that stays open.
- Show names as they are, link them to Spotify, and put the Spotify logo and a link to
  Spotify on the post.
- Show pictures uncropped with nothing on top.
- Do not send any of it to an AI model.

### `type: "github_week"`

A finished week, Monday to Sunday, of work on GitHub. Totals only: names of
repositories and pull requests are never sent.

| Field                               | Type         | Null | Meaning    |
| ----------------------------------- | ------------ | ---- | ---------- |
| `content.startDate`                 | day          | no   | The Monday |
| `content.endDate`                   | day          | no   | The Sunday |
| `content.totals.commits`            | whole number | no   |            |
| `content.totals.pullRequestsOpened` | whole number | no   |            |
| `content.totals.pullRequestsMerged` | whole number | no   |            |
| `content.totals.reviews`            | whole number | no   |            |
| `content.totals.comments`           | whole number | no   |            |
| `content.totals.issuesOpened`       | whole number | no   |            |

Leave out the totals that are 0.

### `GET /api/v1/feed?limit=&cursor=&timeZone=` (Tier 1)

Posts by the account and its friends, all kinds in one list, newest first. Those five
kinds are all there are today: food, weight, tasks and the day's Whoop numbers are
never posted.

<!-- example: feed -->

```json
{
  "items": [
    {
      "id": "workout:d18c0a47-52e9-4b36-8f7d-3c6b9e20a511",
      "type": "workout",
      "author": {
        "id": "3f9d2b60-7c14-4e85-a2d9-61b0c8f7e412",
        "username": "samrivera",
        "displayName": "Sam Rivera",
        "avatarUrl": "https://storage.example/users/sam/avatar-small.webp?signature=..."
      },
      "isOwn": true,
      "day": "2026-12-21",
      "postedAt": "2026-12-21T17:05:00.000Z",
      "likeCount": 1,
      "commentCount": 1,
      "isLiked": false,
      "content": {
        "workoutId": "d18c0a47-52e9-4b36-8f7d-3c6b9e20a511",
        "title": "Evening run",
        "sport": "run",
        "source": "manual",
        "startedAt": "2026-12-21T17:05:00.000Z",
        "durationSeconds": 1630,
        "distanceMeters": 5210,
        "elevationGainMeters": 34,
        "routePolyline": null,
        "whoop": {
          "recoveryPercent": 71,
          "strain": 13.4
        }
      }
    },
    {
      "id": "spotify-playlist:0d3c9f52-3d0e-4b7c-8f55-0d2f6a1b9c11",
      "type": "music",
      "author": {
        "id": "8a46e1f3-0d5b-4c97-b3e8-9f2071d6c5ba",
        "username": "alexk",
        "displayName": "Alex Kim",
        "avatarUrl": "https://storage.example/users/alexk/avatar-small.webp?signature=..."
      },
      "isOwn": false,
      "day": "2026-12-21",
      "postedAt": "2026-12-21T08:12:40.000Z",
      "likeCount": 0,
      "commentCount": 0,
      "isLiked": false,
      "content": {
        "event": "playlist_songs_added",
        "playlist": {
          "name": "Winter miles",
          "spotifyUrl": "https://open.spotify.com/playlist/examplePlaylist",
          "imageUrl": "https://i.scdn.co/image/example-playlist"
        },
        "songCount": 1,
        "songs": [
          {
            "title": "First Light",
            "spotifyUrl": "https://open.spotify.com/track/exampleFirstLight",
            "imageUrl": "https://i.scdn.co/image/example-album",
            "album": {
              "name": "North",
              "spotifyUrl": "https://open.spotify.com/album/exampleAlbum"
            },
            "artists": [
              {
                "name": "The Fjords",
                "spotifyUrl": "https://open.spotify.com/artist/exampleArtist"
              }
            ],
            "addedAt": "2026-12-21T08:12:40.000Z",
            "expiresAt": "2026-12-28T08:30:00.000Z"
          }
        ],
        "expiresAt": "2026-12-28T08:30:00.000Z"
      }
    },
    {
      "id": "github-week:5a0d6c1b-7e3f-4a58-9b21-c4d7e8f90a12:2026-12-14",
      "type": "github_week",
      "author": {
        "id": "8a46e1f3-0d5b-4c97-b3e8-9f2071d6c5ba",
        "username": "alexk",
        "displayName": "Alex Kim",
        "avatarUrl": "https://storage.example/users/alexk/avatar-small.webp?signature=..."
      },
      "isOwn": false,
      "day": "2026-12-20",
      "postedAt": "2026-12-20T22:59:59.999Z",
      "likeCount": 0,
      "commentCount": 0,
      "isLiked": false,
      "content": {
        "startDate": "2026-12-14",
        "endDate": "2026-12-20",
        "totals": {
          "commits": 31,
          "pullRequestsOpened": 6,
          "pullRequestsMerged": 5,
          "reviews": 4,
          "comments": 0,
          "issuesOpened": 0
        }
      }
    },
    {
      "id": "book:9e2b7c44-1f6d-4e0a-8c39-7a5b3d2e1f08:finished",
      "type": "book",
      "author": {
        "id": "8a46e1f3-0d5b-4c97-b3e8-9f2071d6c5ba",
        "username": "alexk",
        "displayName": "Alex Kim",
        "avatarUrl": "https://storage.example/users/alexk/avatar-small.webp?signature=..."
      },
      "isOwn": false,
      "day": "2026-12-20",
      "postedAt": "2026-12-20T20:41:03.512Z",
      "likeCount": 0,
      "commentCount": 0,
      "isLiked": false,
      "content": {
        "event": "finished",
        "title": "The Dispossessed",
        "authors": "Ursula K. Le Guin",
        "coverUrl": "https://covers.example/dispossessed.jpg",
        "coverId": "0b2fd306e5aecf494938c688a11095a1",
        "rating": 4.5,
        "review": "Slow start, then I could not stop.",
        "reviewHasSpoilers": false
      }
    },
    {
      "id": "workout:0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d",
      "type": "workout",
      "author": {
        "id": "3f9d2b60-7c14-4e85-a2d9-61b0c8f7e412",
        "username": "samrivera",
        "displayName": "Sam Rivera",
        "avatarUrl": "https://storage.example/users/sam/avatar-small.webp?signature=..."
      },
      "isOwn": true,
      "day": "2026-12-20",
      "postedAt": "2026-12-20T10:00:00.000Z",
      "likeCount": 0,
      "commentCount": 0,
      "isLiked": false,
      "content": {
        "workoutId": "0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d",
        "title": "Pull",
        "sport": "strength",
        "source": "manual",
        "startedAt": "2026-12-20T10:00:00.000Z",
        "durationSeconds": null,
        "distanceMeters": null,
        "elevationGainMeters": null,
        "routePolyline": null,
        "whoop": {
          "recoveryPercent": 62,
          "strain": 11.2
        }
      }
    },
    {
      "id": "watch-episodes:3c8f1a7d-0b5e-4d92-a6c4-e1f2a3b4c5d6:2026-12-19",
      "type": "watch",
      "author": {
        "id": "8a46e1f3-0d5b-4c97-b3e8-9f2071d6c5ba",
        "username": "alexk",
        "displayName": "Alex Kim",
        "avatarUrl": "https://storage.example/users/alexk/avatar-small.webp?signature=..."
      },
      "isOwn": false,
      "day": "2026-12-19",
      "postedAt": "2026-12-19T22:05:17.204Z",
      "likeCount": 0,
      "commentCount": 0,
      "isLiked": false,
      "content": {
        "event": "episodes",
        "kind": "tv",
        "title": "Severance",
        "year": 2022,
        "posterUrl": "https://image.tmdb.org/t/p/w342/example.jpg",
        "posterId": "example.jpg",
        "seasonNumber": null,
        "episodeCount": 3,
        "episodeLabel": "S2 E1–E3",
        "rating": null,
        "isFavorite": false,
        "isRewatch": false,
        "review": null
      }
    }
  ],
  "nextCursor": "eyJzIjoiMjAyNi0xMi0yMCAxMDowMDowMC4wMDAwMDAiLCJjIjoiMjAyNi0xMi0yMSAxODowMDowMC4wMDAwMDAiLCJpIjoiMGExYjJjM2QtNGU1Zi00YTZiLThjN2QtOWUwZjFhMmIzYzRkIiwiYiI6IjIwMjYtMTItMTkiLCJlIjpmYWxzZSwidyI6ZmFsc2V9"
}
```

- **Sort what is loaded; do not only append.** Order all loaded posts by `day`, newest
  first, then by `postedAt`, newest first. Posts without a `day` go last. A new page can
  hold a post that belongs up to two days above the end of the previous page.
- **`limit` counts workouts.** The other kinds come on top, so a page can be longer:
  usually by up to 40, more when there was a lot on one day.
- Keep posts by `id`. When one arrives again, the newer copy replaces the older.
- An own workout is in the list whatever its visibility; an own book or title too.

422 when `cursor` is not a `nextCursor` of the Feed.

### `GET /api/v1/posts/{postId}?timeZone=` (Tier 1)

One post, as the account may see it now: for a notification, and to refresh a post that
is open. The answer is the post object itself.

<!-- example: post -->

```json
{
  "id": "workout:4f1e2d3c-5b6a-4798-8a9b-0c1d2e3f4a5b",
  "type": "workout",
  "author": {
    "id": "8a46e1f3-0d5b-4c97-b3e8-9f2071d6c5ba",
    "username": "alexk",
    "displayName": "Alex Kim",
    "avatarUrl": "https://storage.example/users/alexk/avatar-small.webp?signature=..."
  },
  "isOwn": false,
  "day": "2026-12-18",
  "postedAt": "2026-12-18T06:45:00.000Z",
  "likeCount": 1,
  "commentCount": 2,
  "isLiked": true,
  "content": {
    "workoutId": "4f1e2d3c-5b6a-4798-8a9b-0c1d2e3f4a5b",
    "title": "Push",
    "sport": "strength",
    "source": "hevy",
    "startedAt": "2026-12-18T06:45:00.000Z",
    "durationSeconds": 3604,
    "distanceMeters": null,
    "elevationGainMeters": null,
    "routePolyline": null,
    "whoop": null
  }
}
```

It also answers for a workout on a public profile, whose owner need not be a friend.
404 when the post is gone, was made private, or has expired (`music`).

## Likes

### `PUT /api/v1/posts/{postId}/like` (Tier 1)

### `DELETE /api/v1/posts/{postId}/like` (Tier 1)

No body. Both answer with the state after the change. A new like tells the author.
Who else likes a post is not shown anywhere.

<!-- example: like -->

```json
{ "isLiked": true, "likeCount": 1 }
```

| Field       | Type         | Null | Meaning                                    |
| ----------- | ------------ | ---- | ------------------------------------------ |
| `isLiked`   | true/false   | no   | `true` after `PUT`, `false` after `DELETE` |
| `likeCount` | whole number | no   | Everyone's likes, without blocked people's |

## Comments

Everyone who can see a post can read its comments and add one. The post's author can
not delete other people's comments.

| Field                | Type         | Null | Meaning                                                         |
| -------------------- | ------------ | ---- | --------------------------------------------------------------- |
| `id`                 | text         | no   |                                                                 |
| `author.id`          | text         | no   |                                                                 |
| `author.displayName` | text         | no   |                                                                 |
| `author.avatarUrl`   | text         | yes  | See picture addresses                                           |
| `isOwn`              | true/false   | no   | Only own comments can be edited or deleted                      |
| `body`               | text         | no   | Plain text. Can have several lines                              |
| `version`            | whole number | no   | For editing. Another `body` has another number, higher or lower |
| `createdAt`          | time         | no   |                                                                 |
| `likeCount`          | whole number | no   |                                                                 |
| `isLiked`            | true/false   | no   | The account likes it                                            |

The author has no `username` here, so a comment does not lead to a profile. The website
does not show it either.

### `GET /api/v1/posts/{postId}/comments?limit=&cursor=` (Tier 1)

Newest first. For the usual reading order, turn the list around on the screen.

<!-- example: comments -->

```json
{
  "items": [
    {
      "id": "a7d2c1e0-6b3f-4c58-9e1d-2f3a4b5c6d7e",
      "author": {
        "id": "3f9d2b60-7c14-4e85-a2d9-61b0c8f7e412",
        "displayName": "Sam Rivera",
        "avatarUrl": "https://storage.example/users/sam/avatar-small.webp?signature=..."
      },
      "isOwn": true,
      "body": "Strong! Same time on Friday?",
      "version": 147716045104297,
      "createdAt": "2026-12-18T09:02:11.480Z",
      "likeCount": 1,
      "isLiked": false
    }
  ],
  "nextCursor": "WyJjb21tZW50cyIsIjIwMjYtMTItMThUMDk6MDI6MTEuNDgwWiIsImE3ZDJjMWUwLTZiM2YtNGM1OC05ZTFkLTJmM2E0YjVjNmQ3ZSJd"
}
```

### `POST /api/v1/posts/{postId}/comments` (Tier 1)

Needs an `Idempotency-Key`.

<!-- example: comment-create-request -->

```json
{
  "id": "a7d2c1e0-6b3f-4c58-9e1d-2f3a4b5c6d7e",
  "body": "Strong! Same time on Friday?"
}
```

| Field  | Type | Null | Meaning                                                   |
| ------ | ---- | ---- | --------------------------------------------------------- |
| `id`   | text | no   | A new UUID                                                |
| `body` | text | no   | 1 to 2,000 characters, after spaces around it are removed |

**201** with the comment:

<!-- example: comment-create -->

```json
{
  "id": "a7d2c1e0-6b3f-4c58-9e1d-2f3a4b5c6d7e",
  "author": {
    "id": "3f9d2b60-7c14-4e85-a2d9-61b0c8f7e412",
    "displayName": "Sam Rivera",
    "avatarUrl": "https://storage.example/users/sam/avatar.webp?signature=..."
  },
  "isOwn": true,
  "body": "Strong! Same time on Friday?",
  "version": 147716045104297,
  "createdAt": "2026-12-18T09:02:11.480Z",
  "likeCount": 0,
  "isLiked": false
}
```

A repeat with the same key gets the comment as it is now, or 404 when it was deleted
since. The author of the post is told, once. Add 1 to the post's `commentCount` on the screen;
the next load of the post has the real number.

### `DELETE /api/v1/posts/{postId}/comments/{commentId}` (Tier 1)

**204** without a body, also when the comment was already gone. 403 for someone else's
comment, and 404 when the account may not see the post any more.

### `PUT /api/v1/posts/{postId}/comments/{commentId}/like` (Tier 1)

### `DELETE /api/v1/posts/{postId}/comments/{commentId}/like` (Tier 1)

No body. The answer has the same fields as for a like on a post, with the comment's
count. Nobody is told about it.

<!-- example: comment-like -->

```json
{ "isLiked": false, "likeCount": 1 }
```

404 when the comment is gone.

### `PATCH /api/v1/posts/{postId}/comments/{commentId}` (Tier 1)

Changes the text of an own comment. The website can not do this yet. Needs an
`Idempotency-Key`.

<!-- example: comment-edit-request -->

```json
{
  "body": "Strong! Same time on Saturday?",
  "version": 147716045104297
}
```

| Field     | Type         | Null | Meaning                                                                           |
| --------- | ------------ | ---- | --------------------------------------------------------------------------------- |
| `body`    | text         | no   | As for a new comment: 1 to 2,000 characters, after spaces around it are removed   |
| `version` | whole number | yes  | Optional. The `version` of the comment that was on the screen when the edit began |

**200** with the comment as it is now:

<!-- example: comment-edit -->

```json
{
  "id": "a7d2c1e0-6b3f-4c58-9e1d-2f3a4b5c6d7e",
  "author": {
    "id": "3f9d2b60-7c14-4e85-a2d9-61b0c8f7e412",
    "displayName": "Sam Rivera",
    "avatarUrl": "https://storage.example/users/sam/avatar.webp?signature=..."
  },
  "isOwn": true,
  "body": "Strong! Same time on Saturday?",
  "version": 78624187225781,
  "createdAt": "2026-12-18T09:02:11.480Z",
  "likeCount": 1,
  "isLiked": false
}
```

- **Only the text changes.** The comment keeps its likes, its `createdAt` and its place
  in the list.
- **Nobody is told again.** An email that was sent has the old text. The notification
  that is already there shows the new one.
- Nothing says that the comment was edited, here or on the website.

403 for someone else's comment, also on an own post. 404 when the comment is gone, or the
account may not see the post any more: after a friendship has ended, its comments there
can not be changed.

With a `version`, nothing is saved when the text was changed elsewhere since, and
`current` has the comment as it is now. A like does not change the `version`. **409**:

<!-- example: comment-version-conflict -->

```json
{
  "error": {
    "code": "version_conflict",
    "message": "This changed since you loaded it. Refresh and try again.",
    "current": {
      "id": "a7d2c1e0-6b3f-4c58-9e1d-2f3a4b5c6d7e",
      "author": {
        "id": "3f9d2b60-7c14-4e85-a2d9-61b0c8f7e412",
        "displayName": "Sam Rivera",
        "avatarUrl": "https://storage.example/users/sam/avatar.webp?signature=..."
      },
      "isOwn": true,
      "body": "Strong! Same time on Sunday?",
      "version": 142549973269923,
      "createdAt": "2026-12-18T09:02:11.480Z",
      "likeCount": 1,
      "isLiked": false
    }
  }
}
```

Show both texts and let the person choose, then send the edit with the new `version` and a
**new** key. The key is looked at first, so a retry of an edit that went through is never a
conflict.

## Notifications

### `GET /api/v1/notifications?limit=&cursor=` (Tier 1)

Newest first. They are kept for 90 days.

<!-- example: notifications -->

```json
{
  "items": [
    {
      "id": "e4b1f0a2-7c3d-4e5f-8a9b-1c2d3e4f5a6b",
      "type": "friend_request",
      "createdAt": "2026-12-22T07:31:09.120Z",
      "isRead": false,
      "actor": {
        "id": "e7b35c08-94af-4d12-8c6e-0a5d1f38b279",
        "username": "robinmoe",
        "displayName": "Robin Moe",
        "avatarUrl": null
      },
      "title": "Robin Moe sent you a friend request",
      "body": null,
      "target": {
        "type": "friend_requests"
      },
      "friendRequest": {
        "userId": "e7b35c08-94af-4d12-8c6e-0a5d1f38b279",
        "isPending": true
      },
      "webUrl": "https://kamille.app/dashboard/settings/social#friend-requests"
    },
    {
      "id": "d3a0e9b1-6b2c-4d4e-9f8a-0b1c2d3e4f5a",
      "type": "comment",
      "createdAt": "2026-12-21T19:44:52.007Z",
      "isRead": true,
      "actor": {
        "id": "8a46e1f3-0d5b-4c97-b3e8-9f2071d6c5ba",
        "username": "alexk",
        "displayName": "Alex Kim",
        "avatarUrl": "https://storage.example/users/alexk/avatar-small.webp?signature=..."
      },
      "title": "Alex Kim commented on your Evening run",
      "body": "That last kilometer!",
      "target": {
        "type": "post",
        "postId": "workout:d18c0a47-52e9-4b36-8f7d-3c6b9e20a511",
        "commentId": "f5c2d1b0-8a7e-4f6d-9c5b-4a3b2c1d0e9f"
      },
      "friendRequest": null,
      "webUrl": "https://kamille.app/dashboard/fitness/workouts/d18c0a47-52e9-4b36-8f7d-3c6b9e20a511"
    }
  ],
  "nextCursor": null,
  "unreadCount": 1
}
```

| Field                   | Type         | Null | Meaning                                                                                                                                                                |
| ----------------------- | ------------ | ---- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `items[].id`            | text         | no   |                                                                                                                                                                        |
| `items[].type`          | text         | no   | See below                                                                                                                                                              |
| `items[].createdAt`     | time         | no   |                                                                                                                                                                        |
| `items[].isRead`        | true/false   | no   |                                                                                                                                                                        |
| `items[].actor`         | person       | yes  | Who did it. `null` when it was not a person, or their account is gone                                                                                                  |
| `items[].title`         | text         | no   | The whole sentence in English, ready to show                                                                                                                           |
| `items[].body`          | text         | yes  | A second line, such as the start of the comment                                                                                                                        |
| `items[].target`        | object       | yes  | The screen it leads to. `null` when there is nothing to open                                                                                                           |
| `items[].friendRequest` | object       | yes  | Only for `friend_request`: `userId` (text) for the friend routes and `isPending` (true/false), never `null`. Offer Accept and Decline only while `isPending` is `true` |
| `items[].webUrl`        | text         | yes  | The matching page on the website, for a target the app has no screen for                                                                                               |
| `nextCursor`            | text         | yes  |                                                                                                                                                                        |
| `unreadCount`           | whole number | no   | Of all notifications, not only this page                                                                                                                               |

| `type`             | When                                                                                                    | `target.type`                   |
| ------------------ | ------------------------------------------------------------------------------------------------------- | ------------------------------- |
| `like`             | Someone liked the account's post                                                                        | `post`                          |
| `comment`          | Someone commented on the account's post                                                                 | `post`                          |
| `friend_request`   | Someone sent a friend request                                                                           | `friend_requests`               |
| `friend_accepted`  | Someone accepted the account's request                                                                  | `profile`, or `null`            |
| `sync_failed`      | A connected service did not sync                                                                        | `connected_service`             |
| `reconnect_needed` | A connected service must be signed in to again                                                          | `connected_service`             |
| `import_finished`  | A Goodreads, StoryGraph or Letterboxd import ended                                                      | `books` or `movies`             |
| `check_in_ready`   | The weekly nutrition check-in waits, or was decided                                                     | `nutrition_check_in`            |
| `moderation`       | An admin removed a comment of the account's, made a post of it private, or let it share that post again | `post`, or `null` for a comment |

An unknown notification `type` is different from an unknown post: **show it** with its
`title` and `body`.

| `target.type`        | Other fields                                                                                                   | Opens                                |
| -------------------- | -------------------------------------------------------------------------------------------------------------- | ------------------------------------ |
| `post`               | `postId` (text), and `commentId` (text or `null`), the comment to scroll to. The comment can have been deleted | The post                             |
| `profile`            | `username` (text)                                                                                              | The profile                          |
| `friend_requests`    |                                                                                                                | The list of requests                 |
| `connected_service`  | `service` (text), such as `strava` or `hevy`                                                                   | The settings of that service         |
| `books`, `movies`    |                                                                                                                | The Books, or the Movies & TV screen |
| `nutrition_check_in` |                                                                                                                | The weekly check-in                  |

For a `target.type` the app does not know or has no screen for, open `webUrl`.

- A notification about something that is gone, or that the account may no longer see, is
  left out. If it was unread, loading its page marks it as read.
- What the website's bell says about Google Calendar is not here, not counted as unread and not
  pushed: the calendar stays on the website. Marking all as read here leaves it unread there.
- The same event can come back: when someone likes a post again, the old notification
  gets a new `createdAt` and is unread again, with the same `id`.
- Answering a friend request removes its notification. Load the list again afterwards.
- What comes in here is also [pushed to the iPhone](push.md), and reading it lowers the number on
  the app's icon.

### `GET /api/v1/notifications/unread-count` (Tier 1)

<!-- example: unread-count -->

```json
{
  "unreadCount": 1
}
```

A whole number, never `null`. It can include notifications the list then leaves out, so
it can go down when the list is loaded. Ask for it when the app comes to the front, not
in a loop.

### `POST /api/v1/notifications/read` (Tier 1)

One or some:

<!-- example: notifications-read-request -->

```json
{ "ids": ["e4b1f0a2-7c3d-4e5f-8a9b-1c2d3e4f5a6b"] }
```

All, also those the app has not loaded:

<!-- example: notifications-read-all-request -->

```json
{ "all": true }
```

Send one of the two: `ids` with 1 to 100 ids, or `all` as `true`. Ids that do not exist
or belong to someone else are skipped. The answer is the same as for
[`unread-count`](#get-apiv1notificationsunread-count-tier-1). A notification can not be
marked as unread.

<!-- example: notifications-read -->

```json
{ "unreadCount": 0 }
```

## Profiles

`{username}` is a username, or `me` for the account itself. `me` also works for an
account without a username, and nobody can be called `me`. Capitals make no difference: new
usernames have none, but an old one can, and is sent as it is stored.

### `GET /api/v1/profiles/{username}` (Tier 1)

<!-- example: profile -->

```json
{
  "user": {
    "id": "8a46e1f3-0d5b-4c97-b3e8-9f2071d6c5ba",
    "username": "alexk",
    "displayName": "Alex Kim",
    "avatarUrl": "https://storage.example/users/alexk/avatar-small.webp?signature=...",
    "largeAvatarUrl": "https://storage.example/users/alexk/avatar-medium.webp?signature=..."
  },
  "relationship": "friends",
  "visibility": "public",
  "canViewPosts": true,
  "bio": "Runs slowly, reads fast.",
  "location": "Bergen",
  "website": "https://alexkim.example",
  "friendCount": 2,
  "github": {
    "thisWeek": {
      "commits": 2,
      "pullRequestsOpened": 0,
      "pullRequestsMerged": 0,
      "reviews": 0,
      "comments": 0,
      "issuesOpened": 0
    },
    "contributionsLast30Days": 49
  },
  "shareUrl": "https://kamille.app/u/alexk"
}
```

| Field                            | Type         | Null | Meaning                                                                                                                                |
| -------------------------------- | ------------ | ---- | -------------------------------------------------------------------------------------------------------------------------------------- |
| `user`                           | person       | no   | With one more field, `largeAvatarUrl` (text or `null`): the same picture, 256 pixels wide                                              |
| `relationship`                   | text         | no   | See shared values                                                                                                                      |
| `visibility`                     | text         | no   | `public`: anyone can see their public workouts. `friends`: only friends see any                                                        |
| `canViewPosts`                   | true/false   | no   | Whether the profile's `/posts` answers for this account                                                                                |
| `bio`, `location`, `website`     | text         | yes  | `website` starts with `http://` or `https://`. On a `friends` profile only its owner gets these; friends get `null`, as on the website |
| `friendCount`                    | whole number | no   |                                                                                                                                        |
| `github`                         | object       | yes  | Only for the owner and friends, while the owner shares it and there was any work in the last 30 days or this week                      |
| `github.thisWeek`                | object       | no   | From Monday until now. The same six whole numbers as `totals` of a `github_week` post, never `null`                                    |
| `github.contributionsLast30Days` | whole number | no   | Everything added up                                                                                                                    |
| `shareUrl`                       | text         | yes  | The profile's page on the website. `null` without a username                                                                           |

What each viewer gets:

| Viewer                         | Bio, location, website     | Workouts in `/posts`                                | GitHub       |
| ------------------------------ | -------------------------- | --------------------------------------------------- | ------------ |
| The owner                      | Yes                        | All, also private ones and those from Strava        | While shared |
| A friend                       | Only on a `public` profile | Public and friends-only ones, never Strava or Whoop | While shared |
| Anyone else, `public` profile  | Yes                        | Public ones, never Strava or Whoop                  | No           |
| Anyone else, `friends` profile | No                         | None: `canViewPosts` is `false`                     | No           |

404 when nobody has that username.

### `GET /api/v1/profiles/{username}/posts?limit=&cursor=&timeZone=` (Tier 1)

The posts on the profile, newest first, with older ones on the next pages. Today a
profile shows only workouts, as on the website. Skip a `type` the app does not know,
here too. Load it at the same time as the profile.

The answer is `{ "items": [...], "nextCursor": ... }` with
[posts](#posts). Here pages follow each other exactly, and `limit` counts posts.
Workouts without a start time come first in the list; show them last.

<!-- example: profile-posts -->

```json
{
  "items": [
    {
      "id": "workout:4f1e2d3c-5b6a-4798-8a9b-0c1d2e3f4a5b",
      "type": "workout",
      "author": {
        "id": "8a46e1f3-0d5b-4c97-b3e8-9f2071d6c5ba",
        "username": "alexk",
        "displayName": "Alex Kim",
        "avatarUrl": "https://storage.example/users/alexk/avatar-small.webp?signature=..."
      },
      "isOwn": false,
      "day": "2026-12-18",
      "postedAt": "2026-12-18T06:45:00.000Z",
      "likeCount": 1,
      "commentCount": 2,
      "isLiked": true,
      "content": {
        "workoutId": "4f1e2d3c-5b6a-4798-8a9b-0c1d2e3f4a5b",
        "title": "Push",
        "sport": "strength",
        "source": "hevy",
        "startedAt": "2026-12-18T06:45:00.000Z",
        "durationSeconds": 3604,
        "distanceMeters": null,
        "elevationGainMeters": null,
        "routePolyline": null,
        "whoop": null
      }
    }
  ],
  "nextCursor": null
}
```

403 `forbidden` when `canViewPosts` is `false`. 404 when nobody has that username.

### `GET /api/v1/profiles/{username}/friends?limit=&cursor=` (Tier 1)

The friends of the account or of one of its friends, newest friendship first. `me` is the
account's own.

<!-- example: profile-friends -->

```json
{
  "items": [
    {
      "user": {
        "id": "e7b35c08-94af-4d12-8c6e-0a5d1f38b279",
        "username": "robinmoe",
        "displayName": "Robin Moe",
        "avatarUrl": null
      },
      "relationship": "request_received"
    },
    {
      "user": {
        "id": "3f9d2b60-7c14-4e85-a2d9-61b0c8f7e412",
        "username": "samrivera",
        "displayName": "Sam Rivera",
        "avatarUrl": "https://storage.example/users/sam/avatar-small.webp?signature=..."
      },
      "relationship": "self"
    }
  ],
  "nextCursor": null,
  "totalCount": 2
}
```

| Field                  | Type         | Null | Meaning                                                                                                                     |
| ---------------------- | ------------ | ---- | --------------------------------------------------------------------------------------------------------------------------- |
| `items[].user`         | person       | no   | Also people whose profile is only for friends, as in the search. `avatarUrl` is `null` when it is not shown to this account |
| `items[].relationship` | text         | no   | How the **signed-in account** stands with them. The account is in the lists of its friends, as `self`                       |
| `totalCount`           | whole number | no   | Everyone in this list, on any page                                                                                          |

**Only that person and their friends can load it**, whatever the profile's `visibility`.
Everyone else gets 404, the same as for a username that does not exist, so offer the list
only when `relationship` on the profile is `self` or `friends`. The answer does not say
since when two people are friends.

When friendships begin or end between two pages, someone can come twice or be left out:
ignore an `id` that is already on the screen, and load the list again when it is pulled
down.

## Friends

These routes take the person's `id`, not their username, and never the id of a request.

### `GET /api/v1/friends?limit=&cursor=` (Tier 1)

Newest friendship first.

<!-- example: friends -->

```json
{
  "items": [
    {
      "user": {
        "id": "8a46e1f3-0d5b-4c97-b3e8-9f2071d6c5ba",
        "username": "alexk",
        "displayName": "Alex Kim",
        "avatarUrl": "https://storage.example/users/alexk/avatar-small.webp?signature=..."
      },
      "friendsSince": "2026-12-15T12:20:33.018Z"
    }
  ],
  "nextCursor": null,
  "totalCount": 1
}
```

| Field                  | Type         | Null | Meaning                  |
| ---------------------- | ------------ | ---- | ------------------------ |
| `items[].user`         | person       | no   |                          |
| `items[].friendsSince` | time         | no   |                          |
| `totalCount`           | whole number | no   | All friends, on any page |

### `GET /api/v1/friend-requests?direction=&limit=&cursor=` (Tier 1)

Requests that wait for an answer, newest first. `direction` is `received` or `sent`;
without it both come in one list.

<!-- example: friend-requests -->

```json
{
  "items": [
    {
      "direction": "received",
      "user": {
        "id": "e7b35c08-94af-4d12-8c6e-0a5d1f38b279",
        "username": "robinmoe",
        "displayName": "Robin Moe",
        "avatarUrl": null
      },
      "createdAt": "2026-12-22T07:31:08.990Z"
    }
  ],
  "nextCursor": null
}
```

| Field               | Type   | Null | Meaning                                                       |
| ------------------- | ------ | ---- | ------------------------------------------------------------- |
| `items[].direction` | text   | no   | `received`: they asked the account. `sent`: the account asked |
| `items[].user`      | person | no   | The other person                                              |
| `items[].createdAt` | time   | no   |                                                               |

### Changing a friendship (Tier 1)

No body, and all five need an `Idempotency-Key`. **200** with the relationship as it is
afterwards, for `DELETE` too. Show that, not the one the app expected: the other person
may have acted in the meantime.

<!-- example: friend-action -->

```json
{ "relationship": "request_sent" }
```

| Route                                           | Does                                                                                                                                                                                                            | Answers                                                              |
| ----------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------- |
| `PUT /api/v1/friend-requests/{userId}`          | Sends a request, and tells them in Kamille and perhaps by email (only the first 20 an hour and 40 a day are emailed). If they had already asked, it accepts theirs. No effect while one waits, or among friends | `request_sent` or `friends`                                          |
| `POST /api/v1/friend-requests/{userId}/accept`  | Accepts their request and tells them                                                                                                                                                                            | `friends`, also when they already were. 404 when there is no request |
| `POST /api/v1/friend-requests/{userId}/decline` | Declines their request. They are not told                                                                                                                                                                       | `none`, or what it is now when no request of theirs was waiting      |
| `POST /api/v1/friend-requests/{userId}/cancel`  | Takes the account's own request back                                                                                                                                                                            | `none`, or what it is now when no own request was waiting            |
| `DELETE /api/v1/friends/{userId}`               | Ends the friendship. Also removes a request that waits in either direction. They are not told                                                                                                                   | `none`                                                               |

404 when there is no such person. 422 with `path` `userId` for the account's own id.

Someone who declined can not be asked again for a week: 429, with a `message` to show. A request
sent within a day of taking one back answers `request_sent` and waits in their list, but does not
tell them.

After any of these, load the Feed, the friend lists and the notifications again.

## Finding people

### `GET /api/v1/people?q=` (Tier 1)

People whose username or name matches, best match first, also with small spelling
mistakes. Friends-only profiles are found too, so that they can be asked. The account
itself is left out, and so are people without a username.

`q` needs at least 2 characters, not counting an `@` in front; a shorter one gives
an empty list. Only the first 60 characters count. There are at most 8 results and no
pages: `nextCursor` is always `null`. Wait for a pause in the typing before asking:
after 100 searches in 10 minutes the answer is 429.

<!-- example: people -->

```json
{
  "items": [
    {
      "user": {
        "id": "8a46e1f3-0d5b-4c97-b3e8-9f2071d6c5ba",
        "username": "alexk",
        "displayName": "Alex Kim",
        "avatarUrl": "https://storage.example/users/alexk/avatar-small.webp?signature=..."
      },
      "relationship": "friends"
    }
  ],
  "nextCursor": null
}
```

`user` is a person whose `username` is not `null`, and `relationship` is as in the
shared values. Neither is `null`.

## Blocking and reporting

An app that shows what other people post has to offer both, for a person, a post and a
comment. The website has them in a menu on each.

### `PUT /api/v1/blocked-people/{userId}` (Tier 1)

### `DELETE /api/v1/blocked-people/{userId}` (Tier 1)

Block someone, or take the block back. No body, and both need an `Idempotency-Key`.
**200** with how it is afterwards:

<!-- example: block -->

```json
{
  "isBlocked": true
}
```

| Field       | Type       | Null | Meaning                                    |
| ----------- | ---------- | ---- | ------------------------------------------ |
| `isBlocked` | true/false | no   | Whether the account blocks this person now |

- Blocking ends the friendship and removes a request that waits in either direction. From
  then on neither of the two sees anything of the other: see
  [Who sees what](#who-sees-what). Notifications about the other are left out, and there
  are no new ones.
- **The other person is not told**, and nothing shows it to them. To the account, someone
  who blocked it is a person who does not exist, so blocking them back is a 404.
- Nothing is deleted. After unblocking, the comments, likes and notifications are there
  again, but the two are not friends: one has to ask the other.
- Blocking someone twice changes nothing. Unblocking someone who is not blocked answers
  `false`, whoever that is.

`PUT` answers 404 when there is no such person, and 422 with `path` `userId` for the
account's own id. After either, load the Feed, the friend lists, open comments and the
notifications again, and leave the profile of someone who was blocked.

### `GET /api/v1/blocked-people?limit=&cursor=` (Tier 1)

The people the account blocked, the latest first. It is the only place that shows them,
so it has to offer unblocking.

<!-- example: blocked-people -->

```json
{
  "items": [
    {
      "user": {
        "id": "c4d1f7a2-58e3-4b90-a6c1-2e9f0b7d3a85",
        "username": "kimberg",
        "displayName": "Kim Berg",
        "avatarUrl": null
      },
      "blockedAt": "2026-12-22T09:02:00.000Z"
    }
  ],
  "nextCursor": null
}
```

| Field               | Type   | Null | Meaning                                    |
| ------------------- | ------ | ---- | ------------------------------------------ |
| `items[].user`      | person | no   | Do not link to the profile: it answers 404 |
| `items[].blockedAt` | time   | no   |                                            |

### `POST /api/v1/reports` (Tier 1)

Tells the admins about a person, a post or a comment. Needs an `Idempotency-Key`.

<!-- example: report-request -->

```json
{
  "id": "7c1e5a90-3d42-4f86-9b0a-e6d2f8c4a137",
  "target": {
    "type": "comment",
    "postId": "workout:4f1e2d3c-5b6a-4798-8a9b-0c1d2e3f4a5b",
    "commentId": "0c9b8a7f-6e5d-4c3b-8a29-18f7e6d5c4b3"
  },
  "reason": "harassment",
  "note": "The third time this week.",
  "alsoBlock": true
}
```

| Field       | Type       | Null | Meaning                                                                                |
| ----------- | ---------- | ---- | -------------------------------------------------------------------------------------- |
| `id`        | text       | no   | A new UUID                                                                             |
| `target`    | object     | no   | What is reported. See below                                                            |
| `reason`    | text       | no   | One of the reasons below                                                               |
| `note`      | text       | yes  | What the person adds, at most 1,000 characters                                         |
| `alsoBlock` | true/false | no   | Also block whose it is, as `PUT /blocked-people` does. Offer it, and start with `true` |

| `target.type` | Other fields                           |
| ------------- | -------------------------------------- |
| `person`      | `userId` (text)                        |
| `post`        | `postId` (text)                        |
| `comment`     | `postId` (text) and `commentId` (text) |

| `reason`        | On the website                |
| --------------- | ----------------------------- |
| `spam`          | Spam                          |
| `harassment`    | Harassment or hate            |
| `sexual`        | Sexual content                |
| `violence`      | Violence or self-harm         |
| `impersonation` | Pretending to be someone else |
| `other`         | Something else                |

**201** for a new report:

<!-- example: report -->

```json
{
  "id": "7c1e5a90-3d42-4f86-9b0a-e6d2f8c4a137",
  "alreadyReported": false,
  "isBlocked": true
}
```

| Field             | Type       | Null | Meaning                                                                             |
| ----------------- | ---------- | ---- | ----------------------------------------------------------------------------------- |
| `id`              | text       | no   | The report                                                                          |
| `alreadyReported` | true/false | no   | `true`: the account reported this before, and an admin has not decided about it yet |
| `isBlocked`       | true/false | no   | Whether the account blocks this person now                                          |

Reporting the same thing again while the first report is open makes no new one: **200**
with `alreadyReported` `true` and the `id` of the first. Say that it was already reported.
`alsoBlock` counts all the same.

The report keeps what the account could see of it: the names and the bio of a person, the
text of a comment, or what a post is about, such as the title of a workout or the review of
a book. So changing or deleting it does not undo the report.

**Kamille's admins can see who sent a report.** Nobody else is told. Say so where the app
explains what a report does. The person is not told that they were reported. When an admin
removes the comment or makes the post private, its author gets a notification of the type
`moderation`. Such a post stays private until an admin lifts that: sharing it again is a 409
`hidden_by_admin` before.

404 when the account can not see the person, post or comment. That answer takes at least half
a second, so show that the report is being sent. 422 with `path` `target` for
something of the account's own.

## Home

### `GET /api/v1/home?timeZone=` (Tier 1)

The Home screen in one request: the current week with today in it, the number for the
bell, overdue tasks, and the workout in progress. All of it is the account's own.

<!-- example: home -->

```json
{
  "week": {
    "timeZone": "Europe/Oslo",
    "today": "2026-12-22",
    "startDate": "2026-12-19",
    "endDate": "2026-12-25",
    "isCurrent": true,
    "previousDate": "2026-12-14",
    "nextDate": null,
    "connections": {
      "strava": true,
      "hevy": false,
      "whoop": true
    },
    "summary": {
      "cardioCount": 1,
      "liftingCount": 1,
      "averageRecoveryPercent": 66.5,
      "nutrition": {
        "averageCaloriesKcal": 2310,
        "targetCaloriesKcal": 2400,
        "targetProteinGrams": 150
      },
      "tasks": {
        "completed": 7,
        "open": 3
      }
    },
    "days": [
      {
        "date": "2026-12-19",
        "isToday": false,
        "cardio": [],
        "lifting": [],
        "nutrition": {
          "isLogged": false,
          "status": "normal",
          "caloriesKcal": 0,
          "proteinGrams": 0,
          "targetCaloriesKcal": 2400,
          "targetProteinGrams": 150,
          "fluid": {
            "goalMl": 2500,
            "waterMl": 0,
            "drinksMl": 0,
            "totalMl": 0
          }
        },
        "whoop": null,
        "tasks": {
          "completed": 0,
          "open": 0
        }
      },
      {
        "date": "2026-12-20",
        "isToday": false,
        "cardio": [],
        "lifting": [
          {
            "workoutId": "0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d",
            "title": "Pull",
            "setCount": 2,
            "exerciseCount": 2,
            "volumeKg": 1340
          }
        ],
        "nutrition": {
          "isLogged": true,
          "status": "normal",
          "caloriesKcal": 2310,
          "proteinGrams": 148.5,
          "targetCaloriesKcal": 2400,
          "targetProteinGrams": 150,
          "fluid": {
            "goalMl": 2500,
            "waterMl": 1250,
            "drinksMl": 330,
            "totalMl": 1580
          }
        },
        "whoop": {
          "recoveryPercent": 62,
          "strain": 11.2,
          "stepCount": 7120,
          "sleepPerformancePercent": 81,
          "sleepSeconds": 25200,
          "burnedKcal": 2510
        },
        "tasks": {
          "completed": 3,
          "open": 0
        }
      },
      {
        "date": "2026-12-21",
        "isToday": false,
        "cardio": [
          {
            "workoutId": "d18c0a47-52e9-4b36-8f7d-3c6b9e20a511",
            "title": "Evening run",
            "sport": "run",
            "durationSeconds": 1630,
            "distanceMeters": 5210
          }
        ],
        "lifting": [],
        "nutrition": {
          "isLogged": true,
          "status": "incomplete",
          "caloriesKcal": 820,
          "proteinGrams": 41,
          "targetCaloriesKcal": 2400,
          "targetProteinGrams": 150,
          "fluid": {
            "goalMl": 2500,
            "waterMl": 0,
            "drinksMl": 0,
            "totalMl": 0
          }
        },
        "whoop": {
          "recoveryPercent": 71,
          "strain": 13.4,
          "stepCount": 11240,
          "sleepPerformancePercent": 88,
          "sleepSeconds": 27000,
          "burnedKcal": 2790
        },
        "tasks": {
          "completed": 4,
          "open": 0
        }
      },
      {
        "date": "2026-12-22",
        "isToday": true,
        "cardio": [],
        "lifting": [],
        "nutrition": {
          "isLogged": false,
          "status": "normal",
          "caloriesKcal": 0,
          "proteinGrams": 0,
          "targetCaloriesKcal": 2400,
          "targetProteinGrams": 150,
          "fluid": {
            "goalMl": 2500,
            "waterMl": 0,
            "drinksMl": 0,
            "totalMl": 0
          }
        },
        "whoop": null,
        "tasks": {
          "completed": 0,
          "open": 2
        }
      },
      {
        "date": "2026-12-23",
        "isToday": false,
        "cardio": [],
        "lifting": [],
        "nutrition": {
          "isLogged": false,
          "status": "normal",
          "caloriesKcal": 0,
          "proteinGrams": 0,
          "targetCaloriesKcal": 2400,
          "targetProteinGrams": 150,
          "fluid": {
            "goalMl": 2500,
            "waterMl": 0,
            "drinksMl": 0,
            "totalMl": 0
          }
        },
        "whoop": null,
        "tasks": {
          "completed": 0,
          "open": 1
        }
      },
      {
        "date": "2026-12-24",
        "isToday": false,
        "cardio": [],
        "lifting": [],
        "nutrition": {
          "isLogged": false,
          "status": "normal",
          "caloriesKcal": 0,
          "proteinGrams": 0,
          "targetCaloriesKcal": 2400,
          "targetProteinGrams": 150,
          "fluid": {
            "goalMl": 2500,
            "waterMl": 0,
            "drinksMl": 0,
            "totalMl": 0
          }
        },
        "whoop": null,
        "tasks": {
          "completed": 0,
          "open": 0
        }
      },
      {
        "date": "2026-12-25",
        "isToday": false,
        "cardio": [],
        "lifting": [],
        "nutrition": {
          "isLogged": false,
          "status": "normal",
          "caloriesKcal": 0,
          "proteinGrams": 0,
          "targetCaloriesKcal": 2400,
          "targetProteinGrams": 150,
          "fluid": {
            "goalMl": 2500,
            "waterMl": 0,
            "drinksMl": 0,
            "totalMl": 0
          }
        },
        "whoop": null,
        "tasks": {
          "completed": 0,
          "open": 0
        }
      }
    ]
  },
  "unreadNotificationCount": 1,
  "overdueTasks": {
    "count": 2,
    "items": [
      {
        "id": "b7e0c4d9-1f62-4a83-9d5e-6c08a3f7b214",
        "projectId": "5d8f2a17-3b9c-4e60-8a4d-f1c6e7b09358",
        "sectionId": null,
        "parentId": null,
        "title": "Renew the passport",
        "description": "",
        "priority": 1,
        "labels": [],
        "due": {
          "date": "2026-12-16",
          "time": null,
          "timeZone": null,
          "recurrence": null
        },
        "deadline": null,
        "duration": null,
        "order": 0,
        "dayOrder": -1,
        "isCompletable": true,
        "isCompleted": false,
        "completedAt": null,
        "subtaskCount": {
          "total": 0,
          "completed": 0
        },
        "commentCount": 0,
        "createdAt": "2026-12-14T18:20:00.000Z",
        "updatedAt": "2026-12-14T18:20:00.000Z",
        "version": 1
      },
      {
        "id": "c91a5f3e-84d7-4b06-a2c8-7e19d0b6f425",
        "projectId": "5d8f2a17-3b9c-4e60-8a4d-f1c6e7b09358",
        "sectionId": null,
        "parentId": null,
        "title": "Return the library books",
        "description": "",
        "priority": 4,
        "labels": [],
        "due": {
          "date": "2026-12-18",
          "time": null,
          "timeZone": null,
          "recurrence": null
        },
        "deadline": null,
        "duration": null,
        "order": 0,
        "dayOrder": -1,
        "isCompletable": true,
        "isCompleted": false,
        "completedAt": null,
        "subtaskCount": {
          "total": 0,
          "completed": 0
        },
        "commentCount": 0,
        "createdAt": "2026-12-14T18:20:00.000Z",
        "updatedAt": "2026-12-14T18:20:00.000Z",
        "version": 1
      }
    ]
  },
  "liveWorkout": {
    "id": "6c2e9b84-d0f7-4a35-b1c9-3e8a5f70d261",
    "title": "Legs",
    "startedAt": "2026-12-22T08:25:00.000Z"
  }
}
```

Beside `week`:

| Field                     | Type         | Null | Unit and meaning                                                                                                           |
| ------------------------- | ------------ | ---- | -------------------------------------------------------------------------------------------------------------------------- |
| `unreadNotificationCount` | whole number | no   | As in [`unread-count`](#get-apiv1notificationsunread-count-tier-1)                                                         |
| `overdueTasks.count`      | whole number | no   | Open tasks due before `week.today`, however long ago. The same as `counts.overdue` of `GET /api/v1/tasks/overview`         |
| `overdueTasks.items`      | list         | no   | The first 5 of them as whole [tasks](tasks.md#task), the oldest first. All of them: `overdue` of `GET /api/v1/tasks/today` |
| `liveWorkout`             | object       | yes  | The workout in progress, started here or on the website. `null` when there is none                                         |
| `liveWorkout.id`          | text         | no   | As in [`GET /api/v1/fitness/live-workout`](fitness.md#get-apiv1fitnesslive-workout). Ask that route to open the workout    |
| `liveWorkout.title`       | text         | no   |                                                                                                                            |
| `liveWorkout.startedAt`   | time         | no   |                                                                                                                            |

An overdue task whose day is one of the `days` is also in `tasks.open` of that day. The
website's dashboard has no overdue list; its Tasks page has the same one.

`week` is:

| Field                                                   | Type         | Null | Unit and meaning                                                                                                          |
| ------------------------------------------------------- | ------------ | ---- | ------------------------------------------------------------------------------------------------------------------------- |
| `timeZone`                                              | text         | no   | The zone used for every day here                                                                                          |
| `today`                                                 | day          | no   | Today in that zone, also when an earlier week is shown                                                                    |
| `startDate`, `endDate`                                  | day          | no   | The first and last of the 7 days                                                                                          |
| `isCurrent`                                             | true/false   | no   | The week with today in it                                                                                                 |
| `previousDate`                                          | day          | no   | Send as `date` to `/training-week` for the week before                                                                    |
| `nextDate`                                              | day          | yes  | The same for the week after. `null` for the current week                                                                  |
| `connections`                                           | object       | no   | `strava`, `hevy`, `whoop`: `true` while connected and working. When Whoop is `false`, the days have no Whoop numbers      |
| `summary.cardioCount`, `summary.liftingCount`           | whole number | no   | Workouts in these 7 days                                                                                                  |
| `summary.averageRecoveryPercent`                        | number       | yes  | Average of the days that have a recovery. Not rounded                                                                     |
| `summary.nutrition`                                     | object       | yes  | `null` when the account has not set up nutrition                                                                          |
| `summary.nutrition.averageCaloriesKcal`                 | whole number | yes  | Kilocalories a day, over logged days without the incomplete ones. A fasting day counts as 0                               |
| `summary.nutrition.targetCaloriesKcal`                  | whole number | yes  | Today's daily target. The same for every week                                                                             |
| `summary.nutrition.targetProteinGrams`                  | number       | yes  | Grams a day                                                                                                               |
| `summary.tasks`                                         | object       | no   | `completed` and `open` of all 7 days together                                                                             |
| `days`                                                  | list         | no   | Always 7, oldest first                                                                                                    |
| `days[].date`                                           | day          | no   |                                                                                                                           |
| `days[].isToday`                                        | true/false   | no   | True for one day of the current week. That day is what the "Today" card shows                                             |
| `days[].cardio`                                         | list         | no   | By start time                                                                                                             |
| `days[].cardio[].workoutId`                             | text         | no   | For `/fitness/workouts/{id}`                                                                                              |
| `days[].cardio[].title`                                 | text         | yes  |                                                                                                                           |
| `days[].cardio[].sport`                                 | text         | no   | As in a `workout` post                                                                                                    |
| `days[].cardio[].durationSeconds`                       | whole number | yes  | Seconds                                                                                                                   |
| `days[].cardio[].distanceMeters`                        | whole number | yes  | Meters                                                                                                                    |
| `days[].lifting`                                        | list         | no   | By start time                                                                                                             |
| `days[].lifting[].workoutId`                            | text         | no   | For `/fitness/workouts/{id}`                                                                                              |
| `days[].lifting[].title`                                | text         | yes  |                                                                                                                           |
| `days[].lifting[].setCount`                             | whole number | no   | Sets that are not warm-ups                                                                                                |
| `days[].lifting[].exerciseCount`                        | whole number | no   |                                                                                                                           |
| `days[].lifting[].volumeKg`                             | number       | no   | Kilograms: weight × reps, added up, without warm-ups. 0 if none                                                           |
| `days[].nutrition`                                      | object       | yes  | `null` when the account has not set up nutrition                                                                          |
| `days[].nutrition.isLogged`                             | true/false   | no   | Show the numbers only when `true`                                                                                         |
| `days[].nutrition.status`                               | text         | no   | `normal`, `fasting`, or `incomplete` (not everything was logged). For the last two, show the word instead of the calories |
| `days[].nutrition.caloriesKcal`                         | number       | no   | Kilocalories eaten                                                                                                        |
| `days[].nutrition.proteinGrams`                         | number       | no   | Grams                                                                                                                     |
| `days[].nutrition.targetCaloriesKcal`                   | whole number | yes  | Kilocalories to eat on that day. See [below](#targets-of-a-past-day). `null` without a plan                               |
| `days[].nutrition.targetProteinGrams`                   | number       | yes  | Grams to eat on that day                                                                                                  |
| `days[].nutrition.fluid`                                | object       | no   | What was drunk that day. Fluid does not make a day `isLogged`                                                             |
| `days[].nutrition.fluid.goalMl`                         | number       | no   | How much to drink in a day. The current goal, also on a past day                                                          |
| `days[].nutrition.fluid.waterMl`, `drinksMl`, `totalMl` | number       | no   | Water, other drinks, and both together, as in [Nutrition](nutrition.md)                                                   |
| `days[].whoop`                                          | object       | yes  | Whoop's numbers for [the day the person woke up](health.md#what-a-day-is). `null` when it has nothing for that day        |
| `days[].whoop.recoveryPercent`                          | whole number | yes  | 0 to 100                                                                                                                  |
| `days[].whoop.strain`                                   | number       | yes  | 0 to 21                                                                                                                   |
| `days[].whoop.stepCount`                                | whole number | yes  |                                                                                                                           |
| `days[].whoop.sleepPerformancePercent`                  | number       | yes  | 0 to 100. Show this for sleep, and `sleepSeconds` when it is `null`                                                       |
| `days[].whoop.sleepSeconds`                             | whole number | yes  | Seconds asleep, or in bed when Whoop does not know the time awake                                                         |
| `days[].whoop.burnedKcal`                               | whole number | yes  | Kilocalories burned, by Whoop's estimate                                                                                  |
| `days[].tasks.completed`                                | whole number | no   | Tasks done on that day                                                                                                    |
| `days[].tasks.open`                                     | whole number | no   | Tasks due on that day and not done                                                                                        |

- **The current week always has at least three days before today.** It starts on Monday
  or three days ago, whichever is earlier, so early in the week it can start on a
  Friday. Earlier weeks are Monday to Sunday, so the week before can repeat days that
  the current one already showed.
- Strava activities and manual runs, rides, walks and hikes are `cardio`. Hevy workouts
  and manual strength workouts are `lifting`. A manual workout with the sport `other`
  is in neither.
- A past day without workouts is a rest day.
- Google Calendar events are on the website's dashboard but not in this API.

#### Targets of a past day

Use the targets in `days[]` for the day that is shown. Today they are the same for every day,
past and future: those of the **current** plan. Kamille does not go back to the plan of that time,
and neither does the website, on the dashboard or on the Food page of a past day, nor
`GET /api/v1/nutrition/days/{date}`. An app that reads them from the day needs no change if
that ever becomes different.

#### What else the website's dashboard shows

| On the website                     | For the app                                                                                                   |
| ---------------------------------- | ------------------------------------------------------------------------------------------------------------- |
| "Connect integrations"             | Shown when no service is connected: `connections` of [`GET /api/v1/settings`](settings.md#connections)        |
| "Complete your profile"            | Shown without a `username` or `avatarUrl` in `GET /api/v1/me`                                                 |
| Music, books, films and shows      | [`GET /api/v1/music/summary`](music.md#get-apiv1musicsummary-tier-1), and [below](#get-apiv1homemedia-tier-1) |
| Weather                            | [Below](#get-apiv1weatherfromto-tier-2) (Tier 2)                                                              |
| Google Calendar events             | Not in this API, on purpose                                                                                   |

### `GET /api/v1/training-week?date=&timeZone=` (Tier 1)

The week with `date` in it. The answer is an object like `week` in
[`/home`](#get-apiv1hometimezone-tier-1), with the same fields. Take `date` from
`previousDate` and `nextDate`. Without it, or with a date in this week or later, the current
week comes back.

<!-- example: training-week -->

```json
{
  "timeZone": "Europe/Oslo",
  "today": "2026-12-22",
  "startDate": "2026-12-14",
  "endDate": "2026-12-20",
  "isCurrent": false,
  "previousDate": "2026-12-07",
  "nextDate": "2026-12-21",
  "connections": {
    "strava": true,
    "hevy": false,
    "whoop": true
  },
  "summary": {
    "cardioCount": 0,
    "liftingCount": 1,
    "averageRecoveryPercent": 62,
    "nutrition": {
      "averageCaloriesKcal": 2310,
      "targetCaloriesKcal": 2400,
      "targetProteinGrams": 150
    },
    "tasks": {
      "completed": 3,
      "open": 2
    }
  },
  "days": [
    {
      "date": "2026-12-14",
      "isToday": false,
      "cardio": [],
      "lifting": [],
      "nutrition": {
        "isLogged": false,
        "status": "normal",
        "caloriesKcal": 0,
        "proteinGrams": 0,
        "targetCaloriesKcal": 2400,
        "targetProteinGrams": 150,
        "fluid": {
          "goalMl": 2500,
          "waterMl": 0,
          "drinksMl": 0,
          "totalMl": 0
        }
      },
      "whoop": null,
      "tasks": {
        "completed": 0,
        "open": 0
      }
    },
    {
      "date": "2026-12-15",
      "isToday": false,
      "cardio": [],
      "lifting": [],
      "nutrition": {
        "isLogged": false,
        "status": "normal",
        "caloriesKcal": 0,
        "proteinGrams": 0,
        "targetCaloriesKcal": 2400,
        "targetProteinGrams": 150,
        "fluid": {
          "goalMl": 2500,
          "waterMl": 0,
          "drinksMl": 0,
          "totalMl": 0
        }
      },
      "whoop": null,
      "tasks": {
        "completed": 0,
        "open": 0
      }
    },
    {
      "date": "2026-12-16",
      "isToday": false,
      "cardio": [],
      "lifting": [],
      "nutrition": {
        "isLogged": false,
        "status": "normal",
        "caloriesKcal": 0,
        "proteinGrams": 0,
        "targetCaloriesKcal": 2400,
        "targetProteinGrams": 150,
        "fluid": {
          "goalMl": 2500,
          "waterMl": 0,
          "drinksMl": 0,
          "totalMl": 0
        }
      },
      "whoop": null,
      "tasks": {
        "completed": 0,
        "open": 1
      }
    },
    {
      "date": "2026-12-17",
      "isToday": false,
      "cardio": [],
      "lifting": [],
      "nutrition": {
        "isLogged": false,
        "status": "normal",
        "caloriesKcal": 0,
        "proteinGrams": 0,
        "targetCaloriesKcal": 2400,
        "targetProteinGrams": 150,
        "fluid": {
          "goalMl": 2500,
          "waterMl": 0,
          "drinksMl": 0,
          "totalMl": 0
        }
      },
      "whoop": null,
      "tasks": {
        "completed": 0,
        "open": 0
      }
    },
    {
      "date": "2026-12-18",
      "isToday": false,
      "cardio": [],
      "lifting": [],
      "nutrition": {
        "isLogged": false,
        "status": "normal",
        "caloriesKcal": 0,
        "proteinGrams": 0,
        "targetCaloriesKcal": 2400,
        "targetProteinGrams": 150,
        "fluid": {
          "goalMl": 2500,
          "waterMl": 0,
          "drinksMl": 0,
          "totalMl": 0
        }
      },
      "whoop": null,
      "tasks": {
        "completed": 0,
        "open": 1
      }
    },
    {
      "date": "2026-12-19",
      "isToday": false,
      "cardio": [],
      "lifting": [],
      "nutrition": {
        "isLogged": false,
        "status": "normal",
        "caloriesKcal": 0,
        "proteinGrams": 0,
        "targetCaloriesKcal": 2400,
        "targetProteinGrams": 150,
        "fluid": {
          "goalMl": 2500,
          "waterMl": 0,
          "drinksMl": 0,
          "totalMl": 0
        }
      },
      "whoop": null,
      "tasks": {
        "completed": 0,
        "open": 0
      }
    },
    {
      "date": "2026-12-20",
      "isToday": false,
      "cardio": [],
      "lifting": [
        {
          "workoutId": "0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d",
          "title": "Pull",
          "setCount": 2,
          "exerciseCount": 2,
          "volumeKg": 1340
        }
      ],
      "nutrition": {
        "isLogged": true,
        "status": "normal",
        "caloriesKcal": 2310,
        "proteinGrams": 148.5,
        "targetCaloriesKcal": 2400,
        "targetProteinGrams": 150,
        "fluid": {
          "goalMl": 2500,
          "waterMl": 1250,
          "drinksMl": 330,
          "totalMl": 1580
        }
      },
      "whoop": {
        "recoveryPercent": 62,
        "strain": 11.2,
        "stepCount": 7120,
        "sleepPerformancePercent": 81,
        "sleepSeconds": 25200,
        "burnedKcal": 2510
      },
      "tasks": {
        "completed": 3,
        "open": 0
      }
    }
  ]
}
```

422 when `date` is not a real day such as `2026-12-14`.

### `GET /api/v1/home/media` (Tier 1)

What the account read and watched last. The music on Home comes from
[`GET /api/v1/music/summary`](music.md#get-apiv1musicsummary-tier-1) instead, so there is no
`music` here.

<!-- example: home-media -->

```json
{
  "books": {
    "reading": [
      {
        "id": "312460",
        "title": "Dune",
        "authors": "Frank Herbert",
        "coverUrl": "https://storage.example/covers/dune.jpg?signature=...",
        "coverId": "7e1f2a3b-4c5d-4e6f-8a9b-0c1d2e3f4a5b",
        "pageCount": 612,
        "currentPage": 214,
        "progressPercent": 35
      }
    ],
    "finished": [
      {
        "id": "427212",
        "title": "The Left Hand of Darkness",
        "authors": "Ursula K. Le Guin",
        "coverUrl": "https://covers.example/left-hand.jpg",
        "coverId": "8ddc67993a9cdb8a142f213f45455968",
        "finishedOn": "2026-11-30",
        "finishedOnPrecision": "day",
        "rating": 5
      }
    ]
  },
  "watching": {
    "films": [
      {
        "id": "4c5d6e7f-8091-4a2b-b3c4-d5e6f7081920",
        "titleId": "8d1e5f20-7a6b-4c3d-9e8f-0a1b2c3d4e5f",
        "title": "Arrival",
        "year": 2016,
        "director": "Denis Villeneuve",
        "posterUrl": "https://image.tmdb.org/t/p/w342/arrival.jpg",
        "posterId": "arrival.jpg",
        "watchedOn": "2026-12-13",
        "rating": 4.5,
        "isFavorite": true,
        "isRewatch": true
      },
      {
        "id": "5d6e7f80-91a2-4b3c-84d5-e6f708192a3b",
        "titleId": "8d1e5f20-7a6b-4c3d-9e8f-0a1b2c3d4e5f",
        "title": "Arrival",
        "year": 2016,
        "director": "Denis Villeneuve",
        "posterUrl": "https://image.tmdb.org/t/p/w342/arrival.jpg",
        "posterId": "arrival.jpg",
        "watchedOn": "2026-01-05",
        "rating": 4,
        "isFavorite": true,
        "isRewatch": false
      }
    ],
    "shows": [
      {
        "titleId": "c2f7a9b1-4d3e-4f60-8a7b-9c0d1e2f3a4b",
        "title": "Severance",
        "posterUrl": "https://image.tmdb.org/t/p/w342/severance.jpg",
        "posterId": "severance.jpg",
        "caption": "Season 2 · Ep 3 of 10",
        "progressPercent": 30
      }
    ]
  }
}
```

- `books` and `watching` are each `null` when the account does not use them or
  they could not be loaded. The lists inside are never `null` and hold at most 3 items,
  `reading` at most 2.
- **To open one:** a book's `id` is for `/books/{id}`, `titleId` for `/watching/titles/{id}`, and a
  film's `id` for `/watching/diary/{id}`. They are in [Books and Movies & TV](media.md). A film that
  was watched twice is there twice.
- Never `null`: every `id`, `titleId` and `title`, `finishedOnPrecision`, `isFavorite`,
  `isRewatch` and a show's `progressPercent`. Everything else can be `null`.
- `finishedOnPrecision` is `day`, `month` or `year`: show only that much of
  `finishedOn`. It means nothing when `finishedOn` is `null`.
- `pageCount`, `currentPage` and `progressPercent` (0 to 100) are numbers. `rating` is
  stars, 0.5 to 5.
- `caption` is an English text to show with a show: how far the person is in it.

### `GET /api/v1/weather?from=&to=` (Tier 2)

Weather at the place the account saved, for the days `from` to `to`, both included and
at most 42 days.

<!-- example: weather -->

```json
{
  "place": "Oslo",
  "temperatureUnit": "celsius",
  "days": [
    {
      "date": "2026-12-22",
      "condition": "snow",
      "highCelsius": -1.2,
      "lowCelsius": -6.8,
      "precipitationMillimeters": 3.4,
      "isForecast": true
    }
  ]
}
```

| Field                              | Type       | Null | Unit and meaning                                                                            |
| ---------------------------------- | ---------- | ---- | ------------------------------------------------------------------------------------------- |
| `place`                            | text       | yes  | `null` when no place is saved. `days` is then empty                                         |
| `temperatureUnit`                  | text       | no   | `celsius` or `fahrenheit`: how the account wants to read it. The numbers are always Celsius |
| `days[].date`                      | day        | no   | A day without weather is left out                                                           |
| `days[].condition`                 | text       | yes  | `clear`, `partly_cloudy`, `cloudy`, `fog`, `drizzle`, `rain`, `snow` or `thunder`           |
| `days[].highCelsius`, `lowCelsius` | number     | yes  | Degrees Celsius                                                                             |
| `days[].precipitationMillimeters`  | number     | yes  | Millimeters                                                                                 |
| `days[].isForecast`                | true/false | no   | `false` for weather that was measured                                                       |

422 when `from` or `to` is missing or not a real day, or the period is too long.
