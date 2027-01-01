# Kamille API v1: Books and Movies & TV

What the signed-in account reads and watches: its books with their progress and dates, its
films and shows, the diary, and episodes. The rules in [`../api-v1.md`](../api-v1.md) apply to
every route here.

**What works today.** Everything here. The examples of answers are real ones for a test account,
and tests send the example requests.

- Every route shows the account's **own** books, films and shows. What friends share is in the
  [Feed](social.md). Facts about a film or show, such as its cast, are the same for everyone.
- Every field is always there. The tables say which can be `null`, which means "not known" or
  "none".
- The names in `status`, `kind` and the like can gain values. Show an unknown one as plain text.

## Routes

**Tier 1**: what the app's first version needs. **Tier 2**: what came after it.

### Books

| Route                                      | Tier | Does                                                          |
| ------------------------------------------ | ---- | ------------------------------------------------------------- |
| `GET /api/v1/books`                        | 1    | The account's books, by status                                |
| `GET /api/v1/books/counts`                 | 1    | How many there are of each status                             |
| `GET /api/v1/books/search`                 | 1    | Find a book to add                                            |
| `GET /api/v1/books/{id}`                   | 1    | One of the account's books in full                            |
| `PUT /api/v1/books/{id}/status`            | 1    | Add a book, or move it: want to read, reading, read and so on |
| `PUT /api/v1/books/{id}/progress`          | 1    | Set the page or percent reached                               |
| `PATCH /api/v1/books/{id}`                 | 1    | Rating, review, notes, owned, who sees it                     |
| `DELETE /api/v1/books/{id}`                | 1    | Remove a book                                                 |
| `POST /api/v1/books/{id}/reads`            | 1    | Add another read, such as an earlier one                      |
| `PATCH /api/v1/books/{id}/reads/{readId}`  | 1    | Correct the dates of a read                                   |
| `DELETE /api/v1/books/{id}/reads/{readId}` | 1    | Delete a read                                                 |
| `GET /api/v1/books/stats`                  | 2    | A year in numbers                                             |
| `GET /api/v1/books/statistics`             | 2    | Any time in numbers, with a chart                             |
| `GET /api/v1/books/connection`             | 2    | How Hardcover is doing                                        |
| `POST /api/v1/books/sync`                  | 2    | Read Hardcover now                                            |
| `GET /api/v1/books/syncs`                  | 2    | What the last syncs changed                                   |
| `/api/v1/books/imports` and below          | 2    | [Import from Goodreads or StoryGraph](#imports)               |

### Movies & TV

| Route                                                            | Tier | Does                                                        |
| ---------------------------------------------------------------- | ---- | ----------------------------------------------------------- |
| `GET /api/v1/watching/titles`                                    | 1    | The watchlist, watched films, shows in progress             |
| `GET /api/v1/watching/counts`                                    | 1    | How many there are of each status                           |
| `GET /api/v1/watching/search`                                    | 1    | Find a film or show                                         |
| `GET /api/v1/watching/titles/{id}`                               | 1    | One film or show in full, with its seasons and diary        |
| `GET /api/v1/watching/titles/{id}/seasons/{seasonNumber}`        | 1    | The episodes of a season, and which are watched             |
| `PUT /api/v1/watching/titles/{id}/status`                        | 1    | Add to the watchlist, or move: watching, finished and so on |
| `PATCH /api/v1/watching/titles/{id}`                             | 1    | Rating, heart, who sees it                                  |
| `DELETE /api/v1/watching/titles/{id}`                            | 1    | Remove it with all its history                              |
| `POST /api/v1/watching/titles/{id}/episode-marks`                | 1    | Mark an episode, a season, or everything up to an episode   |
| `PUT /api/v1/watching/titles/{id}/seasons/{seasonNumber}/rating` | 1    | Rate a season                                               |
| `GET /api/v1/watching/diary`                                     | 1    | The diary, by the day watched                               |
| `POST /api/v1/watching/diary`                                    | 1    | Log a watch                                                 |
| `GET /api/v1/watching/diary/{id}`                                | 1    | One diary entry                                             |
| `PATCH /api/v1/watching/diary/{id}`                              | 1    | Edit it                                                     |
| `DELETE /api/v1/watching/diary/{id}`                             | 1    | Delete it                                                   |
| `GET /api/v1/watching/top-picks`                                 | 1    | The four favorite films, and shows                          |
| `PUT /api/v1/watching/top-picks/{kind}`                          | 1    | Choose them                                                 |
| `GET /api/v1/watching/stats`                                     | 1    | A year in numbers                                           |
| `POST /api/v1/watching/titles`                                   | 2    | Add a title by its TMDB number                              |
| `GET /api/v1/watching/statistics`                                | 2    | Any time in numbers, with a chart                           |
| `/api/v1/watching/imports` and below                             | 2    | [Import from Letterboxd](#imports)                          |

**Not in this API**, because Kamille does not have it: single reading sittings (from page 40 to
60 this evening), lists or shelves of one's own, recommendations, a friend's shelf, bringing back
what was deleted, episode ratings, where to stream something, and trailers.

**Only on the website:** connecting Hardcover, which signs in there. Open the `manageUrl` of
[the connection](#get-apiv1booksconnection). The app can [disconnect](connections.md#delete-apiv1connectionsservice) it.

## Shared rules

### Which id to send

A book, film or show is **the same thing for every account**, so the app never makes an id for
one. It takes the `id` from a search or a list and uses it in the address.

| Thing        | `id`                                                                                |
| ------------ | ----------------------------------------------------------------------------------- |
| Book         | From the book catalogue, such as `312460`. Text, not a UUID                         |
| Film or show | A UUID of Kamille's, from `/watching/search`. Not the TMDB id, which is in `tmdbId` |
| Season       | Its `seasonNumber`. 0 is the specials                                               |
| Episode      | Its `seasonNumber` and `episodeNumber`                                              |
| Read         | A UUID. **The app makes it** for `POST /books/{id}/reads`                           |
| Diary entry  | A UUID. **The app makes it** for `POST /watching/diary`                             |

An account has a book or title at most once. Adding it again only moves it, so two devices that
add the same book offline end up with one.

- A book's `id` can change when the catalogue merges two records of one book. The old one then
  answers 404: load the list again.
- A title that nobody has added can leave Kamille's catalogue after about 5 months. Then its
  `id` answers 404: search again.

### Days

`watchedOn`, `startedOn`, `finishedOn` and the like are calendar days, `YYYY-MM-DD`, from
`1900-01-01` to `2100-12-31`, as the person lived them. They have no time zone, so do not convert
them. **The app decides the day**, from the phone's clock and zone, and sends it. Kamille stores
it as it is and does not check that it is in the past, or that a book was started before it was
finished: the app should.

**When a day is not known, it is `null`.** For something that lies back, ask. Offer today,
yesterday, a calendar and "I don't remember". The website asks:

- when a book goes straight to `read` without having been `reading`: "When did you finish?"
- when a whole season or everything up to an episode is marked: "When did you watch these?"

It does not ask when a book being read is finished, or one episode is ticked: that is today.
Something with no day is not in the statistics. Episodes and finished books without one are not
in the Feed either; a diary entry without one is there on the day it was logged.

Swift leaves `nil` out of JSON. In a `POST` that is fine and means `null`, [as
everywhere](../api-v1.md#sending-a-change), **except for `watchedOn`** of a new diary entry and of
episodes marked as watched: there a missing one gets 422, so that no day is lost by accident. Write
the `null` out when the person does not know the day. In a `PATCH` a field that is left out stays
as it is, and in a `PUT` a missing one gets 422: write the `null` out in both. Only a
[version](#two-edits-at-once-version) may always be left out.

### Ratings

Stars from 0.5 to 5 in steps of 0.5, for books and titles alike. `null` is not rated. Another
number gets 422.

### Who sees it: `visibility`

| Value     | Meaning                                                                                                                    |
| --------- | -------------------------------------------------------------------------------------------------------------------------- |
| `private` | Only the account                                                                                                           |
| `friends` | Friends see it in their Feed: a book when started and finished, a watch with its rating and review                         |
| `public`  | For now the same as `friends`. The website does not offer it for a title that does not have it yet, and nor should the app |

**New books are always `private`**; there is no setting for them. **New films and shows get the
account's default**, however they are added: by a status, a diary entry or an import. It is
`privacy.moviesAndTv.defaultVisibility` in `GET /api/v1/settings`, and `PATCH
/api/v1/settings/privacy` changes it, also for all titles at once: see
[Settings](settings.md#privacy-and-sharing). `privateNotes` of a book are never shown to anyone
else.

### Changing things

Writes follow [sending a change](../api-v1.md#sending-a-change) and [retrying
safely](../api-v1.md#retrying-safely): every one needs an `Idempotency-Key`. Besides that:

- **Last write wins, unless the app sends a `version`.** See
  [below](#two-edits-at-once-version). `PATCH` changes only what is sent, so send only what the
  person changed.
- **`DELETE` can not be undone. Ask the person first**, and say what goes: each `DELETE` below
  names the numbers for that, which the app has already.
- **A write to a book answers with the whole book**, and one to a title with the whole title,
  as their `GET` does, unless it says otherwise. Replace the stored copy with it.
- `DELETE` answers **204** without a body, and a retry of it 204 again. 404 means that something
  else had already deleted it: treat it as done.
- Text is at most 20,000 characters in `review` and `privateNotes`.
- Send queued changes to one book or title in order.

### Two edits at once: `version`

A book, a read, a title's `entry`, a season's rating and a diary entry each have a `version`, a
whole number that goes up when that thing changes. Sending it is **optional**, and `null` is the
same as leaving it out:

- **Send it when the person edited text**: a `review` or `privateNotes`. Send the version of what
  was on the screen when they began. If it was changed elsewhere since, nothing is saved, and the
  answer is 409 `version_conflict`.
- **Leave it out for what takes one tap**: a status, the progress, a rating, the heart, an
  episode. Then the last write wins.

| Write                                                                              | Where                       | Which version it is                   |
| ---------------------------------------------------------------------------------- | --------------------------- | ------------------------------------- |
| `PUT /books/{id}/status`, `PATCH /books/{id}`                                      | `version` in the body       | The book's `version`                  |
| `DELETE /books/{id}`                                                               | `?version=` in the address  | The book's `version`                  |
| `POST /books/{id}/reads`                                                           | `bookVersion` in the body   | The book's `version`                  |
| `PUT /books/{id}/progress`                                                         | `readVersion` in the body   | The `version` of the read in progress |
| `PATCH /books/{id}/reads/{readId}`                                                 | `version` in the body       | The read's `version`                  |
| `DELETE /books/{id}/reads/{readId}`                                                | `?version=` in the address  | The read's `version`                  |
| `PUT /titles/{id}/status`, `PATCH /titles/{id}`, `POST /titles/{id}/episode-marks` | `version` in the body       | `entry.version`                       |
| `DELETE /titles/{id}`                                                              | `?version=` in the address  | `entry.version`                       |
| `PUT /titles/{id}/seasons/{n}/rating`                                              | `ratingVersion` in the body | The season's `ratingVersion`          |
| `POST /diary`                                                                      | `titleVersion` in the body  | `entry.version` of the title          |
| `PATCH /diary/{id}`                                                                | `version` in the body       | The diary entry's `version`           |
| `DELETE /diary/{id}`                                                               | `?version=` in the address  | The diary entry's `version`           |

A book's `version` does not go up when only a read of it changes, nor a title's when only its
diary does. The 409 has the thing as it is now in `current`: the whole book, the title in full, or
the diary entry, whichever a 200 of that route would have. So the app does not have to load it
again to show both texts.

<!-- example: version-conflict -->

```json
{
  "error": {
    "code": "version_conflict",
    "message": "This changed since you loaded it. Refresh and try again.",
    "current": {
      "id": "4c5d6e7f-8091-4a2b-b3c4-d5e6f7081920",
      "title": {
        "id": "8d1e5f20-7a6b-4c3d-9e8f-0a1b2c3d4e5f",
        "kind": "movie",
        "title": "Arrival",
        "year": 2016,
        "directors": ["Denis Villeneuve"],
        "runtimeMinutes": 116,
        "posterUrl": "https://image.tmdb.org/t/p/w342/arrival.jpg",
        "posterId": "arrival.jpg",
        "isFavorite": true
      },
      "seasonNumber": null,
      "watchedOn": "2026-12-13",
      "loggedAt": "2026-12-14T07:58:22.000Z",
      "rating": 4.5,
      "isRewatch": true,
      "review": "Knew the ending, cried anyway.",
      "tags": ["rewatch", "sci-fi"],
      "version": 2
    }
  }
}
```

The key is looked at first, so a retry of a write that went through is never a conflict. On a
conflict, take `current`. If the text the person edited is the same in it as before the edit, send
the edit again with the new version and a **new** key. Else show both and let the person choose.

### Spoilers, adult titles and hidden books

- A book review has `reviewHasSpoilers`. Friends then see the review only after they ask for it.
  Reviews in the film diary have no such mark.
- Overviews and episode names are TMDB's and can give things away. Kamille hides none of them.
  Consider hiding the name of an episode that is not watched yet.
- Titles that TMDB marks as adult are not found by the search. Books have no such mark.
- A book can be hidden in Hardcover, with the status `ignored`. It is in no list and no count.
  Asked for by its `id`, and in the search, it says `ignored`, and `PUT .../status` brings it
  back. The app can not hide one.

### Pictures

Load them **without the token**; never send it to them. `null` means there is no picture. Show
the title instead.

| Field            | Whose address                                                                                                                           | Size                   |
| ---------------- | --------------------------------------------------------------------------------------------------------------------------------------- | ---------------------- |
| `coverUrl`       | Kamille's storage, for a book somebody added. Until Kamille has its copy, and in the search: the book catalogue's, which is Hardcover's | Differs. About 2:3     |
| `posterUrl`      | TMDB's image host, `image.tmdb.org`                                                                                                     | 342 pixels wide, 2:3   |
| `largePosterUrl` | The same                                                                                                                                | 780 pixels wide, 2:3   |
| `backdropUrl`    | The same                                                                                                                                | 1280 pixels wide, 16:9 |
| `imageUrl`       | Of [an import](#imports): as `coverUrl` for a book, as `posterUrl` for a film                                                           | As that one            |

**Keep a picture by its id**: `coverId`, `posterId`, `backdropId` or `imageId`, which stands next to
the address and is `null` when that is. It is text of at most 100 characters, and only good for
comparing. It is the same in every answer and on every phone, also when the address is a new one, and
**another picture has another id**: so when it is the one the app has a picture for, there is nothing
to load. `posterUrl` and `largePosterUrl` are one picture in two sizes and share `posterId`; add the
size to the key. A book's cover in the search can have another id than the same book on the shelf,
because they are two copies.

| From              | How long the address works                                          | May the app keep the picture?                                                                         |
| ----------------- | ------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------- |
| Kamille's storage | Can end after 3 days. Load the book again instead of storing it     | Yes, for as long as the account has the book. Keep it by `coverId`, not by the address, which changes |
| Hardcover         | Not promised                                                        | For the search only as long as an ordinary web cache does; for a book, as above                       |
| `image.tmdb.org`  | Until TMDB replaces the picture. Then the title has another address | Yes, by its id, but **at most 6 months** from when it was loaded. TMDB's terms do not allow longer    |

Do not test for the host names of Kamille's storage and Hardcover: they can change. There are no
pictures of episodes or people.

### Where the data comes from

**Films and shows: TMDB. The app must show its credit.** The website shows TMDB's logo with this
sentence below it, at the bottom of the side column of Movies & TV:

> This product uses the TMDB API but is not endorsed or certified by TMDB.

Show the same sentence, word for word, with the logo where films and shows are, such as at the
bottom of the Movies & TV screen, and in the app's About screen. The logo is at
`https://kamille.app/assets/tmdb.svg`; put a copy in the app, do not recolor it, and keep it
less prominent than Kamille's own.

TMDB's terms do not allow its data to be kept for more than 6 months. That goes for
titles, episodes, posters and backdrops alike: delete what was not loaded again in that time.

**Books: Hardcover.** The website names it in the search field ("Hardcover catalog") and links
each book to its page there: that is `hardcoverUrl`. Do the same.

An account can connect Hardcover, on the website; [`GET
/books/connection`](#get-apiv1booksconnection) says how it is doing. Its books are then kept the same in
both. A change here is sent there shortly after, and changes there come with the next sync, so a
book can change, come and go without the app. `isSyncedWithHardcover` says that a book is in both. **Deleting it
in Kamille deletes it in Hardcover too**, so say that when asking.
A book that was deleted in Hardcover goes here too, unless it has a change that was not sent yet. Then it is
added to Hardcover again.

## Errors

They have the shape described in [`../api-v1.md`](../api-v1.md#errors). Every route can send 401
`unauthorized`, 422 `invalid_request`, 429 `rate_limited` and 500 `internal_error`, and every
write 409 `idempotency_key_reused`. They are not repeated below. Besides them:

| Status | `code`                    | When                                                                                                                |
| ------ | ------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| 404    | `not_found`               | The account does not have that book, read or diary entry, or there is no such title or season                       |
| 409    | `id_taken`                | The `id` of a new read or diary entry is already in use                                                             |
| 409    | `version_conflict`        | It changed since the version that was sent. `current` has it as it is now                                           |
| 409    | `not_added`               | The account does not have the title. Add it with `PUT /watching/titles/{id}/status` first                           |
| 409    | `not_reading`             | Progress for a book that is not being read. Move it to `reading` first                                              |
| 409    | `read_in_progress`        | The book already has a read that is not finished. There can be only one                                             |
| 409    | `duplicate_read`          | The dates would make a read the same as another one of the book                                                     |
| 409    | `hidden_by_admin`         | An admin hid what the account posted about it, so `visibility` can only be `private` for now. The `message` says so |
| 409    | `not_aired`               | None of the episodes to mark has aired yet                                                                          |
| 409    | `hardcover_not_connected` | The catalogue is only open to accounts with Hardcover. The person can connect it on the website                     |
| 409    | `hardcover_reconnect`     | Hardcover has to be connected again, on the website                                                                 |
| 409    | `import_running` and more | See [imports](#imports)                                                                                             |
| 503    | `unavailable`             | TMDB or Hardcover did not answer, and Kamille has nothing stored to show instead. Try again later                   |

A write that could not reach Hardcover's own copy of the library is not an error: Kamille sends
it later.

## Books

### The book

What every book route answers with. The list has the same fields as a single book.

<!-- example: book -->

```json
{
  "id": "312460",
  "title": "Dune",
  "subtitle": null,
  "authors": ["Frank Herbert"],
  "series": {
    "name": "Dune",
    "position": "1"
  },
  "year": 1965,
  "pageCount": 612,
  "audioSeconds": null,
  "isbn13": "9780441172719",
  "coverUrl": "https://storage.example/covers/dune.jpg?signature=...",
  "coverId": "7e1f2a3b-4c5d-4e6f-8a9b-0c1d2e3f4a5b",
  "hardcoverUrl": "https://hardcover.app/books/dune",
  "status": "reading",
  "progressPercent": 35,
  "currentPage": 214,
  "currentSeconds": null,
  "lastFinishedOn": "2019-08-04",
  "lastFinishedOnPrecision": "day",
  "rating": 4.5,
  "review": "Better the second time.",
  "reviewHasSpoilers": false,
  "privateNotes": "Lent to Alex in 2020.",
  "isOwned": true,
  "visibility": "friends",
  "isSyncedWithHardcover": false,
  "addedAt": "2026-12-01T19:12:40.000Z",
  "version": 5,
  "reads": [
    {
      "id": "5e0c7a52-3f7e-4b0e-9a63-0a4c1f2d7b11",
      "startedOn": null,
      "finishedOn": "2019-08-04",
      "finishedOnPrecision": "day",
      "pausedOn": null,
      "currentPage": null,
      "currentSeconds": null,
      "progressPercent": 100,
      "version": 1
    },
    {
      "id": "b4a1d6f8-90c2-4a57-8e1f-6d2b3c4e5f60",
      "startedOn": "2026-12-01",
      "finishedOn": null,
      "finishedOnPrecision": null,
      "pausedOn": null,
      "currentPage": 214,
      "currentSeconds": null,
      "progressPercent": 35,
      "version": 6
    }
  ]
}
```

| Field                         | Type         | Null | Meaning                                                                                                                                                                                                                                                                                                |
| ----------------------------- | ------------ | ---- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `id`                          | text         | no   | See [which id to send](#which-id-to-send)                                                                                                                                                                                                                                                              |
| `title`                       | text         | no   |                                                                                                                                                                                                                                                                                                        |
| `subtitle`                    | text         | yes  |                                                                                                                                                                                                                                                                                                        |
| `authors`                     | list of text | no   | Can be empty                                                                                                                                                                                                                                                                                           |
| `series`                      | object       | yes  | `name` is text and never `null`. `position` is text, such as `1` or `2.5`, and can be `null`                                                                                                                                                                                                           |
| `year`                        | whole number | yes  | First published                                                                                                                                                                                                                                                                                        |
| `pageCount`                   | whole number | yes  | Of the usual edition. The person's own can have more                                                                                                                                                                                                                                                   |
| `audioSeconds`                | whole number | yes  | How long the audiobook is                                                                                                                                                                                                                                                                              |
| `isbn13`                      | text         | yes  | Of the usual edition                                                                                                                                                                                                                                                                                   |
| `coverUrl`                    | text         | yes  | See [pictures](#pictures)                                                                                                                                                                                                                                                                              |
| `coverId`                     | text         | yes  | What to keep the cover by. See [pictures](#pictures)                                                                                                                                                                                                                                                   |
| `hardcoverUrl`                | text         | yes  | The book's page on Hardcover                                                                                                                                                                                                                                                                           |
| `status`                      | text         | no   | See below                                                                                                                                                                                                                                                                                              |
| `progressPercent`             | whole number | yes  | 0 to 100. 100 when the `status` is `read`, else that of the read in progress: from the page, or for an audiobook from `currentSeconds` and `audioSeconds`. `null`: no read is in progress, or not known, as with a page but no `pageCount`. Whether one is in progress is said by `reads`, not by this |
| `currentPage`                 | whole number | yes  | Of the read in progress. Always `null` when the `status` is `read`                                                                                                                                                                                                                                     |
| `currentSeconds`              | whole number | yes  | The same for an audiobook: how far the person has listened. Only one of this and `currentPage` is there                                                                                                                                                                                                |
| `lastFinishedOn`              | day          | yes  | The latest `finishedOn` of its `reads`                                                                                                                                                                                                                                                                 |
| `lastFinishedOnPrecision`     | text         | yes  | As `finishedOnPrecision`, for that day                                                                                                                                                                                                                                                                 |
| `rating`                      | number       | yes  | [Stars](#ratings)                                                                                                                                                                                                                                                                                      |
| `review`                      | text         | yes  | Can have several lines                                                                                                                                                                                                                                                                                 |
| `reviewHasSpoilers`           | true/false   | no   |                                                                                                                                                                                                                                                                                                        |
| `privateNotes`                | text         | yes  | Only for the account                                                                                                                                                                                                                                                                                   |
| `isOwned`                     | true/false   | no   | The person has a copy                                                                                                                                                                                                                                                                                  |
| `visibility`                  | text         | no   | See [who sees it](#who-sees-it-visibility)                                                                                                                                                                                                                                                             |
| `isSyncedWithHardcover`       | true/false   | no   | See [Hardcover](#where-the-data-comes-from)                                                                                                                                                                                                                                                            |
| `addedAt`                     | time         | no   |                                                                                                                                                                                                                                                                                                        |
| `version`                     | whole number | no   | See [two edits at once](#two-edits-at-once-version)                                                                                                                                                                                                                                                    |
| `reads`                       | list         | no   | In the order they were added. Can be empty                                                                                                                                                                                                                                                             |
| `reads[].id`                  | text         | no   |                                                                                                                                                                                                                                                                                                        |
| `reads[].startedOn`           | day          | yes  |                                                                                                                                                                                                                                                                                                        |
| `reads[].finishedOn`          | day          | yes  | `null`: not finished. At most one read is like that                                                                                                                                                                                                                                                    |
| `reads[].finishedOnPrecision` | text         | yes  | `day`, `month` or `year`: show only that much of `finishedOn`. `null` when that is `null`                                                                                                                                                                                                              |
| `reads[].pausedOn`            | day          | yes  | Since when it is paused                                                                                                                                                                                                                                                                                |
| `reads[].currentPage`         | whole number | yes  | Can be more than `pageCount` when the edition is another one: then show it without "of 612". `null` on a finished read                                                                                                                                                                                 |
| `reads[].currentSeconds`      | whole number | yes  | As the book's `currentSeconds`. `null` on a finished read                                                                                                                                                                                                                                              |
| `reads[].progressPercent`     | whole number | yes  | 100 on a finished read. 0 when nothing was saved yet                                                                                                                                                                                                                                                   |
| `reads[].version`             | whole number | no   | The read's own                                                                                                                                                                                                                                                                                         |

**A read** is one time through the book, from start to finish. Reading it again is another read.

**`status`**:

| Value            | Name on the website                                                    |
| ---------------- | ---------------------------------------------------------------------- |
| `reading`        | Currently reading                                                      |
| `want_to_read`   | Want to read                                                           |
| `read`           | Read                                                                   |
| `paused`         | Paused                                                                 |
| `did_not_finish` | Did not finish                                                         |
| `ignored`        | Not shown. See [hidden books](#spoilers-adult-titles-and-hidden-books) |

A book can be `read` with no `reads`: when it was finished is not known. Show "No finish date".

### `GET /api/v1/books?status=&sort=&limit=&cursor=`

Tier 1. The account's books.

| Parameter         | Meaning                                                                                    |
| ----------------- | ------------------------------------------------------------------------------------------ |
| `status`          | One status, or several with commas: `paused,did_not_finish`. Without it, all but `ignored` |
| `sort`            | See below. Without it: `finished` when `status` is `read` alone, else `updated`            |
| `limit`, `cursor` | As in [every list](../api-v1.md#rules-for-every-route)                                     |

| `sort`     | Order                                                                                     |
| ---------- | ----------------------------------------------------------------------------------------- |
| `updated`  | Last changed first: added, moved, rated or edited. Saving the page reached does not count |
| `finished` | By `lastFinishedOn`, newest first. Books without one come last                            |
| `added`    | By `addedAt`, newest first                                                                |
| `title`    | A to Z                                                                                    |

These are the website's orders for `read` and for the others. A book that changes while the app
loads page after page can come twice or be missed: go by `id`, and load again on a pull.

<!-- example: books -->

```json
{
  "items": [
    {
      "id": "427212",
      "title": "The Left Hand of Darkness",
      "subtitle": null,
      "authors": ["Ursula K. Le Guin"],
      "series": {
        "name": "Hainish Cycle",
        "position": "4"
      },
      "year": 1969,
      "pageCount": 304,
      "audioSeconds": null,
      "isbn13": "9780441478125",
      "coverUrl": "https://covers.example/left-hand.jpg",
      "coverId": "8ddc67993a9cdb8a142f213f45455968",
      "hardcoverUrl": "https://hardcover.app/books/the-left-hand-of-darkness",
      "status": "read",
      "progressPercent": 100,
      "currentPage": null,
      "currentSeconds": null,
      "lastFinishedOn": "2026-11-30",
      "lastFinishedOnPrecision": "day",
      "rating": 5,
      "review": null,
      "reviewHasSpoilers": false,
      "privateNotes": null,
      "isOwned": false,
      "visibility": "private",
      "isSyncedWithHardcover": false,
      "addedAt": "2026-10-19T08:00:12.000Z",
      "version": 3,
      "reads": [
        {
          "id": "0f8b7d3e-6a51-4c2d-b7e9-1a2b3c4d5e6f",
          "startedOn": "2026-11-12",
          "finishedOn": "2026-11-30",
          "finishedOnPrecision": "day",
          "pausedOn": null,
          "currentPage": null,
          "currentSeconds": null,
          "progressPercent": 100,
          "version": 2
        }
      ]
    }
  ],
  "nextCursor": null
}
```

**422**: an unknown `status` or `sort`, or a `cursor` of another list or `sort`.

### `GET /api/v1/books/counts`

Tier 1. For the numbers next to the statuses.

<!-- example: book-counts -->

```json
{
  "reading": 1,
  "want_to_read": 0,
  "read": 1,
  "paused": 0,
  "did_not_finish": 0
}
```

All five are always there, as whole numbers.

### `GET /api/v1/books/search?q=`

Tier 1. Find a book to add. `q` is a title or author, or both, 1 to 200 characters once trimmed.

<!-- example: book-search -->

```json
{
  "items": [
    {
      "id": "312460",
      "title": "Dune",
      "authors": ["Frank Herbert"],
      "year": 1965,
      "pageCount": 612,
      "coverUrl": "https://covers.example/dune.jpg",
      "coverId": "d03902f37e8f0b74949bfe427da81ee0",
      "status": "reading"
    },
    {
      "id": "379631",
      "title": "Dune Messiah",
      "authors": ["Frank Herbert"],
      "year": 1969,
      "pageCount": 337,
      "coverUrl": null,
      "coverId": null,
      "status": null
    }
  ],
  "nextCursor": null
}
```

`title`, `authors` and `id` are never `null`. `year`, `pageCount`, `coverUrl` and `coverId` can be. `status`
is the one the account's own copy has, and `null` when it does not have the book. Best match
first. There are no more pages: `nextCursor` is always `null`, and `limit` is ignored.

- Wait until the person pauses for about 300 ms, and cancel the request before.
- **429** after 20 searches in a minute, or when Hardcover is busy. While Hardcover is slow or
  down, the answer can also be a 200 with only the books Kamille knows already.
- **409 `hardcover_not_connected`**, **409 `hardcover_reconnect`**, **503 `unavailable`**.

### `GET /api/v1/books/{id}`

Tier 1. One of the account's books, as [above](#the-book). **404** when the account does not have
it: a book that was only found by the search has no more to show than its search result.

### `PUT /api/v1/books/{id}/status`

Tier 1. Adds the book with this status, or moves it.

<!-- example: book-status-request -->

```json
{ "status": "read", "date": "2026-12-20" }
```

| Field     | Type         | Null | Meaning                                                   |
| --------- | ------------ | ---- | --------------------------------------------------------- |
| `status`  | text         | no   | Any but `ignored`                                         |
| `date`    | day          | yes  | The day it happened. **Required**; what it means is below |
| `version` | whole number | yes  | [Optional](#two-edits-at-once-version)                    |

| `status`         | What happens, and what `date` is                                                                                                                                                                                                                                                                             |
| ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `reading`        | Goes on with the read in progress, also a paused one, and `date` is not used. Without one, a new read starts on `date`, or on an unknown day with `null`. So for a book that is `read`, this is reading it again                                                                                             |
| `read`           | Finishes the read in progress on `date`. Without one, adds a read that finished on `date`, with no start. With `null`, the book is `read` and when is not known. If it has a finished read already and none in progress, only the status changes: use [`POST .../reads`](#post-apiv1booksidreads) to add one |
| `paused`         | Pauses the read in progress since `date`; with `null`, since today in the account's saved time zone. It keeps its progress. Without one, only the status changes                                                                                                                                             |
| `want_to_read`   | Only the status changes. Send `null`                                                                                                                                                                                                                                                                         |
| `did_not_finish` | The same. The read in progress stays, with the page where it ended                                                                                                                                                                                                                                           |

- **201** when the book was added, **200** when the account had it. Both with the book.
- A book that was removed before comes back with its earlier rating, review and notes, but
  without its reads.
- To give a day to a book that is `read` without one, send `read` again with the `date`.
- Adding a book can take a few seconds, because Kamille gets its details and cover first.
- **404**: the catalogue has no such book, or a `version` was sent and the account no longer has
  the book.
- **422** with `path` `date`: missing, or `null` while a read is in progress. Ask for the day.
- **429** when Hardcover is busy, **409 `hardcover_not_connected`**, **409
  `hardcover_reconnect`** and **503 `unavailable`**: only when adding. The queue can try again
  after 429 and 503.

### `PUT /api/v1/books/{id}/progress`

Tier 1. How far the read in progress is.

<!-- example: book-progress-request -->

```json
{ "unit": "page", "value": 214 }
```

| Field         | Type         | Null | Meaning                                                                                                                                          |
| ------------- | ------------ | ---- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| `unit`        | text         | no   | `page`, `percent` or, for an audiobook, `second`                                                                                                 |
| `value`       | number       | no   | A page: a whole number from 0, at most 1,000,000. A percent: 0 to 100, at most two decimals. A second: a whole number from 0, at most 10,000,000 |
| `readVersion` | whole number | yes  | [Optional](#two-edits-at-once-version)                                                                                                           |

- **200** with the book. Kamille works out the other one when it knows the `pageCount`: 35
  percent of 612 pages is page 214. Let the person choose the unit, and remember the choice on
  the phone.
- A `second` is the place in the audiobook. **It takes the place of the page, and the other way around**:
  saving a page or percent clears `currentSeconds`, so that there is only one place in the book.
  `progressPercent` is then of `audioSeconds`, or `null` when that is not known. The website shows
  the place but has no field for it.
- Reaching the end does not finish the book. Offer it, and send `PUT .../status` with `read`.
- **409 `not_reading`**: it has no read in progress. A paused book has one, and stays paused.

### `PATCH /api/v1/books/{id}`

Tier 1. Any of these fields:

<!-- example: book-edit-request -->

```json
{ "rating": 4.5, "review": "Better the second time." }
```

| Field               | Type         | Null | Meaning                                                                           |
| ------------------- | ------------ | ---- | --------------------------------------------------------------------------------- |
| `rating`            | number       | yes  | [Stars](#ratings)                                                                 |
| `review`            | text         | yes  | At most 20,000 characters                                                         |
| `reviewHasSpoilers` | true/false   | no   |                                                                                   |
| `privateNotes`      | text         | yes  | At most 20,000 characters                                                         |
| `isOwned`           | true/false   | no   |                                                                                   |
| `addedOn`           | day          | no   | The day it was added. `addedAt` becomes that day                                  |
| `version`           | whole number | yes  | [Optional](#two-edits-at-once-version). Send it with a `review` or `privateNotes` |
| `visibility`        | text         | no   | See [who sees it](#who-sees-it-visibility)                                        |

**200** with the book. **422** when none of them is there.

### `DELETE /api/v1/books/{id}`

Tier 1. **204**. Removes the book with its reads, and [from Hardcover
too](#where-the-data-comes-from) when `isSyncedWithHardcover`.

**Ask first**, with what the book says: how many `reads` go, whether there is a `rating` or
`review`, and Hardcover. For example: "Remove Dune? Its 2 reads are deleted, and it is also removed
from Hardcover."

`?version=` is [optional](#two-edits-at-once-version).

### `POST /api/v1/books/{id}/reads`

Tier 1. Adds a read: one from before, or a new one.

<!-- example: book-read-request -->

```json
{
  "id": "5e0c7a52-3f7e-4b0e-9a63-0a4c1f2d7b11",
  "startedOn": null,
  "finishedOn": "2019-08-04"
}
```

| Field         | Type         | Null | Meaning                                                      |
| ------------- | ------------ | ---- | ------------------------------------------------------------ |
| `id`          | text         | no   | A UUID the app makes                                         |
| `startedOn`   | day          | yes  | `null` or left out: not known                                |
| `finishedOn`  | day          | yes  | `null` or left out: not finished, so this one is in progress |
| `bookVersion` | whole number | yes  | [Optional](#two-edits-at-once-version)                       |

- **201** with the book.
- With `finishedOn`, the book becomes `read`. Also possible here, though not on the website: adding
  an earlier finished read while another one is in progress. Then the status stays.
- Without `finishedOn`, the book becomes `reading`.
- **409 `read_in_progress`**: not finished, and there is already one like that.
- **409 `id_taken`**. **404**: the account does not have the book. Add it first.

### `PATCH /api/v1/books/{id}/reads/{readId}`

Tier 1. Corrects a read. Any of these fields; what is left out stays as it is.

| Field                 | Type         | Null | Meaning                                                                                         |
| --------------------- | ------------ | ---- | ----------------------------------------------------------------------------------------------- |
| `startedOn`           | day          | yes  |                                                                                                 |
| `finishedOn`          | day          | yes  |                                                                                                 |
| `finishedOnPrecision` | text         | no   | `day`, `month` or `year`: how much of `finishedOn` is known. Send any day of that month or year |
| `pausedOn`            | day          | yes  | Since when it is paused. Only while the book is `paused`                                        |
| `version`             | whole number | yes  | [Optional](#two-edits-at-once-version)                                                          |

<!-- example: book-read-edit-request -->

```json
{ "finishedOn": "2026-12-19" }
```

- **200** with the book. `finishedOnPrecision` becomes `day` when a `finishedOn` is sent without it.
- A `finishedOn` for the read in progress finishes it, and the book becomes `read`.
- `"finishedOn": null` makes the read unfinished again, with the page it had. A book that is
  `read` becomes `reading`, and a pause from before is over (`pausedOn` is `null`): also possible
  here, though not on the website. This undoes finishing by mistake; `PUT .../status` with
  `reading` would start a new read instead.
- **409 `read_in_progress`**: made unfinished while another one is. **409 `duplicate_read`**.
- **422**: a `finishedOnPrecision` for a read without a `finishedOn`, or a `pausedOn` for a book that is
  not `paused`.

### `DELETE /api/v1/books/{id}/reads/{readId}`

Tier 1. **204**. The status of the book stays, so a `read` book can be left without a date. Load
the book again. **Ask first**, with the days of the read. `?version=` is
[optional](#two-edits-at-once-version).

### `GET /api/v1/books/stats?year=`

Tier 2. The numbers of the website's Analytics page, for one calendar year. Without `year`, this year in
the account's saved time zone.

<!-- example: book-stats -->

```json
{
  "year": 2026,
  "finishedCount": 1,
  "startedCount": 2,
  "pageCount": 304,
  "averageRating": 5,
  "readingCount": 1
}
```

| Field           | Type         | Null | Meaning                                                      |
| --------------- | ------------ | ---- | ------------------------------------------------------------ |
| `year`          | whole number | no   |                                                              |
| `finishedCount` | whole number | no   | Reads finished that year. A book finished twice counts twice |
| `startedCount`  | whole number | no   |                                                              |
| `pageCount`     | whole number | no   | The `pageCount` of those books added up, not the pages read  |
| `averageRating` | number       | yes  | In stars, of the books finished that year                    |
| `readingCount`  | whole number | no   | Books that are being read **now**, whatever the `year`       |

**422**: a year that is not one, from 1900 to 2100.

### `GET /api/v1/books/statistics?interval=&from=&to=`

Tier 2. The Reading part of the website's Analytics page.

| Parameter  | Meaning                                                                                                                                          |
| ---------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| `interval` | One point for each `day`, `week` (the default; from Monday) or `month`. With `day`, `from` has to be there, and it is at most 366 days with both |
| `from`     | A day, included. Without it: from the first point there is                                                                                       |
| `to`       | A day, included. Without it: today in the account's saved time zone                                                                              |

<!-- example: book-statistics -->

```json
{
  "interval": "month",
  "from": "2026-10-01",
  "to": "2026-12-31",
  "totals": {
    "finishedCount": 1,
    "startedCount": 2,
    "pageCount": 304,
    "averageRating": 5,
    "readingCount": 1
  },
  "series": [
    {
      "date": "2026-10-01",
      "finishedCount": 0,
      "pageCount": 0
    },
    {
      "date": "2026-11-01",
      "finishedCount": 1,
      "pageCount": 304
    },
    {
      "date": "2026-12-01",
      "finishedCount": 0,
      "pageCount": 0
    }
  ]
}
```

| Field      | Type   | Null | Meaning                                                                                                                                                               |
| ---------- | ------ | ---- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `interval` | text   | no   |                                                                                                                                                                       |
| `from`     | day    | yes  | As sent. `null`: from the beginning                                                                                                                                   |
| `to`       | day    | no   |                                                                                                                                                                       |
| `totals`   | object | no   | Of the whole time, with the fields and meanings of the [year](#get-apiv1booksstatsyear). Reads without a day are not in it                                            |
| `series`   | list   | no   | Oldest first and without gaps, at most the newest 1,400: `date` is the first day of the interval, and `finishedCount` and `pageCount` are whole numbers, never `null` |

**422**: `from` after `to`, or too long for `interval=day`.

### `GET /api/v1/books/connection`

Tier 2. How Hardcover is doing. No parameters.

<!-- example: book-connection -->

```json
{
  "service": "hardcover",
  "name": "Hardcover",
  "state": "connected",
  "lastSyncedAt": "2026-12-22T18:07:09.000Z",
  "error": null,
  "manageUrl": "https://kamille.app/dashboard/integrations#hardcover",
  "isSyncing": false,
  "canSync": true,
  "canSyncAt": null,
  "canSearch": true
}
```

| Field       | Type       | Null | Meaning                                                                                                        |
| ----------- | ---------- | ---- | -------------------------------------------------------------------------------------------------------------- |
| `canSearch` | true/false | no   | Whether books can be searched and added. `false`: say that Hardcover has to be connected first, and offer that |

The others are those of [a connection in Fitness](fitness.md#get-apiv1fitnessconnections), with
the same meaning. The person connects and reconnects at `manageUrl`, in the browser. Load this again when
the app comes back. The app can [disconnect](connections.md#delete-apiv1connectionsservice) it itself.

### `POST /api/v1/books/sync`

Tier 2. Reads what changed in Hardcover, and sends there what is waiting. No body and no
`Idempotency-Key`. Kamille does it by itself every 15 minutes, so this is only for a button or a pull to
refresh.

<!-- example: book-sync -->

```json
{
  "connection": {
    "service": "hardcover",
    "name": "Hardcover",
    "state": "connected",
    "lastSyncedAt": "2026-12-22T18:31:07.000Z",
    "error": null,
    "manageUrl": "https://kamille.app/dashboard/integrations#hardcover",
    "isSyncing": false,
    "canSync": true,
    "canSyncAt": null
  },
  "changes": {
    "addedCount": 2,
    "updatedCount": 1,
    "unchangedCount": 41
  },
  "problems": null
}
```

`connection` is the answer of `GET /books/connection` without `canSearch`, and `changes` counts books.
What `problems` and `connection.state` say after a 200, how to wait when `changes` is `null`, and the
errors, are those of [a sync in
Fitness](fitness.md#post-apiv1fitnessconnectionsservicesync). Books that
were deleted in Hardcover go here too and are not counted, so load the open list again after every sync.

### `GET /api/v1/books/syncs?limit=&cursor=&include=`

Tier 2. The history of those syncs, with the parameters and fields of [the one in
Fitness](fitness.md#get-apiv1fitnessconnectionsservicesyncslimitcursorinclude).

## Movies & TV

### The title

A film or a show, in lists and in the search. [One title in
full](#get-apiv1watchingtitlesid) has more fields.

<!-- example: title -->

```json
{
  "id": "c2f7a9b1-4d3e-4f60-8a7b-9c0d1e2f3a4b",
  "kind": "tv",
  "title": "Severance",
  "originalTitle": "Severance",
  "year": 2022,
  "releaseDate": "2022-02-17",
  "runtimeMinutes": null,
  "overview": "Mark leads a team of office workers whose memories have been surgically divided between their work and personal lives.",
  "genres": ["Drama", "Mystery", "Sci-Fi & Fantasy"],
  "directors": ["Dan Erickson"],
  "posterUrl": "https://image.tmdb.org/t/p/w342/severance.jpg",
  "largePosterUrl": "https://image.tmdb.org/t/p/w780/severance.jpg",
  "posterId": "severance.jpg",
  "backdropUrl": "https://image.tmdb.org/t/p/w1280/severance-wide.jpg",
  "backdropId": "severance-wide.jpg",
  "tmdbId": 95396,
  "imdbId": "tt11280740",
  "entry": {
    "status": "watching",
    "rating": 4.5,
    "isFavorite": true,
    "topPickPosition": null,
    "visibility": "friends",
    "watchCount": 1,
    "watchedEpisodeCount": 12,
    "seasonRatingCount": 1,
    "lastWatchedOn": "2026-11-20",
    "addedAt": "2026-11-02T20:15:09.000Z",
    "progress": {
      "watchedEpisodeCount": 12,
      "airedEpisodeCount": 19,
      "seasons": [
        {
          "seasonNumber": 1,
          "watchedEpisodeCount": 9,
          "airedEpisodeCount": 9
        },
        {
          "seasonNumber": 2,
          "watchedEpisodeCount": 3,
          "airedEpisodeCount": 10
        }
      ]
    },
    "nextEpisode": {
      "seasonNumber": 2,
      "episodeNumber": 4,
      "name": "Woe's Hollow",
      "airDate": "2025-02-06"
    },
    "upcomingEpisode": null,
    "version": 9
  }
}
```

| Field                                              | Type         | Null | Meaning                                                                                  |
| -------------------------------------------------- | ------------ | ---- | ---------------------------------------------------------------------------------------- |
| `id`                                               | text         | no   | See [which id to send](#which-id-to-send)                                                |
| `kind`                                             | text         | no   | `movie` or `tv`                                                                          |
| `title`                                            | text         | no   | In English where TMDB has it                                                             |
| `originalTitle`                                    | text         | yes  |                                                                                          |
| `year`                                             | whole number | yes  |                                                                                          |
| `releaseDate`                                      | day          | yes  | Of a show, its first episode                                                             |
| `runtimeMinutes`                                   | whole number | yes  | Of a show, a usual episode                                                               |
| `overview`                                         | text         | yes  |                                                                                          |
| `genres`                                           | list of text | no   | Can be empty                                                                             |
| `directors`                                        | list of text | no   | Of a show, its creators. Can be empty                                                    |
| `posterUrl`, `largePosterUrl`                      | text         | yes  | See [pictures](#pictures). Both or neither                                               |
| `posterId`                                         | text         | yes  | What to keep both by. See [pictures](#pictures)                                          |
| `backdropUrl`                                      | text         | yes  |                                                                                          |
| `backdropId`                                       | text         | yes  | What to keep it by                                                                       |
| `tmdbId`                                           | whole number | no   | Its number on TMDB, among films or among shows                                           |
| `imdbId`                                           | text         | yes  |                                                                                          |
| `entry`                                            | object       | yes  | What the account did with it. `null`: it has not added it                                |
| `entry.status`                                     | text         | no   | See below                                                                                |
| `entry.rating`                                     | number       | yes  | [Stars](#ratings), for the whole film or show                                            |
| `entry.isFavorite`                                 | true/false   | no   | The heart. The website calls it "Like". Not the same as [top picks](#top-picks)          |
| `entry.topPickPosition`                            | whole number | yes  | 1 to 4 when it is a [top pick](#top-picks)                                               |
| `entry.visibility`                                 | text         | no   | See [who sees it](#who-sees-it-visibility)                                               |
| `entry.watchCount`                                 | whole number | no   | Diary entries it has. 0 for a film that was only marked as watched                       |
| `entry.watchedEpisodeCount`                        | whole number | no   | All episodes marked as watched, also specials. 0 for a film                              |
| `entry.seasonRatingCount`                          | whole number | no   | Seasons the account rated                                                                |
| `entry.lastWatchedOn`                              | day          | yes  | The latest day in its diary entries. Ticked episodes do not count                        |
| `entry.addedAt`                                    | time         | no   |                                                                                          |
| `entry.progress`                                   | object       | yes  | Only for a show. Both counts are whole numbers, without specials                         |
| `entry.progress.seasons`                           | list         | no   | The same two counts of each season, by `seasonNumber`, without specials                  |
| `entry.nextEpisode`                                | object       | yes  | The first aired episode that is not watched, without specials                            |
| `entry.nextEpisode.seasonNumber`, `.episodeNumber` | whole number | no   |                                                                                          |
| `entry.nextEpisode.name`                           | text         | yes  | Show "Episode 4" when it is `null`                                                       |
| `entry.nextEpisode.airDate`                        | day          | yes  |                                                                                          |
| `entry.upcomingEpisode`                            | object       | yes  | The first episode that has not aired yet but has a day. The same fields as `nextEpisode` |
| `entry.version`                                    | whole number | no   | See [two edits at once](#two-edits-at-once-version)                                      |

With no `nextEpisode`, show the `upcomingEpisode` and its day, or "Caught up" when there is
neither.

**A show without `progress` is still being loaded.** Kamille gets the episodes from TMDB in the
background when a show is new. `progress`, `nextEpisode` and `upcomingEpisode` are `null` until
then. Do not show "Caught up"; load it again after some seconds.

**Facts can be missing for the same reason.** A title that was only found by the search has no
`runtimeMinutes`, `genres`, `directors` or `imdbId` until it is opened once with
[`GET /titles/{id}`](#get-apiv1watchingtitlesid). Old facts are renewed in the background. If
TMDB can not be reached for half a year, everything but the `title` becomes `null`, and what the
account did stays.

**`status`**:

| Value       | `kind`  | Name on the website                  |
| ----------- | ------- | ------------------------------------ |
| `watchlist` | both    | Watchlist                            |
| `watched`   | `movie` | Watched                              |
| `watching`  | `tv`    | Watching                             |
| `paused`    | `tv`    | Paused. In the list with `watching`  |
| `finished`  | `tv`    | Finished                             |
| `dropped`   | `tv`    | Dropped. In the list with `finished` |

Some changes move a title on their own. They are described at their routes, and the answer has
the new status:

- Logging, rating or hearting a film on the watchlist makes it `watched`.
- The first episode marked makes a show on the watchlist `watching`. When all aired episodes of
  a show that has ended are watched, it becomes `finished`, unless it was `dropped`. Taking one
  back makes a `finished` show `watching`.

### `GET /api/v1/watching/titles?kind=&status=&isFavorite=&sort=&limit=&cursor=`

Tier 1. The titles the account has added.

| Parameter         | Meaning                                                                |
| ----------------- | ---------------------------------------------------------------------- |
| `kind`            | `movie` or `tv`. Without it, both                                      |
| `status`          | One status, or several with commas: `watching,paused`. Without it, all |
| `isFavorite`      | `true`: only those with a heart                                        |
| `sort`            | See below. Without it, `updated`                                       |
| `limit`, `cursor` | As in [every list](../api-v1.md#rules-for-every-route)                 |

| `sort`    | Order                                                                                                            |
| --------- | ---------------------------------------------------------------------------------------------------------------- |
| `updated` | Last changed first: added, moved, rated, an episode marked                                                       |
| `watched` | By `lastWatchedOn`, newest first, then by title. Those without a day last. The website's order for watched films |
| `rating`  | Best first. Not rated last                                                                                       |
| `title`   | A to Z                                                                                                           |

| Screen            | Parameters                               |
| ----------------- | ---------------------------------------- |
| Film watchlist    | `kind=movie&status=watchlist`            |
| Watched films     | `kind=movie&status=watched&sort=watched` |
| Shows in progress | `kind=tv&status=watching,paused`         |
| Finished shows    | `kind=tv&status=finished,dropped`        |

<!-- example: titles -->

```json
{
  "items": [
    {
      "id": "8d1e5f20-7a6b-4c3d-9e8f-0a1b2c3d4e5f",
      "kind": "movie",
      "title": "Arrival",
      "originalTitle": "Arrival",
      "year": 2016,
      "releaseDate": "2016-11-10",
      "runtimeMinutes": 116,
      "overview": "Taking place after alien crafts land around the world, an expert linguist is recruited by the military to determine whether they come in peace or are a threat.",
      "genres": ["Drama", "Science Fiction", "Mystery"],
      "directors": ["Denis Villeneuve"],
      "posterUrl": "https://image.tmdb.org/t/p/w342/arrival.jpg",
      "largePosterUrl": "https://image.tmdb.org/t/p/w780/arrival.jpg",
      "posterId": "arrival.jpg",
      "backdropUrl": "https://image.tmdb.org/t/p/w1280/arrival-wide.jpg",
      "backdropId": "arrival-wide.jpg",
      "tmdbId": 329865,
      "imdbId": "tt2543164",
      "entry": {
        "status": "watched",
        "rating": 4.5,
        "isFavorite": true,
        "topPickPosition": 1,
        "visibility": "friends",
        "watchCount": 2,
        "watchedEpisodeCount": 0,
        "seasonRatingCount": 0,
        "lastWatchedOn": "2026-12-13",
        "addedAt": "2026-01-05T21:40:00.000Z",
        "progress": null,
        "nextEpisode": null,
        "upcomingEpisode": null,
        "version": 4
      }
    }
  ],
  "nextCursor": null
}
```

`entry` is never `null` here.

### `GET /api/v1/watching/counts`

Tier 1.

<!-- example: watching-counts -->

```json
{
  "movie": {
    "watchlist": 1,
    "watched": 1
  },
  "tv": {
    "watchlist": 0,
    "watching": 1,
    "finished": 0,
    "paused": 0,
    "dropped": 0
  }
}
```

All are always there, as whole numbers.

### `GET /api/v1/watching/search?q=&kind=&year=`

Tier 1. Find a film or show. `q` is 1 to 200 characters once trimmed. `kind` (`movie` or `tv`)
and `year` (four digits; of a show, its first) are optional and make it more exact.

<!-- example: title-search -->

```json
{
  "items": [
    {
      "id": "3b9a6c1d-2e4f-4a5b-8c7d-6e5f4a3b2c1d",
      "kind": "movie",
      "title": "Blade Runner 2049",
      "originalTitle": "Blade Runner 2049",
      "year": 2017,
      "releaseDate": "2017-10-04",
      "runtimeMinutes": null,
      "overview": "Thirty years after the events of the first film, a new blade runner unearths a long-buried secret.",
      "genres": [],
      "directors": [],
      "posterUrl": "https://image.tmdb.org/t/p/w342/blade-runner-2049.jpg",
      "largePosterUrl": "https://image.tmdb.org/t/p/w780/blade-runner-2049.jpg",
      "posterId": "blade-runner-2049.jpg",
      "backdropUrl": "https://image.tmdb.org/t/p/w1280/blade-runner-2049-wide.jpg",
      "backdropId": "blade-runner-2049-wide.jpg",
      "tmdbId": 335984,
      "imdbId": null,
      "entry": null
    }
  ],
  "nextCursor": null
}
```

At most 40 [titles](#the-title), best match first. `entry` shows whether the account has it.
There are no more pages: `nextCursor` is always `null`, and `limit` is ignored.

- Wait until the person pauses for about 300 ms, and cancel the request before.
- After 20 searches in a minute (60 while a Letterboxd import is `ready`), and while TMDB is slow or down, the answer is a 200 with only
  what Kamille knows already. When that is nothing, it is **429 `rate_limited`** or **503
  `unavailable`**; wait `Retry-After` seconds when there is one. The website's searches count too.

### `GET /api/v1/watching/titles/{id}`

Tier 1. One film or show in full, whether the account has added it or not. The first time
anybody opens a title it can take a second, because Kamille asks TMDB. If TMDB does not answer
within 7 seconds, what is known is returned, and the rest is there when the title is opened again.

All fields of [a title](#the-title), and these:

<!-- example: title-details -->

```json
{
  "id": "c2f7a9b1-4d3e-4f60-8a7b-9c0d1e2f3a4b",
  "kind": "tv",
  "title": "Severance",
  "originalTitle": "Severance",
  "year": 2022,
  "releaseDate": "2022-02-17",
  "runtimeMinutes": null,
  "overview": "Mark leads a team of office workers whose memories have been surgically divided between their work and personal lives.",
  "genres": ["Drama", "Mystery", "Sci-Fi & Fantasy"],
  "directors": ["Dan Erickson"],
  "posterUrl": "https://image.tmdb.org/t/p/w342/severance.jpg",
  "largePosterUrl": "https://image.tmdb.org/t/p/w780/severance.jpg",
  "posterId": "severance.jpg",
  "backdropUrl": "https://image.tmdb.org/t/p/w1280/severance-wide.jpg",
  "backdropId": "severance-wide.jpg",
  "tmdbId": 95396,
  "imdbId": "tt11280740",
  "entry": {
    "status": "watching",
    "rating": 4.5,
    "isFavorite": true,
    "topPickPosition": null,
    "visibility": "friends",
    "watchCount": 1,
    "watchedEpisodeCount": 12,
    "seasonRatingCount": 1,
    "lastWatchedOn": "2026-11-20",
    "addedAt": "2026-11-02T20:15:09.000Z",
    "progress": {
      "watchedEpisodeCount": 12,
      "airedEpisodeCount": 19,
      "seasons": [
        {
          "seasonNumber": 1,
          "watchedEpisodeCount": 9,
          "airedEpisodeCount": 9
        },
        {
          "seasonNumber": 2,
          "watchedEpisodeCount": 3,
          "airedEpisodeCount": 10
        }
      ]
    },
    "nextEpisode": {
      "seasonNumber": 2,
      "episodeNumber": 4,
      "name": "Woe's Hollow",
      "airDate": "2025-02-06"
    },
    "upcomingEpisode": null,
    "version": 9
  },
  "originalLanguage": "en",
  "countries": ["United States of America"],
  "cast": [
    {
      "name": "Adam Scott",
      "character": "Mark Scout"
    },
    {
      "name": "Britt Lower",
      "character": "Helly Riggs"
    }
  ],
  "showStatus": "returning",
  "seasons": [
    {
      "seasonNumber": 1,
      "name": "Season 1",
      "airDate": "2022-02-17",
      "episodeCount": 9,
      "posterUrl": "https://image.tmdb.org/t/p/w342/severance-1.jpg",
      "posterId": "severance-1.jpg",
      "rating": 5,
      "ratingVersion": 1,
      "watchedEpisodeCount": 9,
      "airedEpisodeCount": 9
    },
    {
      "seasonNumber": 2,
      "name": "Season 2",
      "airDate": "2025-01-16",
      "episodeCount": 10,
      "posterUrl": "https://image.tmdb.org/t/p/w342/severance-2.jpg",
      "posterId": "severance-2.jpg",
      "rating": null,
      "ratingVersion": null,
      "watchedEpisodeCount": 3,
      "airedEpisodeCount": 10
    }
  ],
  "diary": [
    {
      "id": "e7d6c5b4-a392-4817-8f6e-5d4c3b2a1908",
      "seasonNumber": 1,
      "watchedOn": "2026-11-20",
      "loggedAt": "2026-11-20T22:31:05.000Z",
      "rating": 5,
      "isRewatch": false,
      "review": "That last episode.",
      "tags": ["with Alex"],
      "version": 2
    }
  ]
}
```

| Field                           | Type         | Null | Meaning                                                                                                                      |
| ------------------------------- | ------------ | ---- | ---------------------------------------------------------------------------------------------------------------------------- |
| `originalLanguage`              | text         | yes  | A code such as `en`                                                                                                          |
| `countries`                     | list of text | no   | In English. Can be empty                                                                                                     |
| `cast`                          | list         | no   | At most 10, the leads first. `name` is never `null`, `character` can be                                                      |
| `showStatus`                    | text         | yes  | Only for a show: `returning`, `in_production`, `planned`, `pilot`, `ended` or `canceled`                                     |
| `seasons`                       | list         | no   | By number. Specials are season 0. Empty for a film                                                                           |
| `seasons[].seasonNumber`        | whole number | no   |                                                                                                                              |
| `seasons[].name`                | text         | yes  | Show "Season 2" when it is `null`                                                                                            |
| `seasons[].airDate`             | day          | yes  |                                                                                                                              |
| `seasons[].episodeCount`        | whole number | yes  | All of them, also those to come                                                                                              |
| `seasons[].posterUrl`           | text         | yes  |                                                                                                                              |
| `seasons[].posterId`            | text         | yes  | What to keep it by. See [pictures](#pictures)                                                                                |
| `seasons[].rating`              | number       | yes  | The account's [stars](#ratings) for the season                                                                               |
| `seasons[].ratingVersion`       | whole number | yes  | The version of that rating. `null` without one                                                                               |
| `seasons[].watchedEpisodeCount` | whole number | yes  | Of the aired ones. `null` until Kamille has the episodes: some seconds after the show is added, or once the season is opened |
| `seasons[].airedEpisodeCount`   | whole number | yes  | The same                                                                                                                     |
| `diary`                         | list         | no   | All [diary entries](#the-diary) of the title, last watched first, without their `title`                                      |

**404** when there is no such title.

### `GET /api/v1/watching/titles/{id}/seasons/{seasonNumber}`

Tier 1. One season with its episodes. The fields of a season above, and `episodes`.

<!-- example: season -->

```json
{
  "seasonNumber": 2,
  "name": "Season 2",
  "airDate": "2025-01-16",
  "episodeCount": 10,
  "posterUrl": "https://image.tmdb.org/t/p/w342/severance-2.jpg",
  "posterId": "severance-2.jpg",
  "rating": null,
  "ratingVersion": null,
  "watchedEpisodeCount": 3,
  "airedEpisodeCount": 10,
  "episodes": [
    {
      "episodeNumber": 1,
      "name": "Hello, Ms. Cobel",
      "airDate": "2025-01-16",
      "runtimeMinutes": 49,
      "hasAired": true,
      "isWatched": true,
      "watchedOn": "2026-12-17"
    },
    {
      "episodeNumber": 2,
      "name": "Goodbye, Mrs. Selvig",
      "airDate": "2025-01-23",
      "runtimeMinutes": 48,
      "hasAired": true,
      "isWatched": true,
      "watchedOn": "2026-12-18"
    },
    {
      "episodeNumber": 3,
      "name": "Who Is Alive?",
      "airDate": "2025-01-30",
      "runtimeMinutes": 52,
      "hasAired": true,
      "isWatched": true,
      "watchedOn": "2026-12-19"
    },
    {
      "episodeNumber": 4,
      "name": "Woe's Hollow",
      "airDate": "2025-02-06",
      "runtimeMinutes": 51,
      "hasAired": true,
      "isWatched": false,
      "watchedOn": null
    },
    {
      "episodeNumber": 5,
      "name": "Trojan's Horse",
      "airDate": "2025-02-13",
      "runtimeMinutes": 48,
      "hasAired": true,
      "isWatched": false,
      "watchedOn": null
    },
    {
      "episodeNumber": 6,
      "name": "Attila",
      "airDate": "2025-02-20",
      "runtimeMinutes": 49,
      "hasAired": true,
      "isWatched": false,
      "watchedOn": null
    },
    {
      "episodeNumber": 7,
      "name": "Chikhai Bardo",
      "airDate": "2025-02-27",
      "runtimeMinutes": 52,
      "hasAired": true,
      "isWatched": false,
      "watchedOn": null
    },
    {
      "episodeNumber": 8,
      "name": "Sweet Vitriol",
      "airDate": "2025-03-06",
      "runtimeMinutes": 38,
      "hasAired": true,
      "isWatched": false,
      "watchedOn": null
    },
    {
      "episodeNumber": 9,
      "name": "The After Hours",
      "airDate": "2025-03-13",
      "runtimeMinutes": 48,
      "hasAired": true,
      "isWatched": false,
      "watchedOn": null
    },
    {
      "episodeNumber": 10,
      "name": "Cold Harbor",
      "airDate": "2025-03-20",
      "runtimeMinutes": 77,
      "hasAired": true,
      "isWatched": false,
      "watchedOn": null
    }
  ]
}
```

| Field                       | Type         | Null | Meaning                                                                         |
| --------------------------- | ------------ | ---- | ------------------------------------------------------------------------------- |
| `episodes`                  | list         | no   | By number                                                                       |
| `episodes[].episodeNumber`  | whole number | no   |                                                                                 |
| `episodes[].name`           | text         | yes  | Show "Episode 4" when it is `null`                                              |
| `episodes[].airDate`        | day          | yes  |                                                                                 |
| `episodes[].runtimeMinutes` | whole number | yes  |                                                                                 |
| `episodes[].hasAired`       | true/false   | no   | By the day in UTC. An episode without a day counts as aired when a later one is |
| `episodes[].isWatched`      | true/false   | no   |                                                                                 |
| `episodes[].watchedOn`      | day          | yes  | `null` on a watched episode: when is not known                                  |

The first time, it can take a second. **404**: no such title, it is a film, or it has no such
season. **503 `unavailable`**: the episodes are not known yet and TMDB did not answer, or not within
7 seconds. What it sends later is kept, so trying again soon can work.

### `POST /api/v1/watching/titles`

Tier 2. Adds a title that the app knows by its TMDB number and not from the search, such as from a
link to TMDB. After a search, use `PUT .../status` below.

<!-- example: title-add-request -->

```json
{ "kind": "movie", "tmdbId": 335984, "status": "watchlist" }
```

All three are required and never `null`. **201** when it was added and **200** when the account had it,
which moves it; both with the title in full, so also with its `id`. **404**: TMDB has no such title.
**422**: a status of the other `kind`. **503 `unavailable`**: Kamille does not know the title yet, and
TMDB did not answer.

### `PUT /api/v1/watching/titles/{id}/status`

Tier 1. Adds the title with this status, or moves it.

<!-- example: title-status-request -->

```json
{ "status": "watchlist" }
```

`version` is [optional](#two-edits-at-once-version).

- **201** when it was added, **200** when the account had it. Both with the title in full.
- A new title gets the account's [default visibility](settings.md#privacy-and-sharing).
- A film can be made `watched` this way without a diary entry, for one seen long ago. To log a
  day, use [`POST /diary`](#post-apiv1watchingdiary), which adds the film as well.
- Moving changes nothing else: the diary and the episodes stay.
- **404**: no such title. **422**: a status of the other `kind`. **409 `not_added`**: a `version` was
  sent and the account no longer has the title.

### `PATCH /api/v1/watching/titles/{id}`

Tier 1. Any of these fields:

<!-- example: title-edit-request -->

```json
{ "rating": 4.5, "isFavorite": true }
```

| Field        | Type         | Null | Meaning                                    |
| ------------ | ------------ | ---- | ------------------------------------------ |
| `rating`     | number       | yes  | [Stars](#ratings)                          |
| `isFavorite` | true/false   | no   | The heart                                  |
| `visibility` | text         | no   | See [who sees it](#who-sees-it-visibility) |
| `version`    | whole number | yes  | [Optional](#two-edits-at-once-version)     |

**200** with the title in full. A rating or heart makes a film on the watchlist `watched`. The
ratings in the diary stay as they are. **409 `not_added`**. **422** when none of the fields is
there.

### `DELETE /api/v1/watching/titles/{id}`

Tier 1. **204**. Removes the title from the account **with its diary entries, watched episodes
and season ratings**. It can not be brought back. The title can still be opened, with `entry`
`null`. **404** when the account does not have it.

**Ask first**, and say what goes, from its `entry`: `watchCount` diary entries,
`watchedEpisodeCount` episodes, `seasonRatingCount` season ratings and the `rating`. For example:
"Remove Severance? 1 diary entry, 12 watched episodes and 1 season rating are deleted." Load the
title just before, so that the numbers are right.

`?version=` is [optional](#two-edits-at-once-version).

### `POST /api/v1/watching/titles/{id}/episode-marks`

Tier 1. Marks episodes as watched, or takes that back: one, a season, or everything up to one.

<!-- example: episode-mark-request -->

```json
{
  "scope": "episode",
  "seasonNumber": 2,
  "episodeNumber": 4,
  "isWatched": true,
  "watchedOn": "2026-12-21"
}
```

Catching up on a show seen before, without a day:

<!-- example: episode-mark-up-to-request -->

```json
{
  "scope": "up_to",
  "seasonNumber": 2,
  "episodeNumber": 3,
  "isWatched": true,
  "watchedOn": null
}
```

| Field           | Type         | Null | Meaning                                                                                                                                 |
| --------------- | ------------ | ---- | --------------------------------------------------------------------------------------------------------------------------------------- |
| `scope`         | text         | no   | `episode`, `season` or `up_to`                                                                                                          |
| `seasonNumber`  | whole number | no   |                                                                                                                                         |
| `episodeNumber` | whole number | yes  | **Required** for `episode` and `up_to`. For `season`, `null` or left out                                                                |
| `isWatched`     | true/false   | no   | `false` takes the marks back                                                                                                            |
| `watchedOn`     | day          | yes  | **Required, also when `null`**, when `isWatched` is `true`: the day, or `null` for not known. Missing is a 422. Else `null` or left out |
| `version`       | whole number | yes  | [Optional](#two-edits-at-once-version)                                                                                                  |

- `up_to` is that episode, the ones before it and all earlier seasons, without the specials.
  With `seasonNumber` 0 it is only specials.
- `season` and `up_to` take the aired episodes only.
- **A day that is already there stays** with `season` and `up_to`: only the episodes that were
  not watched yet get `watchedOn`. With `episode`, the day is replaced, so that is how to
  correct one, also to `null`.
- **200** with the title in full. The status can have [moved](#the-title). The lists of episodes
  are not in it: change them on the phone in the same way, or load the season again.
- An episode is watched or not. Watching a show again is a diary entry with `isRewatch`.
- **409 `not_added`**: add the show first, as `watching`. **409 `not_aired`**.
- **404**: no such title, or it has no such season or episode. **422**: it is a film, or `watchedOn` is
  missing.
- **503 `unavailable`**: the episodes are not known yet and TMDB did not answer. Try again with
  the same key.

### `PUT /api/v1/watching/titles/{id}/seasons/{seasonNumber}/rating`

Tier 1.

<!-- example: season-rating-request -->

```json
{ "rating": 5 }
```

`null` removes it, and has to be written out: a missing `rating` is a 422. `ratingVersion` is [optional](#two-edits-at-once-version). **200** with the title
in full. The rating of the show does not change.
**409 `not_added`**. **404**: no such title or season.

## The diary

One entry for each time something was watched: a film, a whole show or a season. **Ticked
episodes are not in the diary**; they are only in their season. The website shows only films in
its diary, and those of a show on the show itself: use `kind=movie` for the same.

### `GET /api/v1/watching/diary?kind=&from=&to=&sort=&limit=&cursor=`

Tier 1. **By the day watched, newest first**, unless `sort` says otherwise. On one day, the one logged last comes first.
Entries without a day come last.

| Parameter         | Meaning                                                                                                                                     |
| ----------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| `kind`            | `movie` or `tv`. Without it, both                                                                                                           |
| `from`, `to`      | Days, both included. With either, entries without a day are left out                                                                        |
| `sort`            | `watched` (the default), `rating` (the highest first, not rated last) or `title` (A to Z). Entries with the same one are by the day watched |
| `limit`, `cursor` | As in [every list](../api-v1.md#rules-for-every-route)                                                                                      |

<!-- example: diary -->

```json
{
  "items": [
    {
      "id": "4c5d6e7f-8091-4a2b-b3c4-d5e6f7081920",
      "title": {
        "id": "8d1e5f20-7a6b-4c3d-9e8f-0a1b2c3d4e5f",
        "kind": "movie",
        "title": "Arrival",
        "year": 2016,
        "directors": ["Denis Villeneuve"],
        "runtimeMinutes": 116,
        "posterUrl": "https://image.tmdb.org/t/p/w342/arrival.jpg",
        "posterId": "arrival.jpg",
        "isFavorite": true
      },
      "seasonNumber": null,
      "watchedOn": "2026-12-13",
      "loggedAt": "2026-12-14T07:58:22.000Z",
      "rating": 4.5,
      "isRewatch": true,
      "review": "Knew the ending, cried anyway.",
      "tags": ["rewatch", "sci-fi"],
      "version": 2
    }
  ],
  "nextCursor": "WyJkaWFyeSIsIndhdGNoZWQiLCIyMDI2LTEyLTEzIiwiMjAyNi0xMi0xNCAwNzo1ODoyMi4wMDAwMDAiLCI0YzVkNmU3Zi04MDkxLTRhMmItYjNjNC1kNWU2ZjcwODE5MjAiXQ"
}
```

| Field              | Type         | Null | Meaning                                                        |
| ------------------ | ------------ | ---- | -------------------------------------------------------------- |
| `id`               | text         | no   |                                                                |
| `title`            | object       | no   | These fields of [the title](#the-title), with the same meaning |
| `title.isFavorite` | true/false   | no   | The heart, which belongs to the title and not to this entry    |
| `seasonNumber`     | whole number | yes  | The season it is about. `null`: a film, or the whole show      |
| `watchedOn`        | day          | yes  | `null`: not known                                              |
| `loggedAt`         | time         | no   | When it was written down                                       |
| `rating`           | number       | yes  | [Stars](#ratings), given this time                             |
| `isRewatch`        | true/false   | no   |                                                                |
| `review`           | text         | yes  | Can have several lines                                         |
| `tags`             | list of text | no   | Can be empty                                                   |
| `version`          | whole number | no   | See [two edits at once](#two-edits-at-once-version)            |

**422**: `from` after `to`, or a day that is not one.

### `POST /api/v1/watching/diary`

Tier 1. Logs a watch. A title the account does not have is added: a film as `watched`, a show as
`watching`.

<!-- example: diary-entry-request -->

```json
{
  "id": "4c5d6e7f-8091-4a2b-b3c4-d5e6f7081920",
  "titleId": "8d1e5f20-7a6b-4c3d-9e8f-0a1b2c3d4e5f",
  "watchedOn": "2026-12-13",
  "rating": 4.5,
  "isRewatch": true,
  "review": "Knew the ending, cried anyway.",
  "tags": ["rewatch", "sci-fi"],
  "isFavorite": true
}
```

| Field          | Type         | Null | Meaning                                                                   |
| -------------- | ------------ | ---- | ------------------------------------------------------------------------- |
| `id`           | text         | no   | A UUID the app makes                                                      |
| `titleId`      | text         | no   |                                                                           |
| `seasonNumber` | whole number | yes  | Only for a show. `null` or left out: a film, or the whole show            |
| `watchedOn`    | day          | yes  | **Required, also when `null`**: not known. Missing is a 422               |
| `rating`       | number       | yes  |                                                                           |
| `isRewatch`    | true/false   | yes  | `null` or left out: `true` when the title has a diary entry already       |
| `review`       | text         | yes  | At most 20,000 characters                                                 |
| `tags`         | list of text | yes  | At most 20, each 1 to 40 characters. `null` or left out: none             |
| `isFavorite`   | true/false   | yes  | Also sets or removes the heart of the title. `null` or left out: it stays |
| `titleVersion` | whole number | yes  | [Optional](#two-edits-at-once-version)                                    |

- **201** with the diary entry, as in the list. Load the title again if it is on the screen.
- **For a film**, a `rating` also becomes the film's own, and a film on the watchlist becomes
  `watched`. Without a `rating`, the film keeps the one it has.
- **For a show**, neither the show's rating and status nor its episodes change. Mark those with
  [episode marks](#post-apiv1watchingtitlesidepisode-marks).
- **404**: no such title. **409 `id_taken`**. **422**: `watchedOn` is missing, or there is a
  `seasonNumber` for a film.

### `GET /api/v1/watching/diary/{id}`

Tier 1. One entry, as in the list.

<!-- example: diary-entry -->

```json
{
  "id": "4c5d6e7f-8091-4a2b-b3c4-d5e6f7081920",
  "title": {
    "id": "8d1e5f20-7a6b-4c3d-9e8f-0a1b2c3d4e5f",
    "kind": "movie",
    "title": "Arrival",
    "year": 2016,
    "directors": ["Denis Villeneuve"],
    "runtimeMinutes": 116,
    "posterUrl": "https://image.tmdb.org/t/p/w342/arrival.jpg",
    "posterId": "arrival.jpg",
    "isFavorite": true
  },
  "seasonNumber": null,
  "watchedOn": "2026-12-13",
  "loggedAt": "2026-12-14T07:58:22.000Z",
  "rating": 4.5,
  "isRewatch": true,
  "review": "Knew the ending, cried anyway.",
  "tags": ["rewatch", "sci-fi"],
  "version": 2
}
```

### `PATCH /api/v1/watching/diary/{id}`

Tier 1. Any of `watchedOn`, `rating`, `isRewatch`, `review`, `tags` and `seasonNumber`, as in the
`POST`. Here `isRewatch` and `tags` can not be `null`, and what is left out stays as it is. Send
the `version` with a `review`; it is [optional](#two-edits-at-once-version).

<!-- example: diary-entry-edit-request -->

```json
{ "watchedOn": "2026-12-12", "review": null }
```

**200** with the diary entry. **The film's own rating does not change with the entry's.** When
the person corrects the rating of the latest watch, send `PATCH /titles/{id}` with it too.
**422** when none of the fields is there, or for a `seasonNumber` of a film.

### `DELETE /api/v1/watching/diary/{id}`

Tier 1. **204**. The title stays as it is: the film is still `watched` and keeps its rating. **Ask
first**, with the day, and say so when there is a `review`. `?version=` is
[optional](#two-edits-at-once-version).

## Top picks

Up to four films, and up to four shows, in the order the person chose. The website shows the
films as "Four favourites" above the diary. The heart, `isFavorite`, is separate and has no limit.

### `GET /api/v1/watching/top-picks`

Tier 1.

<!-- example: top-picks -->

```json
{
  "movie": [
    {
      "id": "8d1e5f20-7a6b-4c3d-9e8f-0a1b2c3d4e5f",
      "kind": "movie",
      "title": "Arrival",
      "originalTitle": "Arrival",
      "year": 2016,
      "releaseDate": "2016-11-10",
      "runtimeMinutes": 116,
      "overview": "Taking place after alien crafts land around the world, an expert linguist is recruited by the military to determine whether they come in peace or are a threat.",
      "genres": ["Drama", "Science Fiction", "Mystery"],
      "directors": ["Denis Villeneuve"],
      "posterUrl": "https://image.tmdb.org/t/p/w342/arrival.jpg",
      "largePosterUrl": "https://image.tmdb.org/t/p/w780/arrival.jpg",
      "posterId": "arrival.jpg",
      "backdropUrl": "https://image.tmdb.org/t/p/w1280/arrival-wide.jpg",
      "backdropId": "arrival-wide.jpg",
      "tmdbId": 329865,
      "imdbId": "tt2543164",
      "entry": {
        "status": "watched",
        "rating": 4.5,
        "isFavorite": true,
        "topPickPosition": 1,
        "visibility": "friends",
        "watchCount": 2,
        "watchedEpisodeCount": 0,
        "seasonRatingCount": 0,
        "lastWatchedOn": "2026-12-13",
        "addedAt": "2026-01-05T21:40:00.000Z",
        "progress": null,
        "nextEpisode": null,
        "upcomingEpisode": null,
        "version": 4
      }
    }
  ],
  "tv": []
}
```

Both are lists of [titles](#the-title), in order, and never `null`. A place can be free in
between: `entry.topPickPosition` says which one each has.

### `PUT /api/v1/watching/top-picks/{kind}`

Tier 1. `kind` is `movie` or `tv`. Replaces all of that kind.

<!-- example: top-picks-request -->

```json
{ "titleIds": ["8d1e5f20-7a6b-4c3d-9e8f-0a1b2c3d4e5f"] }
```

0 to 4 different titles, first place first. **200** with the body of the `GET`. **409
`not_added`**: the account does not have one of them. **422**: more than 4, the same one twice,
or one of the other kind. **404**: there is no such title.

## Watching statistics

### `GET /api/v1/watching/stats?year=`

Tier 1. One calendar year. Send the phone's year; without it, it is this year in the account's
saved time zone.

<!-- example: watching-stats -->

```json
{
  "year": 2026,
  "movieCount": 2,
  "episodeCount": 3,
  "watchedMinutes": 381,
  "averageRating": 4.5,
  "ratingCount": 3,
  "ratings": [
    {
      "rating": 0.5,
      "count": 0
    },
    {
      "rating": 1,
      "count": 0
    },
    {
      "rating": 1.5,
      "count": 0
    },
    {
      "rating": 2,
      "count": 0
    },
    {
      "rating": 2.5,
      "count": 0
    },
    {
      "rating": 3,
      "count": 0
    },
    {
      "rating": 3.5,
      "count": 0
    },
    {
      "rating": 4,
      "count": 1
    },
    {
      "rating": 4.5,
      "count": 1
    },
    {
      "rating": 5,
      "count": 1
    }
  ]
}
```

| Field            | Type         | Null | Meaning                                                                     |
| ---------------- | ------------ | ---- | --------------------------------------------------------------------------- |
| `year`           | whole number | no   |                                                                             |
| `movieCount`     | whole number | no   | Films in the diary. One watched twice counts twice                          |
| `episodeCount`   | whole number | no   | Episodes marked as watched                                                  |
| `watchedMinutes` | whole number | no   | Runtimes of those films and episodes. One with no known runtime counts as 0 |
| `averageRating`  | number       | yes  | Stars. Of all ratings in the diary that year, also of shows and seasons     |
| `ratingCount`    | whole number | no   | How many those are                                                          |
| `ratings`        | list         | no   | How often each was given. Always these ten, in this order                   |

Only what has a day in that year counts. A season logged in the diary adds no episodes and no
minutes. **422**: a year that is not one, from 1900 to 2100.

### `GET /api/v1/watching/statistics?interval=&from=&to=`

Tier 2. The Movies & TV part of the website's Analytics page. The parameters and errors are those of
[the one for books](#get-apiv1booksstatisticsintervalfromto).

<!-- example: watching-statistics -->

```json
{
  "interval": "month",
  "from": "2026-10-01",
  "to": "2026-12-31",
  "totals": {
    "movieCount": 1,
    "episodeCount": 3,
    "watchedMinutes": 265,
    "averageRating": 4.75,
    "rewatchCount": 1
  },
  "series": [
    {
      "date": "2026-10-01",
      "movieCount": 0,
      "episodeCount": 0,
      "watchedMinutes": 0
    },
    {
      "date": "2026-11-01",
      "movieCount": 0,
      "episodeCount": 0,
      "watchedMinutes": 0
    },
    {
      "date": "2026-12-01",
      "movieCount": 1,
      "episodeCount": 3,
      "watchedMinutes": 265
    }
  ]
}
```

`movieCount`, `episodeCount`, `watchedMinutes` and `averageRating` mean what they do in the
[year](#get-apiv1watchingstatsyear), and `averageRating` can be `null`. `totals.rewatchCount` is a whole
number: diary entries of films with `isRewatch`. `series` has the first three for each interval, oldest first and
without gaps, never `null`.

## Imports

Tier 2. A Goodreads or StoryGraph export (a CSV file) for books, or a Letterboxd export (a ZIP file)
for films. The person downloads it there and picks it in the app. Kamille tells by the file which of the
two it is of: the app does not say, and the import has it as `source`. In the addresses, `{area}` is `books` or
`watching`; both have the same routes and answers.

| Route                                            | Does                                         |
| ------------------------------------------------ | -------------------------------------------- |
| `POST /api/v1/{area}/imports/uploads`            | Start sending the file                       |
| `POST /api/v1/{area}/imports`                    | Read the sent file. Nothing is added yet     |
| `GET /api/v1/{area}/imports/current`             | The one under way, if any                    |
| `GET /api/v1/{area}/imports/{id}`                | How far it is                                |
| `GET /api/v1/{area}/imports/{id}/rows`           | What would be added, and what needs a choice |
| `PATCH /api/v1/{area}/imports/{id}/rows/{rowId}` | Choose the right book or film for a row      |
| `POST /api/v1/{area}/imports/{id}/start`         | Add them                                     |
| `DELETE /api/v1/{area}/imports/{id}`             | Give up before that                          |

1. Ask for an `upload`, `PUT` the file to its address, and make an import of it.
2. The import is `matching` while Kamille finds the titles. For books that takes about a second for
   every 25 rows, so 20,000 books, the most there can be, take about 15 to 25 minutes. Ask for it every
   2 seconds, show its `progress`, and stop while the app is not on the screen. It goes on without the app.
3. Once it is `ready`, show the `counts` and the rows that need a choice. They do not have to be
   chosen: what is left is not added.
4. `start` it. It is `running`, and then `done`. A [notification](social.md) comes at the end.

An account has at most one import in each area. A new one takes the place of one that was not started,
or that failed. An import that was not started is deleted: of books after a day, of films after a week.

- **Of books**, what the account has already is never changed. The books are `private`.
- **Of films**, a film that is there already gets the diary entries it does not have yet, and keeps its own
  rating. New ones get the [default visibility](#who-sees-it-visibility).

### `POST /api/v1/{area}/imports/uploads`

<!-- example: import-upload-request -->

```json
{ "sizeBytes": 184320 }
```

The exact size, at most 10 MiB (10,485,760). **201:**

<!-- example: import-upload -->

```json
{
  "id": "91a2b3c4-d5e6-4f70-8192-a3b4c5d6e7f8",
  "putUrl": "https://storage.example/users/sam/import.csv?signature=...",
  "headers": {
    "Content-Type": "text/csv",
    "Content-Length": "184320"
  },
  "putExpiresAt": "2026-12-22T09:10:00.000Z",
  "useBefore": "2026-12-22T09:50:00.000Z"
}
```

| Field          | Type   | Null | Meaning                                                                        |
| -------------- | ------ | ---- | ------------------------------------------------------------------------------ |
| `id`           | text   | no   | For the next step. The import gets the same one                                |
| `putUrl`       | text   | no   | Where to send the file. Never keep or log it                                   |
| `headers`      | object | no   | Send all of them with the file. For films, `Content-Type` is `application/zip` |
| `putExpiresAt` | time   | no   | Until when the file can be sent                                                |
| `useBefore`    | time   | no   | Until when an import can be made of it                                         |

Then `PUT` the bytes to `putUrl` with these `headers` and **without the token**, as for a [meal
photo](nutrition.md#sending-the-file). A retry with the same key gives the same address, or **409
`upload_expired`** when it is too late.

**409 `hardcover_not_connected`** and `hardcover_reconnect`, for books. **409 `storage_full`**: the
account has no room, or has sent too much today. **429**: more than 20 files in an hour, of books and
of films each.

### `POST /api/v1/{area}/imports`

<!-- example: import-request -->

```json
{ "uploadId": "91a2b3c4-d5e6-4f70-8192-a3b4c5d6e7f8" }
```

**201** with the import, as in [`GET`](#get-apiv1areaimportsid): `matching`, or already further. The file is erased once the import
is saved. Making an import of the same upload again answers with the same import, also with another key.

| Status | `code`                                           | What to do                                                                                              |
| ------ | ------------------------------------------------ | ------------------------------------------------------------------------------------------------------- |
| 404    | `not_found`                                      | There is no such upload, or it is of the other area                                                     |
| 409    | `import_running`                                 | Another import is `matching` or `running`. Show that one. The file is not lost: try again after it      |
| 409    | `not_uploaded`                                   | The file did not arrive. Send it, and try again                                                         |
| 409    | `in_progress`                                    | It is being read by another request. Try again in some seconds. After a minute, begin with a new upload |
| 409    | `hardcover_not_connected`, `hardcover_reconnect` | Of books: Hardcover was disconnected since the upload                                                   |
| 409    | `upload_expired`                                 | Too late, or it was read before. Begin with a new upload                                                |
| 422    | `invalid_request`                                | With `path` `uploadId`: this is not such an export. The `message` of the issue says why, ready to show  |
| 503    | `unavailable`                                    | Kamille could not begin. Nothing is lost: send the same request again                                   |

### `GET /api/v1/{area}/imports/current`

`{ "import": ... }` with the import below, or `null` when there is none that is matching, ready,
running or failed. For opening the screen.

<!-- example: current-import -->

```json
{
  "import": null
}
```

### `GET /api/v1/{area}/imports/{id}`

One of books that waits for the person:

<!-- example: import -->

```json
{
  "id": "91a2b3c4-d5e6-4f70-8192-a3b4c5d6e7f8",
  "source": "goodreads",
  "status": "ready",
  "progress": {
    "done": 5,
    "total": 5
  },
  "counts": {
    "new": 1,
    "alreadyAdded": 1,
    "needsChoice": 2,
    "leftOut": 0,
    "unreadable": 1
  },
  "addsToHardcoverCount": 0,
  "addsWatchCount": 0,
  "contents": null,
  "result": null,
  "problem": null,
  "createdAt": "2026-12-22T09:01:12.000Z"
}
```

And after it was added:

<!-- example: finished-import -->

```json
{
  "id": "91a2b3c4-d5e6-4f70-8192-a3b4c5d6e7f8",
  "source": "goodreads",
  "status": "done",
  "progress": {
    "done": 5,
    "total": 5
  },
  "counts": {
    "new": 2,
    "alreadyAdded": 1,
    "needsChoice": 1,
    "leftOut": 0,
    "unreadable": 1
  },
  "addsToHardcoverCount": 0,
  "addsWatchCount": 0,
  "contents": null,
  "result": {
    "addedCount": 2,
    "alreadyAddedCount": 1,
    "skippedCount": 2,
    "failedCount": 0,
    "failures": []
  },
  "problem": null,
  "createdAt": "2026-12-22T09:01:12.000Z"
}
```

One of films has the same fields:

<!-- example: film-import -->

```json
{
  "id": "91a2b3c4-d5e6-4f70-8192-a3b4c5d6e7f8",
  "source": "letterboxd",
  "status": "ready",
  "progress": {
    "done": 3,
    "total": 3
  },
  "counts": {
    "new": 1,
    "alreadyAdded": 0,
    "needsChoice": 2,
    "leftOut": 0,
    "unreadable": 0
  },
  "addsToHardcoverCount": 0,
  "addsWatchCount": 1,
  "contents": {
    "watchCount": 3,
    "undatedWatchCount": 0,
    "ratingCount": 0,
    "reviewCount": 0,
    "favoriteCount": 0,
    "watchlistCount": 0,
    "topPickCount": 0,
    "ignoredFileCount": 0,
    "shortenedReviewCount": 0,
    "unusedReviewCount": 0
  },
  "result": null,
  "problem": null,
  "createdAt": "2026-12-22T09:01:12.000Z"
}
```

| Field                  | Type         | Null | Meaning                                                                                                                     |
| ---------------------- | ------------ | ---- | --------------------------------------------------------------------------------------------------------------------------- |
| `source`               | text         | no   | `goodreads`, `storygraph` or `letterboxd`                                                                                   |
| `status`               | text         | no   | `matching` (finding the titles), `ready` (waits for the person), `running`, `done` or `failed`                              |
| `progress`             | object       | no   | Rows `done` of `total`, of the matching and then of the adding. Books are matched 200 at a time                             |
| `counts`               | object       | no   | Rows by their [`state`](#get-apiv1areaimportsidrowsstatelimitcursor), all whole numbers                                     |
| `addsToHardcoverCount` | whole number | no   | Books that will be added to Hardcover too, because it is connected. Say so before `start`                                   |
| `addsWatchCount`       | whole number | no   | Diary entries that will be added. 0 for books                                                                               |
| `contents`             | object       | yes  | What is in a Letterboxd export, all whole numbers. `null` for books                                                         |
| `result`               | object       | yes  | Once `done` or `failed`: whole numbers, and `failures`, at most 100, each with the `title` and the `reason` as text to show |
| `problem`              | text         | yes  | Why it `failed`, in English and ready to show                                                                               |
| `createdAt`            | time         | no   |                                                                                                                             |

`contents.ignoredFileCount` is of files in the ZIP that Kamille does not read, such as lists, and
`shortenedReviewCount` of reviews that are longer than Kamille keeps. `unusedReviewCount` is of
reviews that could be read but are not added, because the file has another text for the same diary
entry. They are not in `reviewCount` or `counts.unreadable`.

### `GET /api/v1/{area}/imports/{id}/rows?state=&limit=&cursor=`

In the order of the file. `state` is optional.

<!-- example: import-rows -->

```json
{
  "items": [
    {
      "id": "2",
      "title": "The Dispossessed",
      "creator": "Ursula K. Le Guin",
      "year": null,
      "state": "new",
      "status": "read",
      "finishedOn": "2024-03-02",
      "rating": 4,
      "hasReview": true,
      "watchCount": 0,
      "isFavorite": false,
      "otherShelf": null,
      "problem": null,
      "match": {
        "id": "981001",
        "title": "The Dispossessed",
        "creator": "Ursula K. Le Guin",
        "year": 1974,
        "kind": null,
        "imageUrl": "https://covers.example/dispossessed.jpg",
        "imageId": "0b2fd306e5aecf494938c688a11095a1"
      },
      "candidates": []
    },
    {
      "id": "3",
      "title": "Dune",
      "creator": "Frank Herbert",
      "year": null,
      "state": "already_added",
      "status": "read",
      "finishedOn": null,
      "rating": null,
      "hasReview": false,
      "watchCount": 0,
      "isFavorite": false,
      "otherShelf": null,
      "problem": null,
      "match": {
        "id": "981002",
        "title": "Dune",
        "creator": "A. Writer",
        "year": null,
        "kind": null,
        "imageUrl": null,
        "imageId": null
      },
      "candidates": []
    },
    {
      "id": "4",
      "title": "The Lathe of Heavan",
      "creator": "Ursula K. Le Guin",
      "year": null,
      "state": "needs_choice",
      "status": "want_to_read",
      "finishedOn": null,
      "rating": null,
      "hasReview": false,
      "watchCount": 0,
      "isFavorite": false,
      "otherShelf": null,
      "problem": null,
      "match": null,
      "candidates": []
    }
  ],
  "nextCursor": "WyJpbXBvcnQtcm93cyIsIjQiXQ"
}
```

Of films:

<!-- example: film-import-rows -->

```json
{
  "items": [
    {
      "id": "0",
      "title": "Paterson",
      "creator": null,
      "year": 2016,
      "state": "new",
      "status": "watched",
      "finishedOn": null,
      "rating": 4.5,
      "hasReview": false,
      "watchCount": 1,
      "isFavorite": false,
      "otherShelf": null,
      "problem": null,
      "match": {
        "id": "6a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d",
        "title": "Paterson",
        "creator": null,
        "year": 2016,
        "kind": "movie",
        "imageUrl": "https://image.tmdb.org/t/p/w342/paterson.jpg",
        "imageId": "paterson.jpg"
      },
      "candidates": [
        {
          "id": "6a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d",
          "title": "Paterson",
          "creator": null,
          "year": 2016,
          "kind": "movie",
          "imageUrl": "https://image.tmdb.org/t/p/w342/paterson.jpg",
          "imageId": "paterson.jpg"
        }
      ]
    },
    {
      "id": "1",
      "title": "Pinocchio",
      "creator": null,
      "year": 2022,
      "state": "needs_choice",
      "status": "watched",
      "finishedOn": null,
      "rating": null,
      "hasReview": false,
      "watchCount": 1,
      "isFavorite": false,
      "otherShelf": null,
      "problem": null,
      "match": null,
      "candidates": [
        {
          "id": "7b2c3d4e-5f60-4b7c-9d8e-0f1a2b3c4d5e",
          "title": "Pinocchio",
          "creator": null,
          "year": 2022,
          "kind": "movie",
          "imageUrl": "https://image.tmdb.org/t/p/w342/pinocchio.jpg",
          "imageId": "pinocchio.jpg"
        },
        {
          "id": "8c3d4e5f-6071-4c8d-ae9f-1a2b3c4d5e6f",
          "title": "Pinocchio",
          "creator": null,
          "year": 2022,
          "kind": "movie",
          "imageUrl": null,
          "imageId": null
        }
      ]
    }
  ],
  "nextCursor": "WyJpbXBvcnQtcm93cyIsIjEiXQ"
}
```

| Field        | Type         | Null | Meaning                                                                                             |
| ------------ | ------------ | ---- | --------------------------------------------------------------------------------------------------- |
| `id`         | text         | no   | For the `PATCH`. Not a UUID                                                                         |
| `title`      | text         | no   | As in the file. Can be empty when it is `unreadable`                                                |
| `creator`    | text         | yes  | The author. `null` for films                                                                        |
| `year`       | whole number | yes  | Always `null` for books                                                                             |
| `state`      | text         | no   | See below                                                                                           |
| `status`     | text         | yes  | The status it will get, as of [a book](#the-book) or [a title](#the-title)                          |
| `finishedOn` | day          | yes  | Of a book                                                                                           |
| `rating`     | number       | yes  | [Stars](#ratings)                                                                                   |
| `hasReview`  | true/false   | no   |                                                                                                     |
| `watchCount` | whole number | no   | Diary entries of a film. 0 for books                                                                |
| `isFavorite` | true/false   | no   | Of a film. `false` for books                                                                        |
| `otherShelf` | text         | yes  | The name of a Goodreads shelf that Kamille does not have. The book then becomes `want_to_read`      |
| `problem`    | text         | yes  | Why it is `unreadable`, in English                                                                  |
| `match`      | object       | yes  | What it will be added as                                                                            |
| `candidates` | list         | no   | Films to choose from, each like `match`. Empty for books, and when none was found: offer the search |

`match` and each candidate have an `id` and `title`, which are never `null`, and `creator`, `year`,
`kind` (only for films), `imageUrl` and [`imageId`](#pictures), which can be.

| `state`         | Meaning                                                                                                  |
| --------------- | -------------------------------------------------------------------------------------------------------- |
| `new`           | Will be added                                                                                            |
| `already_added` | The account has the book, or another row is the same one. Not of films: those are looked at when it runs |
| `needs_choice`  | Not found for certain. Is not added without a choice                                                     |
| `left_out`      | The person left this film out. A book that is left out becomes `needs_choice`                            |
| `unreadable`    | Only of books. The film rows that can not be read are only in `counts`                                   |

**409 `import_not_ready`** while it is `matching`, and **409 `import_started`** after `start`: there are no
rows any more.

### `PATCH /api/v1/{area}/imports/{id}/rows/{rowId}`

<!-- example: import-row-request -->

```json
{ "matchId": "981003" }
```

The `id` of a book or title from the search or the candidates. `null` leaves the row out, and so does leaving
`matchId` out. A choice can be changed until `start`. **200** with the row; load the import again for its `counts`. **422**: there is no
such film, or the row is `unreadable`. **409 `import_not_ready`** and `import_started`, as above.

### `POST /api/v1/{area}/imports/{id}/start` and `DELETE /api/v1/{area}/imports/{id}`

`start` has no body and no `Idempotency-Key`. **200** with the import, now `running`; the same when it
was started before. **409 `import_not_ready`**: it is still `matching`, or it failed. **409
`hardcover_not_connected`** and `hardcover_reconnect`, for books. **503
`unavailable`**: it may have been started all the same. Send the request again: an import starts only
once, and the answer is then the import as it is, so `running` or already `done`.

`DELETE` answers **204**. **409 `import_running`** while it is `running`, and **409 `import_started`** once it
is `done`. What was added stays.
