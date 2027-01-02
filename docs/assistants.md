# AI assistants

People can connect their own AI assistant, for example Claude or ChatGPT, to
their Kamille account. The assistant can then read their log and, if they
allow it, add to it. Each person connects their own assistant and sees only
their own account.

Kamille is an MCP server with OAuth sign-in. It is part of the API and always
on. It needs no setting of its own.

## What your installation needs

- The right `KAMILLE_PUBLIC_ORIGIN`. All addresses below are built from it, or
  from `KAMILLE_API_ORIGIN` on a
  [separate API host](origins.md#static-site-with-a-separate-api).
- An address the assistant can reach. A hosted assistant connects from its
  provider's servers, so it needs public HTTPS. `http://localhost:8080` can
  work only for a program on the same computer.
- A proxy that forwards [these paths](#behind-a-reverse-proxy).

## Connect an assistant

Open **Settings**, then **AI connectors**. The page shows the server address,
steps for some assistants and everything that is connected.

### By signing in

1. Add a custom MCP connector in the assistant with the server address.

   ```text
   https://kamille.example.org/mcp
   ```

2. The assistant registers itself and opens Kamille's consent page.
3. Sign in if asked, check the app and choose **Approve**.

Nothing has to be registered by hand and no client ID is needed.

### With a connector token

Use a token for a program that cannot sign in with OAuth.

1. Under **Connector tokens**, enter a label and choose **Create token**.
   Kamille asks for the password again if the last sign-in is more than 15
   minutes old.
2. Copy the token. Kamille shows it once and stores only a hash.
3. Send it with every request as `Authorization: Bearer <token>`.

**A connector token can always read and write.** Only signing in offers
read-only access.

## The consent page

It shows

- the name the app gives itself, marked as not checked by Kamille
- the website the person returns to, or that it is an app on their device
- the account they are signed in to
- what the app can read
- a switch for writing, if the app asked for it. It is on at first. Turned
  off, the app gets read-only access.

**Approve** needs a sign-in from the last 15 minutes. **Cancel** sends the
person back without access. People should approve only if they have just
started to connect the app themselves, because any app can choose any name.

## Disconnect an assistant

- **An app that signed in.** Open **Settings**, **AI connectors**, **Signed-in
  apps** and choose **Disconnect**. It is also listed on **Integrations**. The
  app loses access at once. An assistant that registered more than once is
  listed more than once. Disconnect each entry.
- **A token.** Choose **Revoke** next to it.

All apps and tokens of an account also stop when its password or email address
changes, when it is deleted, and when an operator runs `users disable` or
`users reset-password` from the [account commands](cli.md). Access that nobody
used for 90 days ends by itself.

There is no setting that turns the connector off for the whole installation.
An operator can answer 404 at the proxy for `/mcp`, `/oauth/authorize`,
`/oauth/register` and `/oauth/token`.

## Tools

The assistant sees the read tools and, with write access, also the write
tools. Strava data is never included. The four bowel movement tools appear
only for accounts with the `bowel_movement_tracking` feature, which an operator
[switches on](cli.md#features-of-one-account).

The list comes from the [tool catalogue](../api/server/src/public/mcp/catalog.json)
that the server sends to assistants. Each line is the first sentence of the
tool's description.

| Tool | Access | What it does |
| --- | --- | --- |
| `whoami` | Read | Return the Kamille account behind this token: username, display name, profile visibility, friend count, and fitness units |
| `get_feed` | Read | List recent activities visible to this account: their own manual, Hevy, and Whoop workouts, and the public and friends-only activities of their friends |
| `list_workouts` | Read | List this account's own workouts, newest first |
| `get_workout` | Read | Return one of this account's workouts by id, including the full notes and sets |
| `fitness_summary` | Read | Totals for this account's own activities except Strava, including Whoop activity rows: workout count, distance, elevation, duration, lifting volume, and last workout |
| `log_activity` | Write | Create one manual activity for this account |
| `list_measurements` | Read | List this account's body-measurement check-ins, newest first, plus the latest value of each measurement |
| `list_whoop_days` | Read | List this account's Whoop days, newest first |
| `get_whoop_day` | Read | Read one day of this account's Whoop data, by the day the person woke up: recovery, sleep stages, strain, naps, workouts, and Whoop's estimated calories burned for the day and for each workout |
| `log_measurements` | Write | Log one body-measurement check-in for this account |
| `get_nutrition_day` | Read | Read this account's private food log for one calendar date, including macro totals, targets, and day status |
| `get_nutrition_summary` | Read | Summarize this account's private nutrition for the last 30 days: expenditure, logging adherence, and daily intake |
| `get_nutrition_expenditure` | Read | Return the adaptive expenditure estimate, confidence, and recent intake points for this account |
| `search_foods` | Read | Search this account's custom foods and recipes (one serving each), the local cache, USDA FoodData Central, and Open Food Facts |
| `log_food_entry` | Write | Log one food for this account |
| `log_quick_add` | Write | Log calories and macros without a food record |
| `log_water` | Write | Log plain water for this account: volumeMl, or volumeFlOz as the user says it |
| `request_food_photo_upload` | Write | Start adding the user's own meal photo to food log entries on this account |
| `attach_food_photo` | Write | Finish adding a meal photo after its file was uploaded with the curl command from request_food_photo_upload |
| `update_food_entry` | Write | Change one food log entry on this account |
| `delete_food_entry` | Write | Soft-delete one food log entry on this account |
| `restore_food_entry` | Write | Restore one soft-deleted food log entry on this account |
| `set_nutrition_day_status` | Write | Mark a private nutrition day as normal, fasting, or incomplete |
| `list_watch_diary` | Read | List this account's watch diary by watch date, newest first |
| `list_watch_shelf` | Read | List this account's film and TV shelf, newest update first |
| `get_watch_entry` | Read | Read one shelf entry by entryId or titleId, including its newest 50 diary logs, season ratings, and for a show the watched episodes as season and episode numbers with dates |
| `get_watch_stats` | Read | Counts and the average rating from this account's own diary for one calendar year |
| `search_watch_titles` | Read | Search films and shows by title |
| `add_to_watchlist` | Write | Add a catalog title to this account's watchlist |
| `log_watch` | Write | Log a watch for a catalog title |
| `rate_title` | Write | Set this account's overall star rating and liked flag for a catalog title |
| `update_watch_log` | Write | Change one diary log |
| `delete_watch_log` | Write | Soft-delete one diary log on this account |
| `mark_episodes_watched` | Write | Mark or unmark episodes on a show that is already on this account's shelf |
| `remove_from_shelf` | Write | Soft-delete one shelf entry on this account, along with its diary logs, episode progress, and season ratings |
| `list_recipes` | Read | List or search this account's recipes, newest first, with calories and protein per serving |
| `get_recipe` | Read | Read one recipe: this account's own, or a friend's recipe shared with friends |
| `save_recipe_from_link` | Write | Save a recipe to this account from a web page's link |
| `save_recipe` | Write | Save a recipe to this account from fields you give: for a page Kamille can't read, or a recipe typed in chat |
| `log_recipe` | Write | Log a recipe to this account's private food log, by servings or by grams of the cooked dish |
| `edit_recipe` | Write | Change one of this account's own recipes; friends' recipes can't be changed and are not found |
| `list_task_projects` | Read | List this account's task projects (the Inbox first) with their sections and open task counts, plus its labels and saved filters |
| `list_tasks` | Read | List this account's open tasks for one view, the way the Tasks page shows them: today (due today plus overdue), upcoming (overdue, today and the next days), inbox, a project, a label, or a saved filter |
| `search_tasks` | Read | Search this account's open tasks by name and description, best match first, up to 10 |
| `get_task` | Read | Read one task with its full description, its direct subtasks (done ones too) and its Todoist comments, oldest first |
| `add_task` | Write | Add a task |
| `update_task` | Write | Change a task: its name, description, project, section, parent, priority, labels, due date, deadline or duration |
| `complete_task` | Write | Complete a task as Todoist does: a repeating task moves to its next date (unless forever is true), and anything else closes with its open subtasks |
| `reopen_task` | Write | Reopen a completed task, and any completed parent tasks above it |
| `log_bowel_movement` | Write | Log one bowel movement for this account: when it happened (now by default), an optional Bristol stool type from 1 to 7 and an optional short note |
| `list_bowel_movements` | Read | List this account's own bowel movements between two days, both included, newest first, with each entry's id and a count for every day |
| `update_bowel_movement` | Write | Change the time, Bristol type or note of one of this account's bowel movements by id |
| `delete_bowel_movement` | Write | Permanently delete one of this account's bowel movements by id |

After a change to the catalogue, print the lines again with `jq` from the
repository root and replace the table.

```sh
jq -r '.tools[]
  | [.name, (if .annotations.readOnlyHint then "Read" else "Write" end),
     (.description | split(". ")[0] | rtrimstr("."))]
  | "| `\(.[0])` | \(.[1]) | \(.[2]) |"' api/server/src/public/mcp/catalog.json
```

Some tools need more than the connector. Film search needs a
[TMDB key](integrations.md#films-and-tv-tmdb), and the Whoop tools are empty
until the person connects [Whoop](integrations.md#whoop). For a meal photo the
assistant gets an upload address that works for 10 minutes. With Compose it is
under `/kamille-uploads/` on the public origin.

## Limits

| What | Limit |
| --- | --- |
| Requests with one token | 120 a minute |
| Messages of one account, over all its apps | 120 a minute. Each message in a batch counts |
| Requests with a wrong token | 60 a minute from one network |
| Size of a request | 256 KiB, at most 100 messages in a batch and 200 items in any list |
| Time for one request | 45 seconds |
| App registrations | 20 an hour and 300 a day from one network, 50,000 a day in all |
| Token requests | 60 a minute from one network |
| Connector tokens | 20 active for each account, at most 10 new ones an hour |

A network is one IPv4 address or an IPv6 /64. For registrations, an IPv6 /48
also has a limit of 600 a day. Over a limit, Kamille answers with status 429
and `Retry-After`. Food search, recipe import and other features keep their
own limits.

The network limits need the visitor's real address. If all visitors seem to
come from your proxy, they share these limits. See
[behind a TLS proxy](self-hosting.md#behind-a-tls-proxy).

## Addresses

All are on the public origin, or on the API origin if you use a separate one.

| Address | Purpose |
| --- | --- |
| `/mcp` | The MCP server. Accepts `POST` |
| `/.well-known/oauth-protected-resource/mcp` | Names the MCP server and who issues its tokens |
| `/.well-known/oauth-protected-resource` | The same document |
| `/.well-known/oauth-authorization-server` | The OAuth addresses and abilities |
| `/.well-known/openid-configuration` | The same document, for apps that look here. Kamille is not an OpenID provider |
| `/oauth/register` | An app registers itself |
| `/oauth/authorize` | Checks the request and opens the consent page |
| `/oauth/token` | Issues and renews tokens |
| `/oauth/revoke` | An app gives up its access |

The consent page is `/oauth/consent` on the public origin. It uses
`/api/oauth/consent`.

## Behind a reverse proxy

With Compose, forward everything for your host to `127.0.0.1:8080` as in the
[hosting guide](self-hosting.md#network-and-registration). If you list paths
one by one, include all the addresses above, `/oauth/consent`, `/api/` and
`/kamille-uploads/`.

- **Keep `/.well-known/` reachable.** Some proxies answer this path themselves
  for certificates. Reserve only `/.well-known/acme-challenge/` for that.
- **Pass `Authorization`, `Accept`, `Content-Type` and `MCP-Protocol-Version`
  on** to the API, and `WWW-Authenticate` and `Retry-After` back.
- **Do not put another sign-in in front of** `/mcp`, `/.well-known/`,
  `/oauth/register`, `/oauth/token` and `/oauth/revoke`. The assistant's
  server cannot pass it. The same goes for bot checks.
- **Do not cache** `/mcp` or `/oauth/`.
- **Keep the original `Host` and query.** Upload addresses are signed for them.

### Check it

```sh
curl -fsS https://kamille.example.org/.well-known/oauth-authorization-server
curl -fsS https://kamille.example.org/.well-known/oauth-protected-resource/mcp
curl -sS -i -X POST https://kamille.example.org/mcp
```

`issuer` in the first answer must be your exact origin, and `resource` in the
second must end in `/mcp` on it. The third must be status 401 with a
`WWW-Authenticate` header that names the second address. Then connect an
assistant and ask it to run `whoami`.

## For people who write an assistant

### Transport

- `/mcp` speaks Streamable HTTP without sessions or a server stream. Send
  `POST` with `Content-Type: application/json` and an `Accept` header that
  names both `application/json` and `text/event-stream`. Answers are JSON.
  Other methods get status 405 with a valid token.
- A server that cannot save anything, or runs no background jobs, cannot check
  a token. It answers every call that has one with status 503 and the error
  "Temporarily unavailable."
- Protocol versions are `2025-11-25`, `2025-06-18`, `2025-03-26`, `2024-11-05`
  and `2024-10-07`.
- The server offers tools only. The token goes into the `Authorization`
  header. Cookies are ignored.

### Registration

- Send JSON to `/oauth/register` with 1 to 10 `redirect_uris` of at most 2,000
  bytes together. Allowed are `https`, `http` on `localhost`, `127.0.0.1` or
  `[::1]`, and most app schemes. Fragments and credentials are refused. The
  port of a loopback address can change later.
- `token_endpoint_auth_method` is `none`, `client_secret_basic` or
  `client_secret_post`. The default is `client_secret_basic`.
- A registration that nobody uses is removed after 2 days.

### Sign-in and tokens

- Only the authorization code flow with PKCE and `S256` works. A parameter
  sent twice is refused.
- Scopes are `read` and `write`. `write` includes `read`. A request without a
  scope asks for both, and the person can reduce it to `read`. Check the
  `scope` in the token answer.
- `resource` is optional. If sent, it must be the MCP address.
- A code works once, for 10 minutes. The answer after the consent page
  contains `iss`.
- An access token lasts 1 hour. Every renewal returns a new refresh token.
  Using an old one more than 30 seconds after its renewal ends the access. A
  refresh token that was not used for 90 days expires.
- Revoking an access token ends only that token. Revoking a refresh token ends
  the whole connection.
