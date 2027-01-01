# Kamille API v1: Settings and the account's own profile

What the signed-in account can set about itself: its profile and picture, who sees what,
notifications, units, weather, and what is connected and stored. The rules in
[`../api-v1.md`](../api-v1.md) apply to every route here.

**What works today.** Everything. **Tier 2**, [deleting the account](#deleting-the-account), came
later, so an older server answers 404 `not_found` there. The examples are checked against real
answers of the server for test accounts; picture addresses are shortened, and the list of
connections in [`GET /settings`](#get-apiv1settings-tier-1) to its first four.

| Route                                    | Tier | Does                                                              |
| ---------------------------------------- | ---- | ----------------------------------------------------------------- |
| `GET /api/v1/me`                         | 1    | Gains the profile's fields, the picture and the temperature unit  |
| `PATCH /api/v1/me`                       | 1    | Changes names, username, bio, location, website and units         |
| `POST /api/v1/me/picture-uploads`        | 1    | Start sending a new profile picture                               |
| `PUT /api/v1/me/picture`                 | 1    | Use the sent picture                                              |
| `PATCH /api/v1/me/picture`               | 1    | Show the picture to others, or not                                |
| `DELETE /api/v1/me/picture`              | 1    | Remove the picture                                                |
| `GET /api/v1/settings`                   | 1    | Everything else a settings screen shows                           |
| `PATCH /api/v1/settings/privacy`         | 1    | Who sees the profile, films and shows, recipes, music, GitHub     |
| `PATCH /api/v1/settings/notifications`   | 1    | What rings the bell and what is emailed                           |
| `GET /api/v1/settings/weather/places?q=` | 1    | Find a place for the weather                                      |
| `PUT /api/v1/settings/weather/place`     | 1    | Save the weather place                                            |
| `DELETE /api/v1/settings/weather/place`  | 1    | Forget it                                                         |
| `PATCH /api/v1/fitness/preferences`      | 1    | Gains whether finished workouts are copied to Hevy                |
| `GET /api/v1/about`                      | 1    | Addresses of the terms, the privacy policy and pages, and credits |
| `GET /api/v1/settings/account-deletion`  | 2    | What deleting the account asks for                                |
| `POST /api/v1/settings/account-deletion` | 2    | Delete the account                                                |

**A settings screen needs two requests**: `GET /api/v1/me` and `GET /api/v1/settings`.
`GET /api/v1/about` changes rarely; load it once a day and keep the last answer.

## Rules for this file

- **Every field is always there.** The tables say which can be `null`.
- **Every `PATCH` changes only what is sent**, also inside a nested object, so each switch
  can be sent alone. All of one request is saved, or none of it.
- **Every write needs an `Idempotency-Key`**, except `POST /settings/account-deletion`. See
  [Retrying safely](../api-v1.md#retrying-safely). There are no versions: the last write
  wins, wherever it was made.
- **These are the website's own settings.** The same functions read and write them, so a
  change in the app is at once the website's too, and the other way round. The website and
  another phone can change them at any time: load the screen again when it comes to the front.
- **The server applies them.** The app needs no privacy rules of its own.
- Texts in quotation marks are the website's own words, for the app to use.

### Errors

They have the shape described in [`../api-v1.md`](../api-v1.md#errors). Every route can send
401 `unauthorized`, 429 `rate_limited` and 500 `internal_error`, and every write also 409
`idempotency_key_reused`. They are not repeated below.

| Status | `code`             | When                                                                             |
| ------ | ------------------ | -------------------------------------------------------------------------------- |
| 404    | `not_found`        | No such upload, or there is no picture to change                                 |
| 409    | `username_taken`   | Someone else has that username                                                   |
| 409    | `not_connected`    | The setting belongs to a service that is not connected. `error.service` names it |
| 409    | `storage_full`     | The account's uploads have reached what it can store                             |
| 409    | `not_uploaded`     | Using a picture: its bytes have not arrived                                      |
| 409    | `in_progress`      | Using a picture: the same one is being checked right now                         |
| 409    | `upload_expired`   | Using a picture: too late, or removed or replaced. Start a new upload            |
| 422    | `invalid_request`  | A value is not accepted. `issues[].path` names the field, such as `inApp.likes`  |
| 422    | `picture_rejected` | The file is not a picture Kamille can use                                        |
| 503    | `unavailable`      | Storage or the place search did not answer. Try again later                      |

<!-- example: error-not-connected -->

```json
{
  "error": {
    "code": "not_connected",
    "message": "Spotify is not connected.",
    "service": "spotify"
  }
}
```

## Profile

### `GET /api/v1/me` (Tier 1)

The route that [exists](../api-v1.md#get-apiv1me), with more fields.

<!-- example: me -->

```json
{
  "id": "726dce1f-6250-4ddd-be28-036df1abcc8c",
  "username": "sam",
  "displayName": "Sam Rivera",
  "firstName": "Sam",
  "lastName": "Rivera",
  "avatarUrl": "https://storage.example/users/sam/profile/avatar-small.webp?signature=...",
  "largeAvatarUrl": "https://storage.example/users/sam/profile/avatar-medium.webp?signature=...",
  "picture": {
    "isPublic": true
  },
  "bio": "Lifts on weekdays, walks on Sundays.",
  "location": "Oslo",
  "website": "https://sam.example",
  "units": {
    "weight": "kg",
    "distance": "km",
    "elevation": "m",
    "temperature": "celsius"
  },
  "timeZone": "Europe/Oslo",
  "features": []
}
```

The new fields. The others are described [there](../api-v1.md#get-apiv1me).

| Field               | Type       | Null | Meaning                                                                                                            |
| ------------------- | ---------- | ---- | ------------------------------------------------------------------------------------------------------------------ |
| `firstName`         | text       | yes  | `null` for some older accounts that have only a `displayName`                                                      |
| `lastName`          | text       | yes  | As above                                                                                                           |
| `largeAvatarUrl`    | text       | yes  | The same picture as `avatarUrl`, at most 256 pixels wide or high instead of 64                                     |
| `picture`           | object     | yes  | `null` when the account has no picture stored in Kamille. There is then nothing to show, hide or remove            |
| `picture.isPublic`  | true/false | no   | Whether anyone but the account itself sees it. See [`PATCH /me/picture`](#patch-apiv1mepicture-tier-1)             |
| `bio`               | text       | yes  | Can have several lines                                                                                             |
| `location`          | text       | yes  | What the person typed. Not the weather place                                                                       |
| `website`           | text       | yes  | Starts with `http://` or `https://`                                                                                |
| `units.temperature` | text       | no   | `celsius` or `fahrenheit`. Until the account chooses, `fahrenheit` when `distance` is `mi` and `celsius` otherwise |

Picture addresses load without the token; do not send it to them. The account's own can stop
working after 3 days, and **those of other people after 10 to 20 minutes**. Never store an address:
keep a loaded picture by the part before the `?`, and ask the route again for a new address, as in
[Social](social.md#what-the-app-does-with-picture-addresses). `bio`, `location` and `website` are shown to everyone on a `public` profile, and
only to the account itself on a `friends` one, as listed under
[Profiles](social.md#get-apiv1profilesusername-tier-1).

### `PATCH /api/v1/me` (Tier 1)

The route that [exists](../api-v1.md#patch-apiv1me), with more fields. Send any of them.

<!-- example: me-update-request -->

```json
{
  "firstName": "Sam",
  "username": "sam",
  "bio": "Lifts on weekdays, walks on Sundays.",
  "website": "https://sam.example",
  "units": { "temperature": "celsius" }
}
```

| Field       | Type   | Null | Accepted                                                                                         |
| ----------- | ------ | ---- | ------------------------------------------------------------------------------------------------ |
| `firstName` | text   | yes  | At most 100 characters. It can be changed, not removed                                           |
| `lastName`  | text   | yes  | At most 100 characters                                                                           |
| `username`  | text   | no   | 3 to 30 of `a`–`z`, `0`–`9`, `-` and `_`. It can be changed, not removed                         |
| `bio`       | text   | yes  | At most 500 characters                                                                           |
| `location`  | text   | yes  | At most 100 characters                                                                           |
| `website`   | text   | yes  | At most 2,048 characters. A full address that starts with `http://` or `https://`                |
| `units`     | object | no   | Any of `weight`, `distance` and `elevation` as today, and `temperature`: `celsius`, `fahrenheit` |
| `timeZone`  | text   | no   | As today                                                                                         |

**200** with the body of `GET /api/v1/me` as it is now.

- **`displayName`** follows the names: first and last name with a space between them.
- **`lastName`** can be removed with `null`, `firstName` cannot: 422 with the sentence
  `Enter your first name.`. `null` is fine for an account that has no `firstName`, as long as
  its names stay as they are. When such an account changes one name, the other is taken from
  its `displayName`.
- **`username`** is turned into small letters, and spaces and `@` in front are taken off, so
  `@Sam` is `sam`. Links to the old name, such as `https://kamille.app/u/oldname`, stop
  working at once, and someone else can take it. Say so before saving.
- **409 `username_taken`** when someone else has it, in capitals or not. Nothing else from
  the request was saved either. There is no route to ask beforehand.
- **422** names the field. For `username` and `firstName`, `issues[].message` is a sentence to
  show, such as `Username must be at least 3 characters`.
- Changing `units.distance` also changes `units.temperature` until the account has chosen
  one itself.

### Sending a profile picture

In three steps, like a [meal photo](nutrition.md#meal-photos):

1. **Prepare it.** JPEG, PNG, GIF or WebP; an iPhone's HEIC is refused, so turn it into JPEG.
   At most **10 MB** (10,485,760 bytes). It is shown as a circle or a square cut from the
   middle, so let the person choose a square and shrink that to 1,024 pixels. Turn it upright.
   Write a new file without the location and other data of the photo if you can: Kamille
   takes them out too, but what is never sent can not get lost on the way.
2. **Ask for an address** with `POST /me/picture-uploads`, and `PUT` the file to it as
   described in [Sending the file](nutrition.md#sending-the-file): with the `headers` from
   the answer and without the token.
3. **Use it** with `PUT /me/picture`.

Kamille makes the picture anew from its pixels, as an upright WebP of at most 2,048 pixels, and
erases the file that was sent. From that it makes a copy of 64 and one of 256 pixels. Those are
`avatarUrl` and `largeAvatarUrl` everywhere. **None of them has the location or other data of the
photo.** A GIF stays a GIF that moves, without anything but its pictures, and has no small copies:
both addresses then lead to it. An animated WebP becomes its first picture. A file that is damaged,
or has [too many pixels](nutrition.md#why-a-photo-is-refused), is refused with `picture_rejected`.

### `POST /api/v1/me/picture-uploads` (Tier 1)

<!-- example: picture-upload-request -->

```json
{ "contentType": "image/jpeg", "sizeBytes": 214880 }
```

| Field         | Type         | Null | Meaning                                                |
| ------------- | ------------ | ---- | ------------------------------------------------------ |
| `contentType` | text         | no   | `image/jpeg`, `image/png`, `image/gif` or `image/webp` |
| `sizeBytes`   | whole number | no   | The exact size of the file, from 1 to 10,485,760       |

**201:**

<!-- example: picture-upload -->

```json
{
  "id": "5f0c7b1e-3a92-4d68-8c1f-6e2b9d4a7035",
  "putUrl": "https://storage.example/users/sam/profile/avatar.jpg?signature=...",
  "headers": {
    "Content-Type": "image/jpeg"
  },
  "putExpiresAt": "2026-12-22T09:10:00.000Z",
  "useBefore": "2026-12-22T10:00:00.000Z"
}
```

| Field          | Type   | Null | Meaning                                         |
| -------------- | ------ | ---- | ----------------------------------------------- |
| `id`           | text   | no   | The `uploadId` for `PUT /me/picture`            |
| `putUrl`       | text   | no   | Where the file goes. Keep it secret             |
| `headers`      | object | no   | Names and values to send with the file, exactly |
| `putExpiresAt` | time   | no   | The file must be on its way by then: 10 minutes |
| `useBefore`    | time   | no   | Use it by then: 1 hour                          |

- A retry with the same key gives the same upload with the same address and times. Once
  `useBefore` has passed, the picture was used, or after `picture_rejected`, it gets
  **409 `upload_expired`**.
- **409 `storage_full`**: the account has stored the 5 GB it can. Nothing to retry; tell
  the person.
- **422**: a type or size that is not accepted.
- **429**: 60 uploads in an hour, or 200 or 1 GB in a day, are the most. The website's
  uploads of pictures and progress photos count too.

### `PUT /api/v1/me/picture` (Tier 1)

Makes the sent file the profile picture, in place of the one before. It can take a few
seconds. **The one before is removed**, and any earlier one, as [`DELETE`](#delete-apiv1mepicture-tier-1)
does. Using the picture that is in use already, to change `isPublic`, removes nothing.

<!-- example: picture-use-request -->

```json
{ "uploadId": "5f0c7b1e-3a92-4d68-8c1f-6e2b9d4a7035", "isPublic": true }
```

Both are needed. For `isPublic`, send what `picture.isPublic` is now, or `true` when there
was no picture.

**200** with the body of `GET /api/v1/me`, which has the new addresses.

| Status | `code`             | What to do                                                                                                              |
| ------ | ------------------ | ----------------------------------------------------------------------------------------------------------------------- |
| 404    | `not_found`        | No such upload of this account. Start a new one                                                                         |
| 409    | `not_uploaded`     | Send the file, then try again with a new key                                                                            |
| 409    | `in_progress`      | Wait a few seconds, then try again with a new key                                                                       |
| 409    | `upload_expired`   | Too late, or the picture was removed or replaced since. Start a new upload                                              |
| 422    | `picture_rejected` | Not a picture, HEIC, damaged, too many pixels, or not the size that was said. Ask for another. `error.message` says why |
| 503    | `unavailable`      | Wait a few seconds, then try again. The file does not have to be sent again                                             |

### `PATCH /api/v1/me/picture` (Tier 1)

<!-- example: picture-visibility-request -->

```json
{ "isPublic": false }
```

**200** with the body of `GET /api/v1/me`. **404** when the account has no picture.

- `true`: everyone who sees the account's name sees the picture, also people who are not
  signed in.
- `false`: only the account itself sees it. Everyone else, **friends too**, gets no picture:
  `avatarUrl` is `null` for them. The picture gets a new address, which the answer has, and is
  erased from the one that others may have kept, within about half an hour.
- **503 `unavailable`**, only for `true`: storage did not answer. Try again in a few seconds.

### `DELETE /api/v1/me/picture` (Tier 1)

**204** without a body. The account then has no picture anywhere, and its initial is shown.
Any it had before are removed too, and all are erased from storage within about half an hour.
None can be brought back, so ask first; to use the same photo again, send it again. An address
that someone loaded before can work until then. **404** when there is none.

## `GET /api/v1/settings` (Tier 1)

Everything a settings screen shows that is not in `/me`.

<!-- example: settings -->

```json
{
  "account": {
    "email": "sam@example.com",
    "isEmailVerified": true
  },
  "privacy": {
    "profileVisibility": "friends",
    "moviesAndTv": {
      "defaultVisibility": "private",
      "titleCounts": {
        "private": 2,
        "friends": 1,
        "public": 0
      }
    },
    "recipes": {
      "defaultVisibility": "friends",
      "recipeCounts": {
        "private": 1,
        "friends": 2
      }
    },
    "music": {
      "sharePlaylistSongs": true,
      "shareLikedSongs": true,
      "likedSongsFollowPlaylists": true
    },
    "github": null
  },
  "notifications": {
    "inApp": {
      "friendAccepted": true,
      "friendRequests": true,
      "likes": true,
      "comments": true,
      "syncFailures": true,
      "reconnectNeeded": true,
      "importFinished": true,
      "checkInReady": true
    },
    "email": {
      "friends": true,
      "likes": true,
      "comments": true,
      "syncFailures": true,
      "checkInReady": true
    },
    "summaryEmails": {
      "daily": false,
      "weekly": true,
      "monthly": false
    }
  },
  "weather": {
    "place": {
      "name": "Oslo, Norway",
      "since": "2026-11-03"
    }
  },
  "fitness": {
    "defaultRestSeconds": 120,
    "sendWorkoutsToHevy": true
  },
  "nutrition": {
    "fluidGoalMl": 3000
  },
  "connections": [
    {
      "service": "hevy",
      "name": "Hevy",
      "state": "connected",
      "lastSyncedAt": "2026-12-22T07:05:11.000Z",
      "error": null,
      "manageUrl": "https://kamille.app/dashboard/integrations#hevy"
    },
    {
      "service": "spotify",
      "name": "Spotify",
      "state": "connected",
      "lastSyncedAt": "2026-12-22T08:30:02.000Z",
      "error": null,
      "manageUrl": "https://kamille.app/dashboard/integrations#spotify"
    },
    {
      "service": "whoop",
      "name": "Whoop",
      "state": "needs_reconnect",
      "lastSyncedAt": "2026-12-19T06:12:40.000Z",
      "error": "Whoop needs to be reconnected.",
      "manageUrl": "https://kamille.app/dashboard/integrations#whoop"
    },
    {
      "service": "github",
      "name": "GitHub",
      "state": "not_connected",
      "lastSyncedAt": null,
      "error": null,
      "manageUrl": "https://kamille.app/dashboard/integrations#github"
    }
  ],
  "storage": {
    "usedBytes": 214880,
    "limitBytes": 5368709120,
    "groups": [
      {
        "kind": "profile",
        "name": "Profile pictures",
        "files": 1,
        "bytes": 214880,
        "countsTowardLimit": true
      },
      {
        "kind": "variants",
        "name": "Smaller copies",
        "files": 2,
        "bytes": 0,
        "countsTowardLimit": false
      }
    ]
  }
}
```

| Field                        | Type         | Null | Meaning                                                                                                                               |
| ---------------------------- | ------------ | ---- | ------------------------------------------------------------------------------------------------------------------------------------- |
| `account.email`              | text         | no   | To show. It is changed [on the website](#on-the-website)                                                                              |
| `account.isEmailVerified`    | true/false   | no   | While `false`, Kamille sends this account no notifications or summaries by email                                                      |
| `privacy`                    | object       | no   | See [Privacy](#privacy-and-sharing)                                                                                                   |
| `notifications`              | object       | no   | See [Notifications](#notifications)                                                                                                   |
| `weather.place`              | object       | yes  | `null` when none is saved. See [Weather](#weather)                                                                                    |
| `weather.place.name`         | text         | no   |                                                                                                                                       |
| `weather.place.since`        | day          | no   | The first day it counts for. Earlier days keep the place they had                                                                     |
| `fitness.defaultRestSeconds` | whole number | no   | The one of [`/fitness/preferences`](fitness.md#preferences), where it is changed                                                      |
| `fitness.sendWorkoutsToHevy` | true/false   | yes  | `null` while Hevy is not connected, or needs reconnecting. Changed at [`/fitness/preferences`](#patch-apiv1fitnesspreferences-tier-1) |
| `nutrition.fluidGoalMl`      | whole number | no   | Milliliters a day. Changed with [`PUT /nutrition/fluid-goal`](nutrition.md#put-apiv1nutritionfluid-goal)                              |
| `connections`                | list         | no   | See [Connections](#connections)                                                                                                       |
| `storage`                    | object       | no   | See [Storage](#storage)                                                                                                               |

## Privacy and sharing

Friends are people who both agreed. Everything in [Who sees what](social.md#who-sees-what)
holds for these settings.

| Field                             | Type       | Null | What it does                                                                                                                                                                         |
| --------------------------------- | ---------- | ---- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `profileVisibility`               | text       | no   | `public`: "Anyone can see activities you mark as public." `friends`: "Friends can see your activities."                                                                              |
| `moviesAndTv`                     | object     | no   | "Who sees the films and shows you watch."                                                                                                                                            |
| `moviesAndTv.defaultVisibility`   | text       | no   | For titles added from now on. `private`: "Only you see what you watch." `friends`: "Your friends see what you watch in their Feed, with your rating and review." `public`: see below |
| `moviesAndTv.titleCounts`         | object     | no   | How many titles on the shelf have each setting now. Three whole numbers, never `null`                                                                                                |
| `recipes`                         | object     | no   | "Who sees the recipes you write."                                                                                                                                                    |
| `recipes.defaultVisibility`       | text       | no   | For recipes added from now on. `friends`: "Your friends can open your recipes, cook from them and save a copy. They never see what you ate." `private`: "Only you see your recipes." |
| `recipes.recipeCounts`            | object     | no   | How many recipes have each setting now. Two whole numbers, never `null`                                                                                                              |
| `music`                           | object     | yes  | `null` while Spotify is not connected, or needs reconnecting                                                                                                                         |
| `music.sharePlaylistSongs`        | true/false | no   | "Show songs I add to my public playlists in the Feed", for friends. Off until turned on                                                                                              |
| `music.shareLikedSongs`           | true/false | no   | "Show songs I like in the Feed", for friends                                                                                                                                         |
| `music.likedSongsFollowPlaylists` | true/false | no   | `true` until `shareLikedSongs` was sent once: it then always has the value of `sharePlaylistSongs`                                                                                   |
| `github`                          | object     | yes  | `null` while GitHub is not connected                                                                                                                                                 |
| `github.shareTotals`              | true/false | no   | "Friends see weekly totals on your profile and in the Feed." Names of repositories are never shown. On until turned off                                                              |

**What has no setting for new items**, on the website either:

- **Workouts and other activities.** Each has its own `visibility`, chosen when
  [logging](fitness.md#post-apiv1fitnessworkouts), finishing or editing. The website starts with
  `friends`; do the same. Workouts from Hevy are for friends too. Strava workouts are only ever shown to their owner.
- **Books.** Each has its own setting on the website and starts as only the account's own.
  Books from Hardcover keep the setting they have there. A shared book appears in friends' Feed.
- Food, body measurements, progress photos, Whoop data, tasks and calendar events are never shown to anyone else.

### `PATCH /api/v1/settings/privacy` (Tier 1)

Send any of the fields. This sets films and shows to friends, also those on the shelf:

<!-- example: privacy-update-request -->

```json
{
  "moviesAndTv": { "defaultVisibility": "friends", "applyToExisting": true }
}
```

| Field                           | Accepted                                                                                           |
| ------------------------------- | -------------------------------------------------------------------------------------------------- |
| `profileVisibility`             | `public`, `friends`                                                                                |
| `moviesAndTv.defaultVisibility` | `private`, `friends`, `public`                                                                     |
| `moviesAndTv.applyToExisting`   | `true` sets every title on the shelf to the `defaultVisibility` sent with it. Not in the answer    |
| `recipes.defaultVisibility`     | `private`, `friends`                                                                               |
| `recipes.applyToExisting`       | `true` sets every recipe of the account to the `defaultVisibility` sent with it. Not in the answer |
| `music.sharePlaylistSongs`      | `true`, `false`                                                                                    |
| `music.shareLikedSongs`         | `true`, `false`                                                                                    |
| `github.shareTotals`            | `true`, `false`                                                                                    |

**200** with the whole `privacy` object of `GET /settings`:

<!-- example: privacy -->

```json
{
  "profileVisibility": "friends",
  "moviesAndTv": {
    "defaultVisibility": "friends",
    "titleCounts": {
      "private": 0,
      "friends": 3,
      "public": 0
    }
  },
  "recipes": {
    "defaultVisibility": "friends",
    "recipeCounts": {
      "private": 1,
      "friends": 2
    }
  },
  "music": {
    "sharePlaylistSongs": true,
    "shareLikedSongs": true,
    "likedSongsFollowPlaylists": true
  },
  "github": null
}
```

- **`profileVisibility`** decides about people who are not friends: on a `friends` profile they
  see no activity at all, not even a `public` one, and no bio, location or website. It changes
  no activity, and friends see the same activities either way.
- **It counts at once, for everyone.** What stops being shared is gone from friends' Feed,
  the profile and its own address with the next request.
- **A new default leaves what exists alone** unless `applyToExisting` is `true`. Offer it as a
  second choice when the counts say that something would change. For films and shows, to
  friends: "Recent watches of those titles can show up in your friends' Feeds."; to private:
  "Friends stop seeing them in their Feed." `applyToExisting` can not be undone: what each
  item had is not kept. Without a `defaultVisibility` next to it, it is a 422.
- **`public` for films and shows** does "for now the same as Friends". Offer it only while it
  is the value already, as the website does.
- **Turning music off deletes** the posts, with their likes and comments, for everyone. Ask
  first. Turning it on counts only songs added or liked from then on, and they appear within
  about half an hour. Send only the switch that was changed: sending `shareLikedSongs`, with
  whatever value, ends `likedSongsFollowPlaylists` for good.
- **The two music switches are the same as in [Music](music.md#feed-sharing)**, where
  `sharePlaylistSongs` is `sharesPlaylists` and `shareLikedSongs` is `sharesLikedSongs`. A change
  in one place shows in the other. The text that has to stand next to them, as they are the
  person's consent, is there too.
- **409 `not_connected`** for `music` without Spotify and for `github` without GitHub.
  `null` for either is accepted and changes nothing.

## Notifications

| Under `notifications.inApp` | On the website                | Rings the bell                                                     |
| --------------------------- | ----------------------------- | ------------------------------------------------------------------ |
| `friendAccepted`            | "Friends"                     | "When someone accepts your friend request."                        |
| `friendRequests`            | "Friend requests"             | "When someone sends you a friend request."                         |
| `likes`                     | "Likes on your activities"    | "When someone likes one of your activities." Other posts too       |
| `comments`                  | "Comments on your activities" | "When someone comments on one of your activities." Other posts too |
| `syncFailures`              | "Sync failures"               | "When an integration sync fails."                                  |
| `reconnectNeeded`           | "Reconnect an integration"    | "When an integration needs to be connected again."                 |
| `importFinished`            | "Import finished"             | "When a Goodreads, StoryGraph or Letterboxd import finishes."      |
| `checkInReady`              | "Weekly check-in"             | "When your weekly nutrition check-in is ready to review."          |

| Under `notifications.email` | Emails                                                                                 |
| --------------------------- | -------------------------------------------------------------------------------------- |
| `friends`                   | When someone sends a friend request, and when someone accepts one: one switch for both |
| `likes`                     | As above                                                                               |
| `comments`                  | As above                                                                               |
| `syncFailures`              | As above                                                                               |
| `checkInReady`              | As above                                                                               |

| Under `notifications.summaryEmails` | Emails, at 7:00                      |
| ----------------------------------- | ------------------------------------ |
| `daily`                             | "Every morning, about yesterday"     |
| `weekly`                            | "Mondays, about the last seven days" |
| `monthly`                           | "On the 1st, about last month"       |

All are `true` or `false`, never `null`. Those under `inApp` and `email` are on until turned
off, summaries are off until turned on, and any of the three can be combined.

- `inApp` is the list of [notifications](social.md#notifications), in the app and on the
  website alike. Turning a kind off keeps the ones that are already there.
- **Emails go only to a confirmed address.** While `account.isEmailVerified` is `false`, say
  so above the email switches and open the notification page of the website, which sends the
  confirmation link. The switches can still be changed.
- **Times are in the account's `timeZone`** from `GET /me`, and in UTC while it has none. This
  is why the app should [send the phone's zone](../api-v1.md#patch-apiv1me). The website sends
  the browser's, and the last one wins.
- **The weekly check-in** is announced once a week, from 7:00 on the check-in day of the
  nutrition plan, and only to someone who logged food in the last 7 days. The day is
  `checkInWeekday` of [the plan](nutrition.md#the-plan) (Tier 2 there), for now changed on
  the website.

- **`inApp` also decides what is pushed to the iPhone.** There are no switches per kind for push
  alone. Each iPhone has one switch for all of them: see [Push notifications](push.md).

### `PATCH /api/v1/settings/notifications` (Tier 1)

<!-- example: notifications-update-request -->

```json
{ "email": { "likes": false } }
```

**200** with the whole `notifications` object of `GET /settings`:

<!-- example: notification-settings -->

```json
{
  "inApp": {
    "friendAccepted": true,
    "friendRequests": true,
    "likes": true,
    "comments": true,
    "syncFailures": true,
    "reconnectNeeded": true,
    "importFinished": true,
    "checkInReady": true
  },
  "email": {
    "friends": true,
    "likes": false,
    "comments": true,
    "syncFailures": true,
    "checkInReady": true
  },
  "summaryEmails": {
    "daily": false,
    "weekly": true,
    "monthly": false
  }
}
```

**422** for anything but `true` and `false`, with a `path` such as `email.likes`.

## Units and preferences

| Setting                              | Read                                        | Change                                     |
| ------------------------------------ | ------------------------------------------- | ------------------------------------------ |
| Units of weight, distance, elevation | `GET /me`                                   | `PATCH /me`. Works today                   |
| Unit of temperature                  | `GET /me`                                   | `PATCH /me`                                |
| Time zone                            | `GET /me`                                   | `PATCH /me`. Works today                   |
| Default rest between sets            | `GET /settings`, `GET /fitness/preferences` | `PATCH /fitness/preferences`. Works today  |
| Copy finished workouts to Hevy       | the same                                    | `PATCH /fitness/preferences`               |
| How much to drink in a day           | `GET /settings`, and each day               | `PUT /nutrition/fluid-goal`. Works today   |
| Weather place                        | `GET /settings`                             | `PUT` and `DELETE /settings/weather/place` |

The website has no display preferences for Nutrition. Goal, calories and the check-in day
are [the plan](nutrition.md#the-plan), which is Tier 2 there. The theme is kept by each
browser, not by the account, so the app follows the phone.

### `PATCH /api/v1/fitness/preferences` (Tier 1)

The route that [exists](fitness.md#changing-preferences), with one more field, which
`GET /fitness/preferences` gains too.

<!-- example: fitness-preferences-request -->

```json
{ "sendWorkoutsToHevy": false }
```

**200:**

<!-- example: fitness-preferences -->

```json
{
  "defaultRestSeconds": 120,
  "sendWorkoutsToHevy": false
}
```

`sendWorkoutsToHevy` (true/false, `null` while Hevy is not connected, or needs reconnecting): "Finished workouts are
copied to your Hevy account." On until turned off. **409 `not_connected`** when Hevy is not
connected or needs reconnecting; `null` is accepted and changes nothing.

### Weather

"Daily weather on your Dashboard week, from a place you choose." "Only you see it. Kamille
keeps it to about 10 km, and changing it leaves past days as they were." The weather itself is
[`GET /weather`](social.md#get-apiv1weatherfromto-tier-2) (Tier 2 there).

#### `GET /api/v1/settings/weather/places?q=` (Tier 1)

Cities whose name matches `q`, best first, at most 6. There are no further pages.

<!-- example: weather-places -->

```json
{
  "items": [
    {
      "name": "Bergen",
      "region": "Vestland, Norway",
      "latitude": 60.4,
      "longitude": 5.3
    },
    {
      "name": "Bergen",
      "region": "Lower Saxony, Germany",
      "latitude": 52.8,
      "longitude": 10
    }
  ]
}
```

| Field               | Type   | Null | Meaning                              |
| ------------------- | ------ | ---- | ------------------------------------ |
| `items[].name`      | text   | no   | In English                           |
| `items[].region`    | text   | yes  | Show it, as many places share a name |
| `items[].latitude`  | number | no   | Degrees, rounded to a tenth          |
| `items[].longitude` | number | no   | Degrees, rounded to a tenth          |

- With fewer than 2 characters the list is empty, and only the first 100 count. Wait about
  300 milliseconds after the last key before asking.
- **422** without `q`. **429** after 30 searches in a minute, together with the website's.
  **503** when the search does not answer.
- The search text goes to Open-Meteo, without anything that names the account.

#### `PUT /api/v1/settings/weather/place?timeZone=` (Tier 1)

<!-- example: weather-place-request -->

```json
{ "name": "Bergen, Vestland, Norway", "latitude": 60.4, "longitude": 5.3 }
```

| Field       | Type   | Null | Accepted                                                                  |
| ----------- | ------ | ---- | ------------------------------------------------------------------------- |
| `name`      | text   | no   | 1 to 200 characters. For a found place: its name, a comma, and its region |
| `latitude`  | number | no   | -90 to 90                                                                 |
| `longitude` | number | no   | -180 to 180                                                               |

It counts from today on, in the phone's `timeZone` (as in [Shared
values](social.md#shared-values)). For the phone's own position, send the name `My location`.
Coordinates are rounded to a tenth of a degree before they are stored, but **round them in the
app already**, so that the exact position never leaves the phone; approximate location is
enough. **200:**

<!-- example: weather-settings -->

```json
{
  "place": {
    "name": "Bergen, Vestland, Norway",
    "since": "2026-12-22"
  }
}
```

It is the `weather` object of `GET /settings`.

#### `DELETE /api/v1/settings/weather/place` (Tier 1)

**204** without a body, also when there was none. It forgets every place the account ever
saved, so past days lose their weather too. Ask first.

## Connections

The services Kamille can connect to and how each one is doing, in `connections` of
`GET /settings`: the connected ones first, then the others, each by name. **Connecting and
reconnecting happen on the website**, except for Hevy. The app can
[disconnect](connections.md#connecting-and-disconnecting) all of them itself. A screen about
the services, with "Sync now" and the sync history, needs [`GET /connections`](connections.md) instead.

| Field          | Type | Null | Meaning                                                                                               |
| -------------- | ---- | ---- | ----------------------------------------------------------------------------------------------------- |
| `service`      | text | no   | `hevy`, `strava`, `whoop`, `todoist`, `github`, `spotify`, `hardcover`. More can come                 |
| `name`         | text | no   | To show                                                                                               |
| `state`        | text | no   | See below. Show an unknown one as its `error`, or as plain text                                       |
| `lastSyncedAt` | time | yes  | The last sync that did not fail as a whole. A part of it can have failed. `null` before the first one |
| `error`        | text | yes  | A sentence to show. `null` when nothing is wrong                                                      |
| `manageUrl`    | text | no   | The page to connect, reconnect or disconnect it                                                       |

| `state`           | On the website       | Meaning                                                     |
| ----------------- | -------------------- | ----------------------------------------------------------- |
| `connected`       | "Connected"          |                                                             |
| `rate_limited`    | "Rate limited"       | The service asked Kamille to wait. It goes on by itself     |
| `sync_failed`     | "Sync failed"        | The last sync, or a part of it, failed. Kamille tries again |
| `needs_reconnect` | "Needs reconnecting" | The person must connect it again                            |
| `not_connected`   | "Not connected"      |                                                             |
| `unavailable`     | "Not available yet"  | It can not be connected at the moment                       |

- A service that this server or this account cannot have is **left out of the list**. Do not show a
  service that is not in it. **Google Calendar is never in it**, also for an account that has connected
  it: it stays on the website.
- Keys and tokens of the services are never in an answer, nor their own error texts.
- `manageUrl` needs the website's sign-in, which the app's token does not give. Open it in the
  browser, where the person may already be signed in, and load the settings again when the app
  comes back.
- Connected AI apps are not in this list: see [AI apps](ai-apps.md).

## Storage

"Photos and files you keep in Kamille", in `storage` of `GET /settings`. Read-only.

| Field                        | Type         | Null | Meaning                                                                                       |
| ---------------------------- | ------------ | ---- | --------------------------------------------------------------------------------------------- |
| `usedBytes`                  | whole number | no   | What counts toward the limit. The upload check uses the same number                           |
| `limitBytes`                 | whole number | no   | 5 GB today                                                                                    |
| `groups`                     | list         | no   | Only kinds with a file. Empty when nothing is stored                                          |
| `groups[].kind`              | text         | no   | `meal`, `recipe`, `food`, `progress`, `profile`, `other`, `copied`, `variants`. More can come |
| `groups[].name`              | text         | no   | To show, such as `Meal photos`                                                                |
| `groups[].files`             | whole number | no   |                                                                                               |
| `groups[].bytes`             | whole number | no   |                                                                                               |
| `groups[].countsTowardLimit` | true/false   | no   | `false` for pictures copied from connected services and the smaller copies Kamille makes      |

1 KB is 1,024 bytes here and 1 GB is 1,024 MB, so `limitBytes` reads as "5 GB". The website
warns from 90%: "Your storage is almost full." At 100%: "Your storage is full, so new photos
can't be uploaded."

## About

### `GET /api/v1/about` (Tier 1)

The same for every account on this server. This route needs a token. Before
sign-in, use `/terms` and `/privacy` on the configured server origin. The
example below shows the hosted service. Self-hosted installations return
`null` for `contactEmail`. Hide the mail link and direct questions to the
server administrator when this field is null.

<!-- example: about -->

```json
{
  "termsUrl": "https://kamille.app/terms",
  "privacyUrl": "https://kamille.app/privacy",
  "legalUpdatedOn": "2026-12-31",
  "contactEmail": "privacy@kamille.app",
  "website": {
    "accountUrl": "https://kamille.app/dashboard/settings/account",
    "changeEmailUrl": "https://kamille.app/dashboard/settings/account#account-profile",
    "changePasswordUrl": "https://kamille.app/dashboard/settings/account#change-password",
    "deleteAccountUrl": "https://kamille.app/dashboard/settings/account#delete-account",
    "notificationsUrl": "https://kamille.app/dashboard/settings/notifications",
    "integrationsUrl": "https://kamille.app/dashboard/integrations",
    "aiAppsUrl": "https://kamille.app/dashboard/settings/connectors"
  },
  "credits": [
    {
      "source": "tmdb",
      "name": "TMDB",
      "text": "This product uses the TMDB API but is not endorsed or certified by TMDB.",
      "url": "https://www.themoviedb.org"
    },
    {
      "source": "open_food_facts",
      "name": "Open Food Facts",
      "text": "Open Food Facts database (ODbL 1.0), contents (DbCL 1.0) and photos (CC BY-SA 3.0).",
      "url": "https://world.openfoodfacts.org"
    },
    {
      "source": "usda",
      "name": "USDA FoodData Central",
      "text": "Food data from USDA FoodData Central.",
      "url": "https://fdc.nal.usda.gov"
    },
    {
      "source": "spotify",
      "name": "Spotify",
      "text": "Music data and artwork from Spotify.",
      "url": "https://open.spotify.com"
    },
    {
      "source": "strava",
      "name": "Strava",
      "text": "Powered by Strava",
      "url": "https://www.strava.com"
    },
    {
      "source": "open_meteo",
      "name": "Open-Meteo",
      "text": "Weather data by Open-Meteo.com (CC BY 4.0).",
      "url": "https://open-meteo.com"
    }
  ]
}
```

| Field              | Type   | Null | Meaning                                                                                         |
| ------------------ | ------ | ---- | ----------------------------------------------------------------------------------------------- |
| `termsUrl`         | text   | no   | Open without a sign-in, as is `privacyUrl`                                                      |
| `privacyUrl`       | text   | no   |                                                                                                 |
| `legalUpdatedOn`   | day    | no   | When either was last changed                                                                    |
| `contactEmail`     | text   | yes  | For questions about one's data                                                                  |
| `website`          | object | no   | The pages for what the app does not do. They need the website's sign-in. All text, never `null` |
| `credits`          | list   | no   | Show all of them, with the text unchanged and the name linked to `url`. More can come           |
| `credits[].source` | text   | no   |                                                                                                 |
| `credits[].name`   | text   | no   |                                                                                                 |
| `credits[].text`   | text   | no   | One or more sentences                                                                           |
| `credits[].url`    | text   | no   |                                                                                                 |

The texts for TMDB and Open Food Facts are the website's. Those for USDA, Spotify, Strava and
Open-Meteo are **proposed, awaiting the owner's check**. They can change without an app update,
so always show what arrives.

Some also want a logo or a link next to their content. Put those into the app: the TMDB logo on
this screen, and for Spotify what [the Feed](social.md#type-music) says.

## Deleting the account

It goes through the same function as the website's "Delete account", with the same checks and
the same five tries in 15 minutes, counted together. Deleting takes effect at once and
**cannot be undone**. There is **no grace period**: the account is gone when the route answers,
and only the files are erased a little later. All data is
deleted, every sign-in ends, connected services are disconnected, and the files are erased from
storage shortly after, usually within an hour. If the email address is confirmed, one email says
that it was done. What stays is in the privacy policy.

`website.deleteAccountUrl` leads to the same on the website. Open it when the app can not finish:
for an account whose `proof` is `recent_sign_in` while the app has no way to sign in to it again,
and as long as an older server answers 404 here.

### `GET /api/v1/settings/account-deletion` (Tier 2)

<!-- example: account-deletion -->

```json
{
  "confirmText": "sam",
  "proof": "password",
  "isRecentSignIn": false,
  "recentSignInUntil": "2026-12-20T09:15:00.000Z",
  "isLastAdmin": false
}
```

| Field               | Type       | Null | Meaning                                                                                                   |
| ------------------- | ---------- | ---- | --------------------------------------------------------------------------------------------------------- |
| `confirmText`       | text       | no   | What the person has to type: the username, or the email address of an account without one                 |
| `proof`             | text       | no   | `password`: ask for the password. `recent_sign_in`: the account has none and must have signed in just now |
| `isRecentSignIn`    | true/false | no   | This sign-in is less than 15 minutes old. Matters only for `recent_sign_in`                               |
| `recentSignInUntil` | time       | no   | When that ends, or ended                                                                                  |
| `isLastAdmin`       | true/false | no   | The only administrator can not delete their account                                                       |

### `POST /api/v1/settings/account-deletion` (Tier 2)

Takes no `Idempotency-Key`.

<!-- example: account-deletion-request -->

```json
{ "confirmText": "sam", "password": "the account's password" }
```

Capitals in `confirmText`, spaces around it and an `@` in front make no difference. `password` is
needed when `proof` is `password` and can be left out otherwise. Never store it.

The sign-in counts from when the person signed in to get this token. Using the token extends it,
but does not make the sign-in recent again.

**204** without a body. The account is gone and so is the token: delete everything the app
has stored. It can take 10 seconds, as Kamille tells the connected services first. When no answer
came, or a 500 or 503, send it again: **401** then means that it was deleted. After a 409
`in_progress` the earlier try may still be running, and can still delete the account. Repeat it
after ten minutes; a **401** means the same there.

| Status | `code`                    | When                                                                               |
| ------ | ------------------------- | ---------------------------------------------------------------------------------- |
| 403    | `wrong_password`          | The password is not right                                                          |
| 403    | `recent_sign_in_required` | The account has no password and signed in too long ago. Sign in again, then repeat |
| 409    | `last_admin`              | Someone else has to become an administrator first                                  |
| 409    | `in_progress`             | An earlier try may still be running. Wait ten minutes, then repeat, as above       |
| 422    | `invalid_request`         | `confirmText` is not what was asked for, or the `password` is missing              |
| 429    | `rate_limited`            | Five tries in 15 minutes, or too many wrong passwords. Wait `Retry-After` seconds  |
| 500    | `internal_error`          | Most likely not deleted, but services may be disconnected. Send it again, as above |
| 503    | `unavailable`             | With `Retry-After`, nothing has changed yet. Without it, the same as a 500         |

Both counts are shared with deleting the account on the website, and the wrong passwords also with
"Change password" there.

## On the website

These stay there. Open the address in the browser; the ones with a name are in `website` of
[`GET /about`](#get-apiv1about-tier-1).

| Setting                                                          | Open                                                                 | Why                                                     |
| ---------------------------------------------------------------- | -------------------------------------------------------------------- | ------------------------------------------------------- |
| Change the email address                                         | `changeEmailUrl`                                                     | It decides who can sign in. Signs the app out           |
| Change the password, which signs out every other device          | `changePasswordUrl`. Only accounts with a password have this section | As above. Signs the app out                             |
| Sign out everywhere else                                         | `accountUrl`                                                         | As above. Signs the app out                             |
| Confirm the email address                                        | `notificationsUrl`                                                   | As above                                                |
| Delete the account, when the app can not                         | `deleteAccountUrl`                                                   | See [above](#deleting-the-account)                      |
| Connect, reconnect or disconnect a service, and its sync history | `manageUrl` of the connection, or `integrationsUrl`                  | They sign in in the browser, with the website's session |
| Which Google calendars are shown                                 | `integrationsUrl`                                                    | Part of the connection                                  |
| AI apps: server address, signed-in apps and tokens               | `aiAppsUrl`                                                          | They give others access to the account                  |
| Send a summary email right now                                   | `notificationsUrl`                                                   | An action, not a setting                                |
| Who sees one book, film or recipe                                | The item's own page                                                  | Belongs to the item, not to the settings                |

Connecting Hevy, disconnecting services, "Sync now" and the sync history can also be done in
the app: see [Connections](connections.md).

Which AI apps have access, and ending it, are in [`ai-apps.md`](ai-apps.md).
Friends and friend requests, which the website also shows under Settings, are in
[`social.md`](social.md#friends). Administration is not part of the settings.
