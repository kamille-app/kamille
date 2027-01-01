# Kamille API v1

The contract for token clients, such as the iPhone app. The website uses the
other `/api/*` routes with a cookie; those can change at any time and refuse
tokens, however they are sent. Use the base URL of your deployment.

## Rules for every route

- **Sign-in.** Send `Authorization: Bearer <token>`. Cookies are ignored.
- **Changes.** A v1 response only ever gains fields, and a list of names (such
  as `features`, `sport` or `source`) can gain values. Clients must ignore what
  they do not know. Removing, renaming or changing the meaning of a field needs
  `/api/v2`.
- **Client version.** Send `X-Kamille-Client: <name>/<version>`, for example
  `ios/1.4.0`: a lowercase name, then one to four numbers with dots. It is
  logged, and nothing is refused because of it yet.
- **JSON.** Names are camelCase. A value that is not known is `null`, not
  missing.
- **Ids** are text. Do not read anything into their form. One in the form of a UUID can be sent
  in any case, in an address and in a body: Swift writes capitals. It comes back in small
  letters, so compare those without looking at the case. **The id of a person is not a UUID**,
  though the examples show one: keep it as text and send it exactly as it came.
- **Times** are ISO 8601 in UTC, `2026-12-01T18:30:00.000Z`. Show them in the
  device's time zone.
- **Units** are always metric, and the field name says which: `distanceMeters`,
  `volumeKg`, `durationSeconds`. The account's display units are in
  `GET /api/v1/me`; the client converts.
- **Lists** return `{ "items": [...], "nextCursor": "..." | null }`. Pass
  `nextCursor` back as `?cursor=` for the next page and stop at `null`. A cursor
  is opaque. `?limit=` is 1 to 100, 20 by default.
- Responses are private to the account and are sent with
  `Cache-Control: private, no-store`.

## Errors

Every v1 route answers an error with the same body:

<!-- example: error -->

```json
{
  "error": {
    "code": "invalid_request",
    "message": "The request is not valid.",
    "issues": [{ "path": "limit", "message": "limit must be from 1 to 100" }]
  }
}
```

Decide by `code` or status, not by `message`. **`message` is always there**: an English sentence that can
be shown to the person as it is. For `invalid_request` it is only general, and `issues[].message` says more
about each field. `issues` is only there for
`invalid_request`. Some errors have more fields beside `code`, such as `current` or `reason`; the
file of the feature lists them.

