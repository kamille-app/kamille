# Rust jobs

The API runs the job workers and the scheduler in its own process. There is no separate worker service.

## Standalone deployment

1. Follow [migrations and database access](../api/README.md#migrations-and-database-access) before starting the API.
2. Configure the [public listener](../api/README.md#running-the-listener) with its writer enabled, `BETTER_AUTH_SECRET`, `REDIS_URL`, `KAMILLE_JOBS_DATABASE_URL` and `KAMILLE_PUSH_DATABASE_URL`. Keep the same `INTEGRATIONS_KMS_KEY` (32 bytes encoded in standard base64) across releases. Another key cannot read the stored credentials.
3. Set `KAMILLE_RUST_PUSH=1` with the restricted push login and APNs keys. Without it, or with `0`, push is off. Then APNs must not be configured and the push queue must be idle. **Both settings require the push login.** With delivery disabled Rust still [acknowledges badge claims](../api/server/src/jobs/effects.rs) without sending them. `KAMILLE_RUST_PICTURES=1` turns on [product pictures](#pictures-and-catalogue-maintenance). Choose `EMAIL_DELIVERY` explicitly. Use `off` for isolated tests.

   All other jobs always run on a server that can save. [start.rs](../api/server/src/start.rs) checks the settings before the API opens a connection. Current versions do not need `KAMILLE_API_MODE`, but setting it to `public` is harmless and required for older images.

4. Configure private storage with `S3_ENDPOINT`, `S3_REGION`, `S3_BUCKET`, `S3_ACCESS_KEY_ID`, `S3_SECRET_ACCESS_KEY` and the optional `S3_PUBLIC_BASE_URL`. Review provider keys, callback URLs, webhook verification and [catalogue limits](media-catalog.md#enable-and-stop-the-worker) for the integrations in use. The built-in schedule sends summary emails without `SUMMARY_EMAIL_CRON_SECRET`. Set that only for an outside scheduler that calls `POST /api/internal/summary-emails` on the API. The Compose web container does not forward this path. Keep credentials on the API.
5. Check `GET /readyz`, schedule registration, queue ages, failures and actual completions.

## Queue layout

The [registry](../api/server/src/jobs/registry.json) lists every job. Those without a schedule, in UTC, start from a request or from another job. The [scheduler](../api/server/src/jobs/schedules.rs) checks existing schedule definitions and gives `kamille` global concurrency one. The API does not start if a stored schedule differs from its definition. It also does not start while a queue that nobody would read has work, such as [the old queue](#the-old-queue) or `kamille-push` with [push off](#turning-push-off).

| Queue              | Jobs                                                                                                                     |
| ------------------ | ------------------------------------------------------------------------------------------------------------------------ |
| `kamille`          | Every job that is not in another row. The schedules are below                                                           |
| `kamille-push`     | `push-alert` and `push-badge`, without a schedule                                                                        |
| `kamille-pictures` | `food-pictures` at seconds 10 and 40 each minute when enabled                                                            |
| `kamille-media`    | `media-catalog-warm` at second 23 each minute when any daily limit is positive                                           |

The schedules by feature, in UTC. Minutes are those of each hour. Several polls also finish disconnects or erasures. Add a job to the entry of its feature.

- **Server**: `summary-emails` hourly at minute 00. `storage-erasure` every ten minutes from minute 04, which also finishes file moves. Daily `notification-prune` 04:23, `sync-run-prune` 04:29, `idempotency-key-prune` 04:35 and `expired-row-prune` 04:47. These also clean up uploads, unused OAuth clients, the task sync log and the Redis job history.

- **Music**: `spotify-poll` at 00/30. `spotify-cleanup` daily at 03:17.

- **Connections**: none.

- **Books**: `hardcover-poll` at 07/22/37/52.

- **Watching**: `tmdb-catalog-refresh` daily at 04:41. It also cleans up abandoned imports.

- **Imports**: none. They start from a request.

- **Social**: none.

- **Health**: `google-calendar-poll` at 03/18/33/48. `whoop-poll` at 20/50. `weather-finalize` at 26. `apple-health-erasure` every minute.

- **Fitness**: `hevy-poll` at 10/40. `strava-poll` at 05.

- **Nutrition**: `check-in-notify` at 13.

- **Productivity**: `todoist-poll` at 02/17/32/47. `github-poll` at 27.

- **Identity**: none.

Summaries and check-ins are due from 07:00 in the person's time zone, also across daylight saving changes. The summary scheduler ID is `summary-emails-dispatch`.

### The old queue

Older versions had their jobs on `kamille-maintenance` unless `KAMILLE_STANDALONE` was `1`. Compose always set it. Nothing reads that queue now, so the API stops with a message that names it while it has a job or a schedule. Its schedules never go away by themselves.

1. Stop every API. Do this at a time when nobody imports a file.
2. Look at what is there, with the address in `REDIS_URL`:

   ```sh
   redis-cli -u "$REDIS_URL" --scan --pattern 'bull:kamille-maintenance:*'
   ```

3. Delete it:

   ```sh
   redis-cli -u "$REDIS_URL" --scan --pattern 'bull:kamille-maintenance:*' | xargs redis-cli -u "$REDIS_URL" unlink
   ```

4. Start the new version. It adds all schedules to `kamille`.

What people saved is in PostgreSQL and stays. A sync that waited there starts again with its schedule. A reminder about a weekly check-in that waited there is not sent, and an import that was running has to be started again.

### Turning push off

The API stops while `kamille-push` has a message and `KAMILLE_RUST_PUSH` is not `1`, because nobody would send it. Start it with push on until the queue is empty, which takes at most some minutes. Then remove the APNs settings and `KAMILLE_RUST_PUSH`.

## Delivery and recovery

- Polls and most maintenance jobs get one attempt per tick. Summaries and Spotify cleanup get three with exponential delays starting at 30 seconds. [APNs](../api/server/src/jobs/push.rs) allows six attempts with provider-directed delays or a 30-second fallback.
- Todoist distinguishes edits, webhooks, retries and page opens. It keeps one follow-up during active work. GitHub and Hardcover also coalesce pending work. Badge updates use per-device delays.
- When the API stops, it takes no new jobs and gives the running ones up to 26 seconds. Work that is cut off is usually done again later, but not always: new tokens of a connected service can be lost then, and the person has to connect again. New tokens of Hardcover get until 35 seconds after the signal to be saved. Compose waits 40 seconds before it ends the API by force. Without Compose, give it the same time. Docker alone waits only 10.
- The syncs of Strava, WHOOP and Hevy cannot use [`record`](../api/crates/platform/src/jobs/ends.rs) for the end of a run as they are. When the database does not take the report of a run, they record a second end, `error`. But `record` takes the `Ended` of a run, so there is only one. It also repeats every error. A report that the database refuses for good would keep the job for 45 seconds and leave the run open, where these jobs record `error` at once today. Settle two things before one of them changes: which errors are worth another try, and how much time the second end gets. It has to fit into the lease as well, and after a database that did not answer it makes no sense.
- Recheck eligibility, account deletion, running syncs, import generations, quotas and delivery windows before sending. A lease alone cannot prevent duplicate external requests after a lost response. Use provider idempotency keys where available and reconcile uncertain sends before resubmitting.

## Providers and maintenance

The [maintenance consumer](../api/server/src/jobs/mod.rs) runs the scheduled jobs of the queue `kamille`. These cover Spotify expiry, sync runs and unused OAuth clients, expired rows and Redis history, idempotency and task logs, notifications and abandoned uploads, Apple Health erasure, storage cleanup, weekly nutrition reminders, Google Calendar sync, hourly GitHub polling, summary emails, Hardcover, Hevy, Strava, Todoist and WHOOP sync, daily TMDB maintenance and weather finalization.

### Connections and sync

[Todoist sync](../api/server/src/jobs/todoist/mod.rs) handles scheduled and manual imports, edits, page opens and webhook delivery. The worker imports linked tasks and lists, notes, filters and views. It refreshes productivity during scheduled syncs. A committed journal keeps outbound command and temporary IDs stable across retries. If an unresolved batch is more than thirteen days old, reconcile it with the provider before any replay. A [token refresh](../api/server/src/todoist_refresh.rs) holds no database connection while it waits for Todoist. Requests and jobs of one process take turns per account, and API processes claim each refresh in the database. The loopback rehearsal covers an ambiguous write and recovery.

[Hardcover and Todoist connections](../api/server/src/jobs/library_connection.rs) need `HARDCOVER_CLIENT_ID`, `HARDCOVER_CLIENT_SECRET`, `TODOIST_CLIENT_ID`, `TODOIST_CLIENT_SECRET` and `INTEGRATIONS_KMS_KEY`. Like every provider, they use callback URLs on [your public origin](integrations.md). Linking queues a manual sync for the corresponding consumer. If the database fails while the first tokens are saved, the worker repeats that for up to 15 seconds while the person waits. The same goes for Spotify, Strava, WHOOP and GitHub. Disconnect deletes local credentials and cancels active syncs before best-effort revocation with the last access token. Provider-side revocation is unconfirmed if the token has expired or the provider is unavailable.

[Spotify](../api/crates/music/src/inbound/jobs.rs) handles linking, half-hourly polls and manual sync. It needs `SPOTIFY_CLIENT_ID`, `SPOTIFY_CLIENT_SECRET` and `INTEGRATIONS_KMS_KEY`. `SPOTIFY_RETENTION_DAYS` is optional, from 1 to 183 and 30 by default. `SPOTIFY_INSIGHTS=off` turns the insights off. Private playlist reads stage pages separately from live tracks. Feed writes require a matching, current opt-in and playlist owner. Rehearse an account switch, token rotation, rate limits, refused playlists, Liked Songs and sharing with a controlled account.

[Strava](../api/server/src/jobs/strava/mod.rs) uses `STRAVA_CLIENT_ID`, `STRAVA_CLIENT_SECRET`, `INTEGRATIONS_KMS_KEY` and private object storage. Rust handles scheduled and manual sync, individual workout refreshes, link and disconnect. The offline rehearsal covers refresh-token rotation, new tokens whose save fails, history checkpoints, repeated pages, private photos, comments, kudos and switching athletes. A local disconnect removes imported data and queues unreferenced photos for deletion. Remote deauthorization is best effort.

[Hevy](../api/server/src/jobs/hevy/import/mod.rs) handles connection checks, manual and scheduled sync. It needs `INTEGRATIONS_KMS_KEY` even when workout export is disabled. The offline rehearsal exercises pagination, incomplete reads, progress conflicts and recovery after a lost response.

[WHOOP](../api/server/src/jobs/whoop/mod.rs) uses `WHOOP_CLIENT_ID`, `WHOOP_CLIENT_SECRET` and `INTEGRATIONS_KMS_KEY` for account changes, manual and scheduled syncs. A WHOOP day is the day the person woke up. `kamille_worker_whoop` works out that date from the merged row on every save and ignores the one it is sent. A disconnected account loses its imported days and measurements immediately. The erasure mark lets a later poll finish interrupted credential cleanup. Test with a local provider and restricted login using `scripts/queue-maintenance.sh`.

[Google Calendar polling](../api/server/src/jobs/calendar/mod.rs) uses `INTEGRATIONS_KMS_KEY` and the `GOOGLE_CALENDAR_CLIENT_ID` and `GOOGLE_CALENDAR_CLIENT_SECRET` pair, falling back to the `GOOGLE_CLIENT_ID` and `GOOGLE_CLIENT_SECRET` pair. Without an OAuth client it returns zero counts. A feature grant and active account are required. A refresh rotates tokens under the current grant, and each calendar is reconciled only after all pages have been read. The worker checks for selection changes again before closing the run. The scheduled poll is read-only at Google. Manual requests and calendar selection changes use this same sync code. The worker also processes Calendar OAuth callbacks and disconnections. It accepts only single-use packets tied to that user, provider and operation. Changing the primary Google account removes the previous calendar sources and events. This does not enable Google sign-in. The local rehearsal uses an isolated database and loopback provider for two passes including a rejected token, rotation, multiple pages and a quiet second pass.

### Notifications, summaries and APNs

The [social notification pump](../api/server/src/jobs/social.rs) processes queued friend actions, blocks, likes, comments and abuse reports. Use UTC for worker timestamps. The app dashboard and training week still use the viewer's time zone. The worker applies blocks, stale reaction checks, inbox preferences, push budgets and email limits in PostgreSQL before committing a notification. It then queues device alerts and sends the email with the API mail transport. External delivery is best effort. A crash after committing can lose a push or email, and an ambiguous send is never automatically retried. The inbox remains available if enabled. Reports stay in Problems without sending a report email.

[Weekly check-ins](../api/server/src/jobs/check_ins.rs) run after 07:00 local time for recent loggers. The worker reuses the API plan calculation and claims the week while enqueuing two delayed `check-in-alert` jobs on `kamille`. The consumer rechecks the week, ownership, preferences and verification. It persists a marker before sending mail and retries only definite refusals. Partial sweep failures are grouped under the job name in Problems.

[Summary emails](../api/server/src/jobs/summaries/mod.rs) support hourly checks and on-demand sends. The three schedules have independent local dates. An empty window advances only the scheduled cursor. Scheduled mail waits until 10:00 local time for a connected WHOOP account without a morning score. Before sending, recheck the address, verification and scheduled opt-in. A lost provider response keeps the claim. Only a definite refusal releases it. Permanent bounces stop sends for that address. Manual sends have a cooldown and an hourly limit and leave the scheduled cursor alone. The [Rust renderer](../api/server/src/jobs/summaries/render.rs) builds HTML and plain text from the same owner-scoped data. Check daily, weekly and monthly versions, including links and missing data, with an allowlisted inbox before live delivery.

Configure `EMAIL_DELIVERY` explicitly on the API. For production delivery, [configure the sender, origin and Cloudflare credentials](origins.md#email-and-privacy-contacts) and explicitly select `live`. Use `allowlist` with `EMAIL_ALLOWLIST` for test recipients or `off` to disable these reminders by email. Configure APNs on the API for push reminders.

Upload cleanup records the original and variants in the durable storage erasure table. The storage handler deletes the objects after the 15-minute grace period. Jobs only return counts and status to Redis.

The [exercise linker](../api/server/src/jobs/exercise_link.rs) consumes the database-backed fitness `link` action. It defers while Hevy template sync is incomplete, matches exact template IDs, names and reviewed aliases, and creates private exercises for unmatched titles. Each batch rechecks the owner, parent, current title and unlinked state. This runs on exercise reads. Hevy sync and Strava refresh have separate handlers.

The [push consumer](../api/server/src/jobs/push.rs) handles both alerts and badge jobs on the `kamille-push` queue. At send time it checks registration, session, recipient preferences and visibility. The API signs APNs requests in memory. Tokens and notification text stay out of Redis results.

Apply [jobs.sql](../api/grants/jobs.sql) with a separate `push_role` alongside `jobs_role`. Configure `KAMILLE_PUSH_DATABASE_URL`, `REDIS_URL`, `APNS_TEAM_ID`, `APNS_BUNDLE_ID`, `APNS_KEY_ID` and `APNS_KEY` on the writable API. Supply both `APNS_SANDBOX_KEY_ID` and `APNS_SANDBOX_KEY` if using a separate sandbox key. Verify delivery on a test device.

### Pictures and catalogue maintenance

`KAMILLE_RUST_PICTURES` is `0` unless it is set. The API then skips the food picture schedule and worker,
does no automatic Open Food Facts lookups, and stops reporting pending picture
work to the diary. Product picture search and selection return 503. Existing
pictures, personal photo uploads, food searches and barcode scans remain
available. This switch leaves other schedules and worker health checks intact.

Set `KAMILLE_RUST_PICTURES=1` to allow automatic matching. This can send
logged food names and barcodes to Open Food Facts, including earlier entries
when the worker catches up. Apply the same setting to all replicas. BullMQ advances this schedule only when
a worker takes the current occurrence, so a previously scheduled tick stays
dormant until re-enabled. No queue cleanup is required.

The [food picture worker](../api/server/src/public/nutrition_routes/providers/pictures/worker.rs) runs on the `kamille-pictures` queue. Its global concurrency is one. The database shares provider cooldowns across replicas. Each tick keys up to 300 logs, looks up one food and attempts one copy. Timeout and repeated provider refusals count toward durable per-food backoff. New catalogue files and their planned thumbnail keys are registered for cleanup before upload. A changed selection or expired reservation prevents promotion.

Hardcover cover scans and retries go to `kamille`. The [cover consumer](../api/server/src/jobs/covers.rs) reads up to four live library entries, copies the original JPEG, PNG or WebP from a pinned HTTPS connection and attempts both thumbnails. It sets aside missing images until pagination finishes and caps retries at five total attempts. It reserves a new object key on each upload attempt and schedules cleanup of abandoned copies. The source URL must still match at promotion.

The [Hardcover catalog consumer](../api/server/src/jobs/book_cache.rs) runs alongside shared catalogue enrichment. A batch accepts up to 100 records, preserves the cover file and handles invalid rows independently. Full records replace older details. Search results only fill missing fields.

Configure `MEDIA_CATALOG_TMDB_DAILY`, `MEDIA_CATALOG_HARDCOVER_DAILY` and `MEDIA_CATALOG_COVERS_DAILY` for `kamille-media`, together with the optional `HARDCOVER_CATALOG_TOKEN` and `TMDB_API_READ_ACCESS_TOKEN` or `TMDB_API_KEY`. A missing or invalid limit disables its stream. The once-per-minute job runs one turn per enabled stream. These turns share PostgreSQL quota state across restarts. A crash spends the reserved turn. Hardcover preserves a 20% reserve and allows one batch every 30 minutes when quota headers are missing. Catalog covers use system-owned keys, reject redirects and pause for six hours after an unknown download or upload failure. The TMDB stream prioritizes renewal, preserves newer interactive reads and only accepts explicit non-adult titles for discovery.

Opening the watchlist can request image configuration and show refreshes through the API. The Rust worker handles one title per lease and checks the requesting account still tracks it. Missing seasons and the latest numbered season are eligible. Airing shows use a one-day refresh threshold and other titles use thirty days. The daily sweep remains independent of these requests.

The [daily TMDB job](../api/server/src/jobs/tmdb/daily.rs) runs on `kamille` independently of discovery limits. First it [ends abandoned imports](../api/server/src/jobs/expired_imports.rs) from Letterboxd, StoryGraph and Goodreads, records inbox notifications and schedules eligible device alerts. If that fails, the job fails, and nothing else happens in that night. Then the refresh deletes old titles that nobody has, and selects up to 100 titles and up to 20 seasons per title. To avoid starving other maintenance, it stops starting new requests after three minutes or a rate or authorization refusal. The next sweep can pick up outstanding rows. A missing token permits local retention cleanup only. A malformed season response cannot replace the episode list with an empty one.

With APNs enabled the push worker moves badge delivery from the database to Redis. A one-minute lease protects the badge claim and only the claimed generation is acknowledged. If another device read arrives, the new generation stays queued.

### Provider retries and imports

The [GitHub poll](../api/server/src/jobs/github.rs) needs `GITHUB_APP_CLIENT_ID`, `GITHUB_APP_CLIENT_SECRET`, `GITHUB_APP_SLUG` and `INTEGRATIONS_KMS_KEY`. Without one of the three settings for GitHub it only finishes disconnects that were interrupted: it deletes the keys and the counts and does not ask GitHub to end the access. That would need only the ID and the secret, but without the slug GitHub counts as switched off. The worker also exchanges single-use GitHub grants, checks the authenticated viewer and prompts for installation when needed. It stores encrypted credentials and the first sync request atomically. A change of GitHub identity clears the old activity and cursor while preserving the sharing choice. The hourly poll skips busy accounts and submits both historical and incremental reads as `github-sync` jobs. A sync takes 12 minutes at most. An open save of tokens and the end of the run can take 66 seconds each after that. This makes 14:12 of the 15 minutes that the database gives a run, so nothing else may be added there. If no try can record the end, the sync shows as running until the next one starts. For a scheduled sync that can take about an hour. The queued count includes accounts already waiting. A pending delay takes priority over the hourly tick. For a disconnect interrupted more than five minutes ago, it locks the revoked account, attempts remote revocation with a four-second timeout, then deletes local credentials, counts and feed interactions. Reconnection that already completed prevents this cleanup.

[GitHub synchronization](../api/server/src/jobs/github/sync.rs) accepts manual requests from PostgreSQL and runs scheduled, setup and continuation jobs on `kamille`. Like the Todoist sync, it only says which job follows, and [productivity_queue.rs](../api/server/src/jobs/productivity_queue.rs) adds it.

A page and its resume position commit together under the current credential identity. The limits are 12 provider requests for a manual sync and 40 for a background job. The next job continues after two seconds or waits for the provider reset. Repository discovery saves the installation and page across budget interruptions. Only the latest 20 pull request titles are retained at run completion. The offline rehearsal forces a rejected access token, token rotation, a rate-limited private history page and a listing that spans multiple runs.

[Hardcover library sync](../api/server/src/jobs/hardcover/library/mod.rs) uses the connected account for every personal query. New tokens are saved by a [task of their own](../api/server/src/jobs/hardcover/renewal.rs), which a sync or an import waits for before it ends. The worker handles manual and scheduled sync, including outbound writes after a pull and debounced edits. The sync checks local revisions before writes and again before saving provider responses. It skips changed provider snapshots until the next pull.

One book never holds up the others:

| Case | What the sync does |
| --- | --- |
| Removed here and gone at Hardcover | It is done. |
| Changed here and gone at Hardcover | It is added there again, with all its reads. The same for a single read. |
| Hardcover merged the book into another one | The change goes to the same entry of the shelf. The book here changes when the whole shelf is read, at least once a day. |
| Hardcover refuses a change with an `error` of its own, answers with another entry, or does not have the book to add | The sync is done, and its history says how many could not be sent. A scheduled sync, or one that the person asks for, remembers this. Then the change is tried again after a day, after another change of it, or when the person asks for a sync. A push does not remember it, so the next push or sync tries it again. |
| Hardcover refuses five or more in one sync | The rest is still tried, within the limits of one sync, and then the sync fails. |
| No usable answer: no connection, a time limit, an error of the server, too many requests, a refused token, or `errors` instead of data, unless it is for adding a book that Hardcover does not have | The sync fails, and ends after the fifth. |
| A book that this sync added does not show yet when its reads follow | The sync fails and does not add the book again. The next one sends the reads. If the book still does not show by then, that one adds it a second time. |
| More than five books or reads are gone in one sync | The sync ends and fails after five, because such answers are rather wrong. The next scheduled sync goes on, and so does one that the person asks for. Changes here start no push until a scheduled sync has succeeded. |

Hardcover answers an addition with the same errors when it has no such book and when it breaks. So after such an answer the worker asks for the book itself.

Redis keeps the stop for pushes, in `<prefix>:kamille:hardcover-hold:<user ID>`, for a week at most. All replicas share it. The changes stay in PostgreSQL. If Redis loses the key, pushes start again early, and each can again take up to five changes for gone.

Confirm a private book, a reading session, an edit and a delete against a test account before allowing live writes.

[Goodreads and StoryGraph](../api/server/src/jobs/hardcover/imports.rs) always run. Configure `HARDCOVER_CLIENT_ID`, `HARDCOVER_CLIENT_SECRET` and `INTEGRATIONS_KMS_KEY` for connected users and `HARDCOVER_CATALOG_TOKEN` for unconnected readers. Match 200 rows and import 250 rows per job, with only user and import IDs in Redis. The credential row stays locked through OAuth rotation. Preview and import batches commit their progress with their changes. Review any stranded running imports if Redis is unavailable during continuation dispatch.

[Letterboxd matching and imports](../api/server/src/jobs/tmdb/letterboxd.rs) always run. Matching new films needs `TMDB_API_READ_ACCESS_TOKEN` or `TMDB_API_KEY`. Matching takes 25 films at most, checks the account's diary before the catalogue, and releases the database connection for TMDB. Imports commit at most 250 new logs per job. A generation check protects confirmations and a stored external ID prevents reimport, including after deletion.

The API downloads a claimed private upload into bounded memory. One file can be parsed at a time per replica. A transient failure releases the claim. A crash leaves a five-minute lease within the original 50-minute upload window. Successful saves and rejected files both schedule erasure before attempting immediate deletion. The delayed second deletion covers a late signed PUT.

Preview creation and confirmation save a dispatch record in the same transaction. A pump delivers the job to Redis and acknowledges only its own lease. Outstanding rows wait in `kamille_import_dispatch`.

[Hevy imports](../api/server/src/jobs/hevy/import/mod.rs) include the website key check and the manual sync queue. Configure `INTEGRATIONS_KMS_KEY` on the API before enabling it. The worker rechecks the account, running sync and credential before each page and save. Completed workout imports record previously failed IDs and reconcile ambiguous exports. The next day's full pass picks up older edits. Only complete template and folder reads can retire missing records. Review a synthetic import before testing with a connected account. Measurement sync can write to Hevy. It uses per-field changes since the last snapshot and gives the local record priority after manual weight tracking starts. Check that custom measurements and notes remain private.

[Hevy exports](../api/server/src/jobs/hevy.rs) require `INTEGRATIONS_KMS_KEY`. Each drain enqueues up to 20 individual workouts. The durable export row controls retries. A missing POST response triggers history lookup before another create. The isolated rehearsal covers custom exercises, uncertain replies, conflicting IDs, edits, revoked claims and deleted copies.

The API submits GitHub setup, Hardcover edits, pending Hevy exports and Todoist events to `kamille`. New GitHub setup requests replace the pending run and preserve one follow-up during an active sync. Hardcover edits extend the 15-second debounce. Page-open submissions check the latest provider retry window and coalesce by account. A lost Redis write leaves the database claim available for retry once the lease expires.

### Storage and administration

The [storage handler](../api/server/src/jobs/storage.rs) reserves the main and thumbnail keys before uploads. It promotes all three copies together, retries transient failures and queues superseded keys for erasure. A failed thumbnail upload leaves the old file in place for retry. Missing or unreadable sources release staged addresses for cleanup. The worker refuses a wrong bucket or a deletion that overlaps a live file.

Final failures are grouped by hour. Job names come from an allowlist and raw errors never enter the record. Set `PROBLEM_ALERTS_EMAIL=on` with `EMAIL_DELIVERY=live` and the [Cloudflare mail configuration](origins.md#email-and-privacy-contacts) to get an email when a job fails. Only verified admins are eligible. The claim enforces a ten-alert hourly limit. An uncertain send keeps its claim to avoid duplicates.

Rust renders web and mobile notifications directly. The writer resolves visible subjects for at most 100 notifications owned by one viewer. Omitted items advance the cursor. For unread omissions, Rust marks the selected IDs read and requests a badge update in one transaction. Mobile excludes Calendar notices.

The [Apple Health upload handler](../api/crates/health/src/inbound/app/phone.rs) validates each sample and passes a bounded batch to the restricted API writer. No sample goes through the operation queue. The endpoint limits each account to 60 uploads per minute per API instance. The response lists rejected items and trimmed fields without echoing private sample values.

## Rehearsal

Run both commands from the repository root with the [local prerequisites](../api/README.md#local-verification). Use synthetic data and no live provider credentials.

```sh
bash api/parity/ci.sh --local
bash scripts/queue-maintenance.sh
```

The queue script creates disposable PostgreSQL and Redis instances. It exercises a fresh install, transaction rollback, concurrent retries and rejection of changed migration history.
