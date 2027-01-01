# Optional integrations

Kamille works without any outside account. This guide covers every service
you can add, what to register with each provider, and which settings the API
reads. AI assistants have [their own guide](assistants.md).

There are three kinds of integration.

- **Each person brings a key.** Hevy works this way. You set nothing.
- **You register an app, each person connects.** GitHub, Google Calendar,
  Hardcover, Spotify, Strava, Todoist and Whoop.
- **You set a key for the whole installation, or none is needed.** Films and
  TV, shared book search, food search, weather and maps.

| Service | What people get | What you set |
| --- | --- | --- |
| [Hevy](#hevy) | Strength workouts and measurements, both ways | Nothing |
| [GitHub](#github) | Daily counts of commits, pull requests, reviews, comments and issues | A GitHub App |
| [Google Calendar](#google-calendar) | Calendar events, read only | An OAuth client, and a switch for [each account](#google-calendar) |
| [Hardcover](#hardcover) | Their book shelf, both ways, and book search | An OAuth app |
| [Spotify](#spotify) | Recent listens, top tracks and artists, playlists | An app |
| [Strava](#strava) | Runs, rides and other activities with photos | An app, optionally a webhook |
| [Todoist](#todoist) | Tasks, projects, labels and filters, both ways | An app, optionally a webhook |
| [Whoop](#whoop) | Recovery, sleep, strain, workouts and measurements | An app |
| [TMDB](#films-and-tv-tmdb) | Film and TV search, details and Letterboxd import | An API token |
| [Hardcover catalogue](#shared-book-search) | Book search and imports without a Hardcover account | An API token |
| [Food data](#food-data) | Food search and barcodes | Nothing, or a USDA key |
| [Weather and maps](#weather-and-maps) | Daily weather, route maps | Nothing |

Mail delivery is described in [public origins](origins.md#email-and-privacy-contacts)
and mobile push in [background jobs](rust-jobs.md#notifications-summaries-and-apns).

## Before you start

1. **Set the public address.** Put the exact address people open in
   `KAMILLE_PUBLIC_ORIGIN` in `.env`. The API builds every callback from it
   and ignores the address of the request. The examples below use
   `https://kamille.example.org`. Providers may refuse plain HTTP addresses.
2. **Keep the encryption key.** `INTEGRATIONS_KMS_KEY` encrypts people's
   tokens and Hevy keys. `scripts/configure.sh` writes it to `.env`. It is the
   standard base64 form of 32 random bytes. Back it up. With another key,
   stored connections cannot be read and people have to connect again. What
   happens without a valid key depends on the set-up.
   - **With Compose, the API does not start.** If the key is missing or empty,
     `docker compose up` stops with an error that names it. If it is not 32
     bytes in base64, the API exits with `missing integration encryption key`,
     and Docker keeps restarting it.
   - **Without Compose, it depends on the background jobs.** With
     `KAMILLE_RUST_JOBS=1` the API exits with the same message. Without the
     jobs it starts, but all eight connections are hidden, Hevy included.
3. **Put provider settings in `.env.integrations`** next to `compose.yaml`, one
   `NAME=value` per line, without spaces around the value. Only the API reads
   this file. Compose does not pass these names on from `.env`. Start from the
   example, in which every setting is switched off. The
   [settings reference](configuration.md) lists all of them.

   ```sh
   cp -n .env.integrations.example .env.integrations
   chmod 600 .env.integrations
   ```

4. **Apply every change** by recreating the API. The web image needs no rebuild.

   ```sh
   docker compose up -d --force-recreate api
   ```

Never put a provider secret into a web build.

## Connecting with OAuth

All seven services with an app work in the same way.

- **Callback address.** Register exactly
  `https://kamille.example.org/api/integrations/<slug>/callback`. The slug of
  each service is in its section. Without Compose or on a
  [separate API host](origins.md#static-site-with-a-separate-api) the callback
  still starts with the public origin.
- **Start in Kamille.** A person opens **Integrations**, chooses the service
  and approves it at the provider. The provider must return to the same
  browser within 10 minutes. Kamille refuses a callback that it did not start,
  that was used before or that belongs to another Kamille account.
- **Both values are required.** With only a client ID or only a secret, the
  service stays hidden.
- **Scopes are fixed.** Kamille always asks for the scopes listed here. If the
  provider wants you to select them in the app's settings, select the same.
- **Tokens renew themselves.** Kamille stores them encrypted and renews them
  before or when they run out. If the provider ends the access, the service
  asks the person to reconnect.

The provider calls the browser back, not your server. Only the
[webhooks](#webhooks) need an installation that the internet can reach.

### Check a connection

1. Open **Integrations** in the web app. A service with complete settings is
   listed. A hidden one has a missing or partial setting.
2. Connect it. A message confirms it, or says what to change.
3. Choose **Sync now** and look at the sync history on the same page. After that
   Kamille syncs on the [schedule](rust-jobs.md#queue-layout).

A listed service only shows that settings are present. Wrong credentials or a
wrong callback address appear when someone connects.

### Turn a service off

1. Ask people to disconnect it on **Integrations** first. Kamille then deletes
   the keys it has stored, and asks the provider to end the access:
   - **Hevy, Spotify and Google Calendar**: it deletes the keys at once and asks
     nobody.
   - **Strava, Todoist and Hardcover**: it deletes the keys at once and then asks
     the provider once.
   - **GitHub**: it asks GitHub once and then deletes the keys, also if GitHub
     does not work. If the API stops in between, the hourly check finishes this,
     but only while the settings of GitHub are there.
   - **Whoop**: it asks Whoop and then deletes the keys. If Whoop does not work,
     the keys stay for two hours at most, and Kamille asks again every half hour.
     It uses them for nothing else. If the API starts again in that time, it asks
     once more and deletes them. Only while it is stopped, nothing can be deleted.

   People can also remove the app at the provider themselves.
2. Remove the settings from `.env.integrations` and recreate the API. You don't
   have to wait for Whoop. Without its settings, Kamille deletes the keys that
   are left of a disconnect when it starts, and does not ask Whoop. Those of the
   last five minutes follow a few minutes later.

Removing the settings alone hides the service and stops its syncs. It deletes
no keys or imported data of people who are still connected, and nobody can
disconnect in the web app until the settings are back.

## Hevy

Workouts, exercises, routines and body measurements from Hevy. Workouts that
someone finishes in Kamille are sent to Hevy. Each person can turn that off in
**Settings** under **Fitness**. Measurements can also be sent to Hevy.

- **Set per account.** A person pastes the API key from their own Hevy
  settings. Hevy decides who can get a key. You set no variables.
- **Check.** Kamille tries the key at Hevy before it saves it and says if Hevy
  refuses it.
- **Disconnect.** Deletes the key and stops syncing. Imported workouts stay.

## GitHub

Counts of commits, pull requests, reviews, comments and issues for each day,
including private repositories the person chooses. Kamille stores no code or
commit messages. Friends can see the totals unless the person turns sharing
off.

- **App.** Register a **GitHub App**, not an OAuth app. If others use your
  installation, allow any account to install it.
- **Callback.** `https://kamille.example.org/api/integrations/github/callback`
- **Setup address.** `https://kamille.example.org/api/integrations/github/setup`.
  GitHub opens it after someone installs the app, and Kamille starts a sync.
- **Authorization during installation.** Leave this option off. Such a
  callback was not started in Kamille and is refused.
- **Webhook.** Kamille has none for GitHub. Turn it off in the app.
- **Permissions.** Kamille sends no scopes. The app's permissions decide what
  it can read. Give it **read-only** access to the repository's metadata,
  contents, issues and pull requests. Contents are needed to count commits in
  private repositories. It needs no write access.

| Variable | Required | Value |
| --- | --- | --- |
| `GITHUB_APP_CLIENT_ID` | Yes | The app's client ID, not its App ID |
| `GITHUB_APP_CLIENT_SECRET` | Yes | A client secret of the app |
| `GITHUB_APP_SLUG` | Yes | The app's name in its address, `github.com/apps/<slug>` |

If one is missing or the slug is not valid, GitHub is hidden and its page says
that it is not available on this server.

After connecting, Kamille sends people who have not installed the app to
GitHub's installation page. There they choose the repositories. Public
activity is read without an installation. Both expiring and non-expiring user
tokens work.

**Disconnect** revokes the access at GitHub and deletes the counts,
repositories and pull requests in Kamille. The app stays installed until the
person removes it at GitHub.

## Google Calendar

Events of the calendars a person chooses, from 14 days back to 56 days ahead.
Kamille never changes a calendar.

Kamille shows it only to accounts that have the `google_calendar` feature. An
operator [switches it on](cli.md#features-of-one-account) for each account.

- **App.** An OAuth client for a web application in a Google Cloud project.
  Turn on the Google Calendar API in the same project. Google can limit an app
  that is still in testing to the accounts you list there.
- **Callback.** `https://kamille.example.org/api/integrations/google-calendar/callback`
- **Scopes.** Add both to the consent screen.

  ```text
  https://www.googleapis.com/auth/calendar.calendarlist.readonly
  https://www.googleapis.com/auth/calendar.events.readonly
  ```

- **Rules Kamille depends on.** The person has to grant both scopes. Google has
  to return a refresh token, so Kamille asks for offline access and for
  consent each time. It uses PKCE.

| Variable | Required | Value |
| --- | --- | --- |
| `GOOGLE_CALENDAR_CLIENT_ID` | Yes | The OAuth client ID |
| `GOOGLE_CALENDAR_CLIENT_SECRET` | Yes | Its secret |
| `GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET` | No | An older pair, used only if the pair above is incomplete. The pairs are never mixed |

| Message | What to do |
| --- | --- |
| Kamille needs both calendar permissions | Connect again and leave both boxes ticked |
| Google did not give Kamille lasting access | Remove the app in the Google Account, then connect again |
| The Google Calendar API is turned off | Turn it on in the Google Cloud project |

**Disconnect** deletes the calendars, events and stored access in Kamille. It
does not end the access at Google. The person can remove it in their Google
Account.

## Hardcover

The person's shelf, reading dates, ratings and reviews, both ways, and book
search through their account.

- **App.** An OAuth app at Hardcover.
- **Callback.** `https://kamille.example.org/api/integrations/hardcover/callback`
- **Scopes.** `read:me:content read:library write:library write:reviews read:catalog`
- **Rules Kamille depends on.** PKCE, a refresh token with every access token,
  and `iss=https://api.hardcover.app` in the callback.

| Variable | Required | Value |
| --- | --- | --- |
| `HARDCOVER_CLIENT_ID` | Yes | The app's client ID |
| `HARDCOVER_CLIENT_SECRET` | Yes | The app's client secret |

If one is missing, people cannot connect Hardcover. Book search can still work
with a [shared token](#shared-book-search).

**Disconnect** revokes the access at Hardcover. Saved books stay in Kamille
and at Hardcover.

## Spotify

Recent listens, top tracks and artists, playlists and Liked Songs. Only the
person sees them, unless they choose to share songs they add to playlists.

- **App.** An app in Spotify's developer dashboard that uses the Web API.
- **Callback.** `https://kamille.example.org/api/integrations/spotify/callback`
- **Scopes.** `user-read-recently-played user-top-read playlist-read-private playlist-read-collaborative user-library-read`
- **Who can connect.** While Spotify limits your app to listed users, add each
  person's Spotify email to the app's users. Otherwise Kamille shows that
  Spotify denied access.

| Variable | Required | Value |
| --- | --- | --- |
| `SPOTIFY_CLIENT_ID` | Yes | The app's client ID |
| `SPOTIFY_CLIENT_SECRET` | Yes | The app's client secret |
| `SPOTIFY_RETENTION_DAYS` | No | Days to keep Spotify data, a whole number from 1 to 183. The default is 30. With any other value the API does not start and its log names the setting |
| `SPOTIFY_INSIGHTS` | No | `off` hides the listening insights and stops collecting data for them. Anything else leaves them on |

If the ID or secret is missing, Spotify is hidden. Check
[Spotify's terms](../THIRD_PARTY_NOTICES.md#connected-services) before you keep
data longer.

**Disconnect** deletes the credentials, listening history, top lists and
playlists from Kamille at once. It does not end the access at Spotify. The
person can remove the app in their Spotify account.

## Strava

Activities with routes, photos, comments and kudos. The history arrives over
several syncs because Strava limits requests for the whole app. Kamille reads
the limits from Strava's answers and waits when they are used up.

- **App.** An API application in Strava's settings. If Strava asks for a
  callback domain only, enter the host, for example `kamille.example.org`.
- **Who can connect.** Expect a new application to work only for the Strava
  account that owns it. Others can connect after Strava raises the
  application's athlete limit, which you have to request from Strava. Plan for
  this before you offer Strava to other people. Kamille does not recognize this
  limit. If Strava refuses someone because of it, Kamille can only say that it
  couldn't connect.
- **Callback.** `https://kamille.example.org/api/integrations/strava/callback`
- **Scopes.** `read,activity:read_all`. Strava lets a person untick the second
  one. Kamille then does not connect and says why.
- **One Kamille account per athlete.** A Strava account that is connected to
  one Kamille account cannot be connected to a second one.

| Variable | Required | Value |
| --- | --- | --- |
| `STRAVA_CLIENT_ID` | Yes | The application's client ID |
| `STRAVA_CLIENT_SECRET` | Yes | The application's client secret |
| `STRAVA_WEBHOOK_VERIFY_TOKEN` | For the [webhook](#strava-webhook) | A random text you choose |
| `STRAVA_WEBHOOK_SUBSCRIPTION_ID` | For the [webhook](#strava-webhook) | The number Strava returns for your subscription |

If the ID or secret is missing, Strava is hidden. Syncs work without the
webhook.

**Disconnect** deletes all imported Strava activities and photos and asks
Strava to end the access.

## Todoist

Tasks, projects, sections, labels, filters and comments. Changes go both ways.

- **App.** An app in Todoist's developer settings.
- **Callback.** `https://kamille.example.org/api/integrations/todoist/callback`
- **Scopes.** `data:read_write,data:delete,project:delete`
- **Token lifetime.** Kamille accepts tokens that expire and older ones that
  do not.

| Variable | Required | Value |
| --- | --- | --- |
| `TODOIST_CLIENT_ID` | Yes | The app's client ID |
| `TODOIST_CLIENT_SECRET` | Yes | The app's client secret. Also verifies the [webhook](#todoist-webhook) |

If one is missing, Todoist is hidden. Tasks in Kamille work without it.

**Disconnect** revokes the access at Todoist. Imported tasks stay in Kamille
and nothing changes in Todoist.

## Whoop

Recovery, sleep, strain, workouts and body measurements.

- **App.** An app in Whoop's developer dashboard.
- **Callback.** `https://kamille.example.org/api/integrations/whoop/callback`
- **Scopes.** `read:recovery read:cycles read:workout read:sleep read:profile read:body_measurement offline`
- **Rules Kamille depends on.** `offline` is needed for a refresh token.
  Kamille sends Whoop a `state` of 8 letters and digits. Other services get a
  longer one.

| Variable | Required | Value |
| --- | --- | --- |
| `WHOOP_CLIENT_ID` | Yes | The app's client ID |
| `WHOOP_CLIENT_SECRET` | Yes | The app's client secret |

If one is missing, Whoop is hidden. Kamille has no Whoop webhook.

**Disconnect** deletes the synced Whoop data in Kamille at once and ends the
access at Whoop. If Whoop or the database does not work at that moment, Kamille
keeps the keys for two hours at most, asks Whoop again every half hour, and then
deletes them. If the API starts again in that time, it asks once more and deletes
them. It uses them for nothing else. The Whoop user ID and the state of the last
sync go together with the keys.

## Webhooks

Webhooks are optional. Without them Kamille still syncs on its schedule. The
provider has to reach your installation over public HTTPS. Your proxy must
forward the paths below without a sign-in page and without changing the body.
With a [separate API host](origins.md#static-site-with-a-separate-api), use
the API's address.

### Strava webhook

It tells Kamille that someone removed the app at Strava. It does not bring new
activities sooner.

1. Set `STRAVA_WEBHOOK_VERIFY_TOKEN` in `.env.integrations` and recreate the API.
2. Create a push subscription for your application with Strava's API. Give it
   this address and the same verify token.

   ```text
   https://kamille.example.org/api/integrations/strava/webhook/callback
   ```

   Strava calls the address while it creates the subscription, and Kamille
   confirms it only if the token matches. Strava's guide to webhook events
   describes the request.
3. Set `STRAVA_WEBHOOK_SUBSCRIPTION_ID` to the number Strava returns and
   recreate the API.

To check step 1, replace `TOKEN` with your value.

```sh
curl -sS 'https://kamille.example.org/api/integrations/strava/webhook/callback?hub.mode=subscribe&hub.verify_token=TOKEN&hub.challenge=test'
```

| Answer | Meaning |
| --- | --- |
| `{"hub.challenge":"test"}` | The verify token works |
| `{"status":"disabled"}` | The API has no verify token |
| Status 403 | The token does not match |

Events carry no signature. Kamille acts only on those with your subscription
number, and then asks Strava whether the access has really ended before it
deletes anything. If Strava's answer is unclear, the person gets a warning
first and has at least 6 days to reconnect. Kamille accepts 120 events a minute
from one network.

To turn it off, delete the subscription at Strava and remove both variables.
Without either of them Kamille answers events with `{"status":"disabled"}` and
ignores them.

### Todoist webhook

It starts a sync soon after a change in Todoist. In the app's settings at
Todoist, add this address and select the events for the changes you want to
arrive sooner. Kamille starts the same sync for every event.

```text
https://kamille.example.org/api/integrations/todoist/webhook
```

There is nothing else to set. Todoist signs each event with the app's client
secret, and Kamille checks `X-Todoist-Hmac-SHA256` against the unchanged body.

```sh
curl -sS -X POST https://kamille.example.org/api/integrations/todoist/webhook
```

`Invalid signature` is the right answer to this unsigned request.
`Todoist is not configured` means that `TODOIST_CLIENT_SECRET` is missing.

To turn it off, remove the webhook in the app's settings at Todoist.

## Films and TV (TMDB)

Search, posters, cast, seasons and episodes come from TMDB. **Without a key,
search finds only titles that are already stored**, and a new installation has
none. The [media catalogue guide](media-catalog.md) covers caching and the
optional background worker.

| Variable | Required | Value |
| --- | --- | --- |
| `TMDB_API_READ_ACCESS_TOKEN` | This or the key | The API Read Access Token of a TMDB account, sent as a bearer token |
| `TMDB_API_KEY` | This or the token | The older API key. Used for everything, but only if the token is missing |

Set one of the two. Kamille uses the token if both are set.

- **Register.** Create an API key in the settings of a TMDB account. Read
  [TMDB's terms and attribution rules](https://developer.themoviedb.org/docs/faq).
- **Check.** Search for a film on the **Movies & TV** page and choose **Search TMDB**.
- **Turn off.** Remove the variables and recreate the API. Titles stay on
  people's shelves. Their TMDB details are cleared after 180 days.

## Shared book search

Book search and Goodreads or StoryGraph imports use the person's own
[Hardcover](#hardcover) connection. With a shared token, people without one
can use them too.

| Variable | Required | Value |
| --- | --- | --- |
| `HARDCOVER_CATALOG_TOKEN` | No | A Hardcover API token that can read the catalogue (`read:catalog`). A leading `Bearer` is accepted |

- **When it is missing.** People without a Hardcover connection are asked to
  connect Hardcover to search or import books. Set up this token, the
  Hardcover app or both. With neither, nobody can look up books.
- **Register.** See [Hardcover's API guide](https://github.com/hardcoverapp/hardcover-docs/blob/main/src/content/docs/api/Getting-Started.mdx).
- **Check.** Search for a book as someone who has not connected Hardcover.
- **Turn off.** Remove the variable and recreate the API.

## Food data

Food search and barcode scans ask USDA FoodData Central and Open Food Facts.
Both are on by default. The server sends the search text or barcode, not who
asked.

| Variable | File | Required | Value |
| --- | --- | --- | --- |
| `USDA_FDC_API_KEY` | `.env.integrations` | No | Your key for [FoodData Central](https://fdc.nal.usda.gov/). Without it the API uses the public `DEMO_KEY`, which has low limits |
| `KAMILLE_RUST_PICTURES` | `.env` | No | `1` lets Kamille look up product pictures at Open Food Facts for logged foods, also for earlier entries. The default is `0` |

- **When a source does not answer.** The search shows the results of the other
  one and of saved foods.
- **Check.** Search for a common food, then scan or type a barcode.
- **Turn off.** `KAMILLE_RUST_PICTURES=0` stops the pictures. There is no
  setting for food search itself. People can still add their own foods.

Open Food Facts needs no key.

## Weather and maps

No keys and no settings.

- **Weather** comes from Open-Meteo. It starts when a person chooses a place in
  **Settings** and stops when they remove it. The server sends the
  place's coordinates, rounded to one decimal, and the text of a place search.
- **Route maps** load their tiles from OpenFreeMap. The person's browser
  contacts it directly.

See the [credits and terms](../THIRD_PARTY_NOTICES.md#connected-services) of
these services.

## Problems

| What you see | Likely cause |
| --- | --- |
| The API does not start and its log says `missing integration encryption key` | `INTEGRATIONS_KMS_KEY` is not 32 bytes in base64 |
| The API does not start and its log names `SPOTIFY_RETENTION_DAYS` | It is not a whole number from 1 to 183 |
| Every service is missing, also Hevy | An API without background jobs has no valid `INTEGRATIONS_KMS_KEY` |
| One service is missing | One of its variables is empty, misspelled or in `.env` instead of `.env.integrations`, or the API was not recreated |
| The provider reports a wrong redirect address | The registered callback differs from `KAMILLE_PUBLIC_ORIGIN`, for example in the host, the port or `http` |
| "Couldn't connect" after approving | The client secret is wrong, the 10 minutes passed, or the browser came back under another host name |
| "Started from a different Kamille account" | Someone else is signed in to Kamille in this browser. Start again |
| Strava works for you and nobody else | The application's [athlete limit](#strava) at Strava |
| It worked, now it asks to reconnect | The provider ended the access |
| Every sync fails after a move or a restore | `INTEGRATIONS_KMS_KEY` changed. Put the old key back, or have people connect again |