| Status | `code`                   | Meaning                                                                                             |
| ------ | ------------------------ | --------------------------------------------------------------------------------------------------- |
| 401    | `unauthorized`           | No token, or it is wrong, expired or ended. Sign in again                                           |
| 403    | `forbidden`              | Signed in, but not allowed                                                                          |
| 404    | `not_found`              | It does not exist, or this account may not see it. Also for an address that is not in this contract |
| 405    | `method_not_allowed`     | The address does not take that method. `Allow` lists the ones it takes                              |
| 409    | `idempotency_key_reused` | The key of another change. See [retrying](#retrying-safely)                                         |
| 409    | `id_taken`               | The `id` sent for something new is already in use                                                   |
| 422    | `invalid_request`        | A parameter or the body is not valid                                                                |
| 429    | `rate_limited`           | Too many requests. Wait `Retry-After` seconds. See [below](#how-many-requests)                      |
| 500    | `internal_error`         | Our fault. Keep the token and try again                                                             |
| 503    | `unavailable`            | Kamille is busy, or another service we need did not answer. See [below](#when-a-503-says-when)      |

A 409 changes nothing. Features have more codes for it, listed in their files.

Every address under `/api/v1` answers in this shape, also one that does not exist. The
token is looked at first: without a valid one the answer is 401 (or 429), whether the address
or method exists or not. The one exception is an address with a broken `%` escape, which is
404 in any case.

A 404 for an address and one for a thing look the same. An app that gets 404 or 405 from a
route in this contract may be talking to a server that does not have that route yet.

Two answers can still come from something in front of the API and be no JSON: the empty 413
for a body over 1 MiB, and an error page while the server cannot be reached. So check that
the response is `application/json` before reading `code`, and retry a 5xx without one as a 500.

### When a 503 says when

A 503 can have `Retry-After` too, in seconds. It is there when Kamille itself is busy, which is over in
seconds, or when the service that is asked has told Kamille to slow down, or its limit is known to end at a
certain time, such as Strava's at the next quarter of the hour. Without it, nothing is known: wait longer
each time, starting with a few seconds.

- **At most 60**: wait that long and send the same request again by itself, with the same key.
- **More than 60**: do not hold a screen or a queue for it. Say that it does not work right now, with the
  `message`, and offer to try again after that time. A change the person made stays in the queue and is sent
  again then; other requests go on as usual, because the wait is only for requests that need the same
  service. Something the person only wanted to look up or refresh can be dropped.

The same goes for a 429 of one feature with more than 60, such as for uploads. It never means that the app as
a whole has to wait: that is only the 429 of [the limits below](#how-many-requests), at most 60.

Any route can answer that Kamille is busy, also where its file does not list a 503. Nothing was wrong with
the request. Some routes still answer 500 then; both are retried in the same way.

### How many requests

| Requests                   | Limit          | Counted per                          |
| -------------------------- | -------------- | ------------------------------------ |
| Reads: `GET` and `HEAD`    | 300 per minute | account, all of its devices together |
| Writes: every other method | 120 per minute | account, all of its devices together |
| Without a valid token      | 60 per minute  | client address                       |

Past a limit the answer is 429 with `Retry-After`: the seconds until the minute is over, at
most 60. A refused request counts too, but does not make the wait longer. Nothing was done,
so send it again after the wait, a write with the same `Idempotency-Key`.

Asking for changes every 5 seconds takes 12 reads a minute, and a screen a handful. Sending a
long queue of writes after a day without a connection can reach the limit: wait as told, and
go on. Signing in has its own limit ([Tokens](#tokens)), and so do some features, such as
comments and photos.

## Changing things

The rules for every route that changes something.

### Sending a change

- The body is JSON, sent with `Content-Type: application/json`, at most 256,000
  characters. A body that breaks one of these gets 422. Its `path` is `Content-Type`,
  or empty when the body as a whole is wrong. Over 1 MiB, the answer is an empty 413.
- **`PUT` replaces.** Send every field the route lists, also the unchanged ones. A
  missing one is a 422, so that a forgotten field can not empty anything. A field that was
  added to a route later may be left out and then stays as it is; its file says so. `PATCH`
  changes only the fields sent.
- **What can be `null` can be left out of a `POST`**, at any depth. It then counts as `null`.
  Swift's `JSONEncoder` leaves out a `nil` on its own, so a `POST` needs nothing special. In a
  few places leaving a field out means something else than `null`, or is a 422, so that nothing
  is lost by accident: the `date` when tasks are [rescheduled](api-v1/tasks.md), and the
  `watchedOn` of [a diary entry](api-v1/media.md#post-apiv1watchingdiary) and of [episodes marked
  as watched](api-v1/media.md#post-apiv1watchingtitlesidepisode-marks). The description of the
  field says so. Write the `null` out there.
- **A `PUT` needs every `null` written out**, because a missing field is a 422. A `PATCH` needs
  one to empty a field, because a missing field stays as it is. The `encode(to:)` that Swift
  makes by itself leaves a `nil` out, so write your own for these bodies, with
  `container.encode(notes, forKey: .notes)`. That writes `null`, and `encodeIfPresent` does not.
- Fields a route does not list are ignored, so an object from a `GET` can be
  changed and sent back whole.
- Text is trimmed. Empty text in a field that can be `null` becomes `null`.
- Amounts are metric, as in the answers.

### Retrying safely

Every write needs an **`Idempotency-Key`** header, unless its description says that it
takes none: a UUID the app makes when the person acts. Every retry of that action sends the **same key and the same body**. A
new action gets a new key. Store the key with the queued change, so that it survives
a restart of the app.

- **The first request arrived, its answer did not.** The retry changes nothing. It
  gets the same status, with the thing as it is now in the body, and the header
  `Idempotency-Replayed: true`. If the thing has been deleted since, it gets 404.
  A repeated `DELETE` gets its 204 again.
- **The first request never arrived.** The retry is the first one.
- **Both are under way at once.** The second waits for the first.
- **The first got an error.** Nothing was changed. After a 500, retry with the same
  key. After a 4xx, correct the request and send it with a new key.
- The same key with another body, method or address gets 409
  `idempotency_key_reused`. No key, or one that is not a UUID, gets 422 with `path`
  `Idempotency-Key`.
- Keys belong to the account and are kept for at least 30 days. Do not send a change
  that is older than that; ask the person.

Retry when there is no answer, and on 429, 500 and 503 (wait longer each time, and follow
`Retry-After`). Do not retry another 4xx unchanged. On 401, keep the queue and sign in
again.

**Ids come from the app.** To create something, make a UUID (version 4) and send it as
`id`. The app can then show it and refer to it before the server has answered. An `id`
that is already in use gets 409 `id_taken`, and one that is not version 4 gets 422 with
`path` `id`. An `id` that names something the server already has, such as an `exerciseId`,
can be of another version: send it back as it came.

## Tokens

These are the sign-in library's routes, so their errors have another shape:
`{ "message": "...", "code": "..." }`.

Send no cookies and no `Origin` header to them. A request with a cookie but no
`Origin` gets 403 `MISSING_OR_NULL_ORIGIN`, so turn cookie storage off in the
HTTP client (it would keep the `Set-Cookie` of the sign-in response). A sign-in
with an `Origin` or a `Sec-Fetch-` header is taken for a browser's: it gets 403,
or 200 without the token.

**`POST /api/auth/sign-in/email`** with `{ "email": "...", "password": "..." }`

- 200: the token is in the **`set-auth-token` response header**. The `token` in
  the body is not signed and is refused everywhere. `user.emailVerified` can be
  `false`; such an account may sign in.
- 400 `INVALID_EMAIL`, also for a space before or after it, `VALIDATION_ERROR`, or
  `PASSWORD_TOO_LONG` for more than 128 characters
- 401 `INVALID_EMAIL_OR_PASSWORD`, the same for an unknown address
- 429 `TOO_MANY_WRONG_PASSWORDS`: too many wrong passwords for this address, on all
  devices together. Wait `Retry-After` seconds; `retryAfter` in the body is the same
  number. `message` says it in words, and that a password reset gets the person in
  now: show it, with a way to reset. The first five wrong passwords have no wait. Then
  it is 5 seconds, 15, 30, 1 minute, 2, 5, and on a network the account was never used
  on, up to 30 minutes. Someone else's wrong passwords can cause a wait of up to 5
  minutes there, too. The password was not checked, so this says nothing about it, or
  about whether the address has an account. Trying during the wait does not make it
  longer. Do not send the password again by itself: let the person do it. Resetting
  the password works during the wait and ends it.
- 429 `{ "message": "..." }` with no `code`: too many requests from this network. Wait
  `X-Retry-After` seconds, at most 10.

Send **`X-Kamille-Device`** with the sign-in: a random ID the app makes once per
installation and keeps in the Keychain, such as a UUID (16 to 128 visible ASCII
characters). The person gets an email when an account is signed in to from a device
it has not seen. Without the header, or with a malformed one, every sign-in counts as
a new device. The ID signs nobody in, and only a hash of it is stored.

A token is for `/api/v1` and the two routes below only. Sent as a cookie it signs
nobody in, so it can not be used to open the website, and the website's cookie is
not a token. Tokens start with `app_`. One from before that rule is refused with
401: sign in again.

**`GET /api/auth/get-session`** with the token: `{ "session", "user" }`, or
`null` with status 200 when the token has ended.

**`POST /api/auth/sign-out`** with the token: 200 `{ "success": true }`, also
when it had already ended.

A token lasts 7 days from its last extension. Using it extends it, at most once
a day, and the token itself stays the same. It ends early at sign-out, at account
deletion, and when the person resets or changes their password, changes their
email address, or chooses "Sign out everywhere else" on the website. The next
request then gets 401: ask them to sign in again, and keep what waits to be sent.
An open event stream can go on for the rest of its five minutes.

Keep the token in the Keychain, scoped to the account and the exact HTTPS
origin that issued it. Send it only to that origin. Never attach it to a
response URL such as `avatarUrl` or follow a cross-origin redirect with it.

### Email sign-in only

Use email and password on all clients. Google and Apple sign-in and their
callbacks return 404. A user who previously signed in with a provider can
use **Forgot password?** with their Kamille email to set a first password.
Existing sessions stay valid until reset, sign-out, revocation or expiration.

## Routes

### `GET /api/v1/me`

<!-- example: me -->

```json
{
  "id": "726dce1f-6250-4ddd-be28-036df1abcc8c",
  "username": "sam",
  "displayName": "Sam Rivera",
  "firstName": "Sam",
  "lastName": "Rivera",
  "avatarUrl": "https://...",
  "largeAvatarUrl": "https://...",
  "picture": { "isPublic": true },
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

- `username`, `avatarUrl` and `timeZone` can be `null`.
- `avatarUrl` loads without the token. It can stop working after 3 days, so ask
  again rather than storing it. The pictures of other people stop
  [much sooner](api-v1/social.md#what-the-app-does-with-picture-addresses).
- `units`: `kg` or `lbs`, `km` or `mi`, `m` or `ft`, `celsius` or `fahrenheit`.
- `timeZone` is the IANA name the account saved.
- `features` are the optional features turned on for this account. Google Calendar is not among them: it
  stays on the website.

The names, the picture, `bio`, `location`, `website` and `units.temperature` are described in
[Settings](api-v1/settings.md#profile), with how to change them.

### `PATCH /api/v1/me`

<!-- example: me-update-request -->

```json
{ "units": { "weight": "lbs" }, "timeZone": "Europe/Oslo" }
```

- `units`: any of `weight`, `distance`, `elevation` and `temperature`, with the values above.
  The website uses the same units.
- `timeZone`: an IANA name. Kamille sends reminders and summary emails by it, and uses it
  for "today" when a request does not name a zone. Send it when the app starts and the
  device's zone is not the one in `GET /api/v1/me`. The website does the same with the
  browser's zone, so the last one used wins.

Only what is sent changes. **200** with the body of `GET /api/v1/me`, where the name of the
zone can be spelled differently. **422** when the name is not known. An `Idempotency-Key` is
needed, as for every write.

It also takes the fields of the profile, such as `username` and `bio`: see
[Settings](api-v1/settings.md#patch-apiv1me-tier-1).

### Features

Each feature describes its routes in its own file:

- [Fitness](api-v1/fitness.md)
- [Nutrition](api-v1/nutrition.md)
- [Tasks](api-v1/tasks.md)
- [Social](api-v1/social.md)
- [Music](api-v1/music.md)
- [Connections](api-v1/connections.md)
- [Settings](api-v1/settings.md)
- [Books and Movies & TV](api-v1/media.md)
- [Health](api-v1/health.md)
- [Push notifications](api-v1/push.md)
- [Apple Health](api-v1/apple-health.md)
- [AI apps](api-v1/ai-apps.md)
