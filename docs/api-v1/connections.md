# Kamille API v1: Connections

Every service the account can connect, on one screen: how each one is doing, "Sync now", the sync
history of all of them, and disconnecting four of them. The rules in
[`../api-v1.md`](../api-v1.md) apply to every route here.

| Route                                     | Does                                             |
| ----------------------------------------- | ------------------------------------------------ |
| `GET /api/v1/connections`                 | All services and how each one is doing           |
| `POST /api/v1/connections/{service}/sync` | Read one again now                               |
| `GET /api/v1/connections/syncs`           | The sync history of all services or one          |
| `DELETE /api/v1/connections/{service}`    | Disconnect GitHub, Hardcover, Spotify or Todoist |

- **These are the website's Integrations page**, read and changed by the same functions.
- The routes for one part of the app stay: [Fitness](fitness.md#hevy-strava-and-whoop) for Hevy,
  Strava and Whoop, [Books](media.md) for Hardcover, and [Music](music.md) for Spotify. A sync that
  was started there shows here too, and the other way round. Use these for a screen about all of them.
- Keys and tokens of the services are never in an answer, nor their own error texts.
- **Google Calendar is not here**, also for an account that has connected it. It stays on the website.

## `GET /api/v1/connections`

The connected ones first, then the others, each by name. There are no further pages. The example has
the first four.

<!-- example: connections -->

```json
{
  "items": [
    {
      "service": "hevy",
      "name": "Hevy",
      "state": "connected",
      "lastSyncedAt": "2026-12-22T18:10:07.000Z",
      "error": null,
      "manageUrl": "https://kamille.app/dashboard/integrations#hevy",
      "isSyncing": false,
      "canSync": true,
      "canSyncAt": null,
      "erasedOnDisconnect": null
    },
    {
      "service": "todoist",
      "name": "Todoist",
      "state": "connected",
      "lastSyncedAt": "2026-12-22T18:17:04.000Z",
      "error": null,
      "manageUrl": "https://kamille.app/dashboard/integrations#todoist",
      "isSyncing": false,
      "canSync": true,
      "canSyncAt": null,
      "erasedOnDisconnect": null
    },
    {
      "service": "whoop",
      "name": "Whoop",
      "state": "needs_reconnect",
      "lastSyncedAt": "2026-12-22T06:20:05.000Z",
      "error": "Whoop needs to be reconnected.",
      "manageUrl": "https://kamille.app/dashboard/integrations#whoop",
      "isSyncing": false,
      "canSync": false,
      "canSyncAt": null,
      "erasedOnDisconnect": null
    },
    {
      "service": "github",
      "name": "GitHub",
      "state": "not_connected",
      "lastSyncedAt": null,
      "error": null,
      "manageUrl": "https://kamille.app/dashboard/integrations#github",
      "isSyncing": false,
      "canSync": false,
      "canSyncAt": null,
      "erasedOnDisconnect": null
    }
  ],
  "nextCursor": null
}
```

The fields are those of an item in Fitness:

| Field                | Type       | Null | Meaning                                                                                                                        |
| -------------------- | ---------- | ---- | ------------------------------------------------------------------------------------------------------------------------------ |
| `service`            | text       | no   | `github`, `hardcover`, `hevy`, `spotify`, `strava`, `todoist`, `whoop`. More can come                                          |
| `name`               | text       | no   | To show                                                                                                                        |
| `state`              | text       | no   | One of the [states](settings.md#connections) in Settings                                                                       |
| `lastSyncedAt`       | time       | yes  | The last sync that did not fail as a whole. A part of it can have failed. `null` before the first one                          |
| `error`              | text       | yes  | A sentence to show. `null` when nothing is wrong                                                                               |
| `manageUrl`          | text       | no   | The page to connect, reconnect or disconnect it. See [below](#connecting-and-disconnecting)                                    |
| `isSyncing`          | true/false | no   | Kamille is reading it now, whoever or whatever started that                                                                    |
| `canSync`            | true/false | no   | Whether to offer "Sync now". `false` when it is not connected or has to be reconnected                                         |
| `canSyncAt`          | time       | yes  | `sync` does not work until then: it was just done, or Spotify asked Kamille to wait. `null`: it can be done now                |
| `erasedOnDisconnect` | object     | yes  | What disconnecting would erase, [as in Fitness](fitness.md#get-apiv1fitnessconnections). Only for Strava while it is connected |

On a server that is not set up for a service, Hardcover has the `state` `unavailable`: show it, but offer
nothing. GitHub is left out instead, and the others say `not_connected`, all as on the website. Do not
show a service that is not in the list.

## `POST /api/v1/connections/{service}/sync`

"Sync now", with the website's own limits. No body and no `Idempotency-Key`. For Hevy and Todoist it
also sends what waits to be sent.

**200:**

<!-- example: sync -->

```json
{
  "connection": {
    "service": "todoist",
    "name": "Todoist",
    "state": "connected",
    "lastSyncedAt": "2026-12-22T18:31:07.000Z",
    "error": null,
    "manageUrl": "https://kamille.app/dashboard/integrations#todoist",
    "isSyncing": false,
    "canSync": true,
    "canSyncAt": "2026-12-22T18:32:04.000Z",
    "erasedOnDisconnect": null
  },
  "changes": {
    "addedCount": 1,
    "updatedCount": 0,
    "unchangedCount": 0
  },
  "problems": null
}
```

| Field                                                                  | Type         | Null | Meaning                                                                                                                                                                                                                                                         |
| ---------------------------------------------------------------------- | ------------ | ---- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `connection`                                                           | object       | no   | An item of `GET /connections`, as it is now                                                                                                                                                                                                                     |
| `changes`                                                              | object       | yes  | `null` when it takes longer than about 7 seconds. See below                                                                                                                                                                                                     |
| `changes.addedCount`, `changes.updatedCount`, `changes.unchangedCount` | whole number | no   | Of what the service has: workouts, tasks, plays and so on. The history says it in words                                                                                                                                                                         |
| `problems`                                                             | text         | yes  | What could not be read or sent, in English and ready to show, as in the history. `null` for nothing, and while `changes` is `null`. It can be there while `state` is `connected`: for single things that failed, or that the service does not give this account |

**Look at `connection.state` after every 200**, also when `changes` is there. A sync of which only a part
failed answers 200 with its `changes`, and a `state` such as `sync_failed` or `rate_limited`: load the screen again, and show
`connection.error` instead of "Synced". `problems` names the part. [An example](fitness.md#post-apiv1fitnessconnectionsservicesync).

- **When `changes` is `null`** the sync goes on by itself, as the first one of a service does. Ask
  `GET /connections` every few seconds until `isSyncing` is `false`, and then look at `state`.
  When Kamille restarts meanwhile, that can take 15 minutes, and `state` is `sync_failed` after that. So
  let the person go on using the screen.
- **GitHub** is read in parts. After connecting it, reading all of its history goes on in the
  background for a while, also after a 200 with `changes`.
- Kamille reads every service by itself, most of them every hour or more often. Offer this for a button or
  a pull to refresh, and do not call it when the app starts.

| Status | `code`                             | What to do                                                                                                                                                     |
| ------ | ---------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 404    | `not_found`                        | There is no such service                                                                                                                                       |
| 409    | `not_connected`, `needs_reconnect` | Load the connections again and show `state`. `error.service` names the service                                                                                 |
| 409    | `sync_in_progress`                 | Wait for `isSyncing` as above                                                                                                                                  |
| 429    | `rate_limited`                     | Synced less than a minute ago, or Spotify asked Kamille to wait. See below                                                                                     |
| 503    | `unavailable`                      | The service did not answer, or asked Kamille to slow down. Kamille tries again by itself. Then [`Retry-After`](../api-v1.md#when-a-503-says-when) can be there |

**When Spotify asked Kamille to wait,** no sync starts before that time. That can be up to a day. The 429 has
the time as `canSyncAt` beside the `message`, the same as in `GET /connections`, and `Retry-After` in seconds.
It also comes when Spotify refuses the very sync that was asked for. Show the `message` and turn the button off
until `canSyncAt`, and do not try again by yourself: Kamille goes on by itself after that. A 429 without
`canSyncAt` is the minute between two syncs.

<!-- example: sync-waiting -->

```json
{
  "error": {
    "code": "rate_limited",
    "message": "Spotify asked Kamille to wait. Try again in 42 minutes.",
    "canSyncAt": "2026-12-22T19:14:00.000Z"
  }
}
```

## `GET /api/v1/connections/syncs?service=&include=&limit=&cursor=`

The sync history, newest first. Finished syncs are kept for 30 days.

| Parameter | Meaning                                                                                                                     |
| --------- | --------------------------------------------------------------------------------------------------------------------------- |
| `service` | Only this one. All of them without it. 422 for a name that is not one of the services above                                 |
| `include` | `changes` (the default): only those that changed something, failed or are running. `all`: also those that found nothing new |
| `limit`   | At most 50 here. A page can have fewer, even none, before the last: go on until `nextCursor` is `null`                      |
| `cursor`  | From the page before, with the same `service` and `include`                                                                 |

<!-- example: syncs -->

```json
{
  "items": [
    {
      "service": "todoist",
      "name": "Todoist",
      "id": "7c1e5a90-3b2d-4f61-9a84-0c5d6e7f8a91",
      "startedAt": "2026-12-22T18:17:00.000Z",
      "finishedAt": "2026-12-22T18:17:04.000Z",
      "status": "done",
      "changes": "2 tasks added",
      "problems": null,
      "error": null
    },
    {
      "service": "hevy",
      "name": "Hevy",
      "id": "8d2f6ba1-4c3e-4072-8b95-1d6e7f8a9ba2",
      "startedAt": "2026-12-22T17:10:03.000Z",
      "finishedAt": "2026-12-22T17:10:07.000Z",
      "status": "failed",
      "changes": null,
      "problems": null,
      "error": "Hevy didn't respond. Kamille tries again on the next sync."
    }
  ],
  "nextCursor": null
}
```

| Field        | Type | Null | Meaning                                                        |
| ------------ | ---- | ---- | -------------------------------------------------------------- |
| `service`    | text | no   | As in `GET /connections`                                       |
| `name`       | text | no   | To show                                                        |
| `id`         | text | no   |                                                                |
| `startedAt`  | time | no   |                                                                |
| `finishedAt` | time | yes  | `null` while it runs, and for one that was interrupted         |
| `status`     | text | no   | `running`, `done` or `failed`                                  |
| `changes`    | text | yes  | What changed, in English and ready to show. `null` for nothing |
| `problems`   | text | yes  | What could not be read, in the same way                        |
| `error`      | text | yes  | Why it failed, in the same way. Only for `failed`              |

**Disconnecting a service keeps its history** in the list for those 30 days, as on the website. Only
Spotify's goes with it.

## `DELETE /api/v1/connections/{service}`

For `github`, `hardcover`, `spotify` and `todoist`. Hevy, Strava and Whoop are disconnected as the
[table below](#connecting-and-disconnecting) says. No body and no `Idempotency-Key`. **204** without a
body, also when it was not connected. **404 `not_found`** for every other service.

Ask first, in the website's words:

- **GitHub**: "Kamille will revoke its access at GitHub and delete your GitHub activity on Kamille: daily
  counts, repositories and pull requests. Nothing changes on GitHub. To remove the app from your account or
  organizations too, uninstall it in GitHub's settings."
- **Hardcover**: "Kamille will revoke its access at Hardcover and stop using that account. Books already
  saved stay on Kamille, and nothing is removed from Hardcover."
- **Spotify**: "Kamille will stop syncing and immediately delete your Spotify credentials, listening
  history, top tracks, artists, and playlists from Kamille. Nothing changes on Spotify."
- **Todoist**: "Kamille will revoke its access at Todoist and stop syncing. Tasks already imported stay on
  Kamille, and nothing changes in Todoist."

| Service   | Erased in Kamille                                                                                                                | Stays in Kamille                                                                                                                                                    |
| --------- | -------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| GitHub    | Daily counts, repositories, pull requests, and likes and comments on its weeks in the Feed                                       | The sync history, and the choice whether friends see the totals                                                                                                     |
| Hardcover | Only its keys                                                                                                                    | All books, shelves, ratings, reviews and reading dates, and the sync history                                                                                        |
| Spotify   | Plays, top lists, playlists, its updates in the Feed with their likes and comments, what is shared from it, and its sync history | Nothing                                                                                                                                                             |
| Todoist   | Only its keys                                                                                                                    | All tasks, projects, sections, labels and filters, also those that came from it. The sync history. Comments too, but they are only shown while Todoist is connected |

- The keys are deleted for all four. **Afterwards the app must delete its own copies** of what is erased
  here for GitHub and Spotify. For Todoist, load the tasks again: the comments leave them, and
  [`changes`](tasks.md#get-apiv1taskschanges-tier-1) lists them as deleted.
- **Changes that Todoist or Hardcover did not get yet** stay in Kamille and are not sent any more.
  Connecting the same account there again sends them with the next sync.
- GitHub, Hardcover and Todoist are told. When one refuses, it is disconnected here all the same, and
  Kamille can still be on the list of apps in that service's own settings. Spotify offers no way to tell
  it: the person can remove Kamille in their Spotify account.

**503 `unavailable`**, for GitHub, Hardcover and Todoist: the service takes longer than about 7 seconds to
answer. `state` is `not_connected` from then on, and Kamille erases the rest by itself. Sending the
request again is safe, and gets 204 once all is gone. If a restart or a failure cuts it off, Kamille
finishes it later, usually within the hour. Spotify is done in one step, without asking the service.

**Connecting the service again meanwhile** works, and Kamille leaves the new connection alone. Only GitHub
can still end it, for about 20 seconds at most: it ends all of Kamille's access for that person, whichever
sign-in it came from. Then the next sync finds out, `state` is `needs_reconnect`, and the person connects
GitHub once more. Nothing is lost.

## Connecting and disconnecting

| Service                             | Connect or reconnect                                            | Disconnect                                                               |
| ----------------------------------- | --------------------------------------------------------------- | ------------------------------------------------------------------------ |
| Hevy                                | In the app: [`PUT`](fitness.md#put-apiv1fitnessconnectionshevy) | In the app: [`DELETE`](fitness.md#delete-apiv1fitnessconnectionsservice) |
| Strava, Whoop                       | Open `manageUrl`                                                | In the app: [`DELETE`](fitness.md#delete-apiv1fitnessconnectionsservice) |
| GitHub, Hardcover, Spotify, Todoist | Open `manageUrl`                                                | In the app: [`DELETE`](#delete-apiv1connectionsservice)                  |

`manageUrl` is `https://kamille.app/dashboard/integrations#{service}`: the website's Integrations page,
at that service. Take the address from the answer. The person signs in to the service there, so **open it
in the browser**, not in a web view inside the app. It needs the website's own sign-in, which the app's
token does not give. Load the connections again when the app comes back to the front. There is no address
that leads back into the app.
