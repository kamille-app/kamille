# Rust jobs

The writable public API runs the Tokio workers and scheduler.

## Standalone deployment

1. Follow [migrations and database access](../api/README.md#migrations-and-database-access) before starting the API.
2. Configure the [public listener](../api/README.md#running-the-listener) with its writer enabled, `BETTER_AUTH_SECRET`, `REDIS_URL`, `KAMILLE_JOBS_DATABASE_URL` and `KAMILLE_PUSH_DATABASE_URL`. Preserve `INTEGRATIONS_KMS_KEY` (32 bytes encoded in standard base64) across releases for existing credentials.
3. Set the following [startup flags](../api/server/src/jobs/mod.rs) together. Set `KAMILLE_RUST_PUSH=1` with the restricted push login and APNs keys, or explicitly set it to `0` only if APNs is unconfigured and the push queue is idle. **Both settings require the push login.** With delivery disabled Rust still [acknowledges badge claims](../api/server/src/jobs/effects.rs) without sending them. Choose `EMAIL_DELIVERY` explicitly. Use `off` for isolated tests.

   ```sh
   KAMILLE_STANDALONE=1
   KAMILLE_RUST_JOBS=1
   KAMILLE_RUST_PICTURES=0
   KAMILLE_RUST_BOOK_IMPORTS=1
   KAMILLE_RUST_LETTERBOXD=1
   KAMILLE_RUST_TODOIST=1
   KAMILLE_RUST_HARDCOVER=1
   KAMILLE_RUST_HEVY_EXPORT=1
   KAMILLE_RUST_GITHUB_SYNC=1
   ```

   Current versions do not need `KAMILLE_API_MODE`, but setting it to `public` is harmless and required for older images.

4. Configure private storage with `S3_ENDPOINT`, `S3_REGION`, `S3_BUCKET`, `S3_ACCESS_KEY_ID`, `S3_SECRET_ACCESS_KEY` and the optional `S3_PUBLIC_BASE_URL`. Review provider keys, callback URLs, webhook verification, catalogue budgets and `SUMMARY_EMAIL_CRON_SECRET` for the integrations in use. Keep credentials on the API.
5. Drain active requests and outstanding claims before changing consumers. Preserve delayed retries, job IDs and scheduling records.
6. Check `GET /readyz`, schedule registration, queue ages, failures and actual completions.

## Queue layout

The [registry](../api/server/src/jobs/registry.json) lists 34 jobs, including up to 21 UTC schedules and 13 event jobs. The [scheduler](../api/server/src/jobs/schedules.rs) checks existing schedule definitions and gives `kamille` global concurrency one. Standalone startup rejects pending work or schedulers on `kamille-maintenance` or on a disabled push queue. Investigate with the previous owner before restarting. Do not transfer schedules to a split queue.

| Queue              | Scheduled jobs                                                                 | Enqueued jobs                                                                                                                                                                                             |
| ------------------ | ------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `kamille`          | 19 schedules below                                                             | `hevy-export`, `todoist-push`, `github-sync`, `hardcover-covers`, `hardcover-push`, `hardcover-catalog`, `goodreads-match`, `goodreads-import`, `letterboxd-match`, `letterboxd-import`, `check-in-alert` |
| `kamille-push`     | None                                                                           | `push-alert`, `push-badge`                                                                                                                                                                                |
| `kamille-pictures` | `food-pictures` at seconds 10 and 40 each minute when enabled                  | None                                                                                                                                                                                                      |
| `kamille-media`    | `media-catalog-warm` at second 23 each minute when any daily limit is positive | None                                                                                                                                                                                                      |

- Provider polls run at these minutes of each hour. `spotify-poll` 00/30, `hevy-poll` 10/40, `strava-poll` 05, `todoist-poll` 02/17/32/47, `hardcover-poll` 07/22/37/52, `whoop-poll` 20/50, `google-calendar-poll` 03/18/33/48 and `github-poll` 27. Several also finish disconnects or erasures.
- `summary-emails`, `check-in-notify` and `weather-finalize` run hourly at minutes 00, 13 and 26 respectively. Preserve the 07:00 local eligibility window for summaries and check-ins, including daylight saving changes. The summary scheduler ID is `summary-emails-dispatch`.
- `storage-erasure` runs every ten minutes starting at minute 04 and also finishes file moves. `apple-health-erasure` runs every minute.
- Daily jobs are `spotify-cleanup` 03:17, `notification-prune` 04:23, `sync-run-prune` 04:29, `idempotency-key-prune` 04:35, `tmdb-catalog-refresh` 04:41 and `expired-row-prune` 04:47. Keep the secondary actions in the registry, including upload cleanup, OAuth client pruning, task sync log retention, import sweeps and Redis history cleanup.

## Delivery and recovery

- Polls and most maintenance jobs get one attempt per tick. Summaries and Spotify cleanup get three with exponential delays starting at 30 seconds. [APNs](../api/server/src/jobs/push.rs) allows six attempts with provider-directed delays or a 30-second fallback. Preserve attempt counts and producer-specific delays.
- Todoist distinguishes edits, webhooks, retries and page opens. Preserve one follow-up during active work. GitHub and Hardcover also coalesce pending work. Badge updates use per-device delays.
- Recheck eligibility, account deletion, running syncs, import generations, quotas and delivery windows before sending. A lease alone cannot prevent duplicate external requests after a lost response. Use provider idempotency keys where available and reconcile uncertain sends before resubmitting.

## Providers and maintenance

The [maintenance consumer](../api/server/src/jobs/mod.rs) runs the nineteen scheduled jobs in [maintenance.json](../api/server/src/jobs/maintenance.json). These cover Spotify expiry, sync runs and unused OAuth clients, expired rows and Redis history, idempotency and task logs, notifications and abandoned uploads, Apple Health erasure, storage cleanup, weekly nutrition reminders, Google Calendar sync, hourly GitHub polling, summary emails, Hardcover, Hevy, Strava, Todoist and WHOOP sync, daily TMDB maintenance and weather finalization. Run the complete consumer on `kamille`. A partial consumer could claim work it cannot handle.

### Connections and sync

[Todoist sync](../api/server/src/jobs/todoist/mod.rs) handles scheduled and manual imports, edits, page opens and webhook delivery. Drain pending Todoist pushes before transferring ownership. The worker imports linked tasks and lists, notes, filters and views. It refreshes productivity during scheduled syncs. A committed journal keeps outbound command and temporary IDs stable across retries. If an unresolved batch is more than thirteen days old, reconcile it with the provider before any replay. A [token refresh](../api/server/src/todoist_refresh.rs) holds no database connection while it waits for Todoist. Requests and jobs of one process take turns per account, and API processes claim each refresh in the database. The loopback rehearsal covers an ambiguous write and recovery. Live account testing including recurring tasks and shared lists remains necessary.

[Hardcover and Todoist connections](../api/server/src/jobs/library_connection.rs) use the existing production callback URLs with `HARDCOVER_CLIENT_ID`, `HARDCOVER_CLIENT_SECRET`, `TODOIST_CLIENT_ID`, `TODOIST_CLIENT_SECRET` and `INTEGRATIONS_KMS_KEY`. Linking queues a manual sync for the corresponding consumer. Disconnect deletes local credentials and cancels active syncs before best-effort revocation with the last access token. Provider-side revocation is unconfirmed if the token has expired or the provider is unavailable.

[Spotify](../api/server/src/jobs/spotify/mod.rs) handles linking, half-hourly polls and manual sync. Preserve `SPOTIFY_CLIENT_ID`, `SPOTIFY_CLIENT_SECRET`, `INTEGRATIONS_KMS_KEY`, `SPOTIFY_INSIGHTS` and `SPOTIFY_RETENTION_DAYS` unchanged. The callback targets the production domain. Private playlist reads stage pages separately from live tracks. Feed writes require a matching, current opt-in and playlist owner. Rehearse an account switch, token rotation, rate limits, refused playlists, Liked Songs and sharing with a controlled account.

[Strava](../api/server/src/jobs/strava/mod.rs) uses `STRAVA_CLIENT_ID`, `STRAVA_CLIENT_SECRET`, `INTEGRATIONS_KMS_KEY` and private object storage. Rust handles scheduled and manual sync, individual workout refreshes, link and disconnect. The offline rehearsal covers refresh-token rotation, history checkpoints, repeated pages, private photos, comments, kudos and switching athletes. A local disconnect removes imported data and queues unreferenced photos for deletion. Remote deauthorization is best effort.

[Hevy](../api/server/src/jobs/hevy/import/mod.rs) handles connection checks, manual and scheduled sync. It needs `INTEGRATIONS_KMS_KEY` even when workout export is disabled. The offline rehearsal exercises pagination, incomplete reads, progress conflicts and recovery after a lost response.

[WHOOP](../api/server/src/jobs/whoop/mod.rs) uses `WHOOP_CLIENT_ID`, `WHOOP_CLIENT_SECRET` and `INTEGRATIONS_KMS_KEY` for account changes, manual and scheduled syncs. A WHOOP day is the day the person woke up. `kamille_worker_whoop` works out that date from the merged row on every save and ignores the one it is sent. A disconnected account loses its imported days and measurements immediately. The erasure mark lets a later poll finish interrupted credential cleanup. Test with a local provider and restricted login using `scripts/queue-maintenance.sh`.

[Google Calendar polling](../api/server/src/jobs/calendar/mod.rs) uses the existing `INTEGRATIONS_KMS_KEY` and the `GOOGLE_CALENDAR_CLIENT_ID` and `GOOGLE_CALENDAR_CLIENT_SECRET` pair, falling back to the existing `GOOGLE_CLIENT_ID` and `GOOGLE_CLIENT_SECRET` pair. Without an OAuth client it returns zero counts. A feature grant and active account are required. A refresh rotates tokens under the current grant, and each calendar is reconciled only after all pages have been read. The worker checks for selection changes again before closing the run. The scheduled poll is read-only at Google. Manual requests and calendar selection changes use this same sync code. Rust also processes Calendar OAuth callbacks and disconnections. A disconnection or account deletion removes the stored grant first and then asks Google once to end its access. A failure is only logged. It accepts only single-use packets tied to that user, provider and operation. Changing the primary Google account removes the previous calendar sources and events. This does not enable Google sign-in. The local rehearsal uses an isolated database and loopback provider for two passes including a rejected token, rotation, multiple pages and a quiet second pass.

### Notifications, summaries and APNs

The [social notification pump](../api/server/src/jobs/social.rs) processes queued friend actions, blocks, likes, comments and abuse reports when `KAMILLE_RUST_JOBS=1`. Use UTC for worker timestamps. The app dashboard and training week still use the viewer's time zone. The worker applies blocks, stale reaction checks, inbox preferences, push budgets and email limits in PostgreSQL before committing a notification. It then queues device alerts and sends the email with the API mail transport. External delivery is best effort. A crash after committing can lose a push or email, and an ambiguous send is never automatically retried. The inbox remains available if enabled. Reports stay in Problems without sending a report email.

[Weekly check-ins](../api/server/src/jobs/check_ins.rs) run after 07:00 local time for recent loggers. The worker reuses the API plan calculation and claims the week while enqueuing two delayed `check-in-alert` jobs on `kamille`. The consumer rechecks the week, ownership, preferences and verification. It persists a marker before sending mail and retries only definite refusals. Partial sweep failures are grouped under the job name in Problems. The previous per-account escalation thresholds have not been ported.

[Summary emails](../api/server/src/jobs/summaries/mod.rs) support hourly checks and on-demand sends. The three schedules have independent local dates. An empty window advances only the scheduled cursor. Scheduled mail waits until 10:00 local time for a connected WHOOP account without a morning score. Before sending, recheck the address, verification and scheduled opt-in. A lost provider response keeps the claim. Only a definite refusal releases it. Permanent bounces stop sends for that address. Manual sends use the existing cooldown and hourly limit and leave the scheduled cursor alone. The [Rust renderer](../api/server/src/jobs/summaries/render.rs) builds HTML and plain text from the same owner-scoped data. Check daily, weekly and monthly versions, including links and missing data, with an allowlisted inbox before live delivery.

Configure `EMAIL_DELIVERY` explicitly on the API before enabling maintenance. For production delivery, [configure the sender, origin and Cloudflare credentials](origins.md#email-and-privacy-contacts) and explicitly select `live`. Use `allowlist` with `EMAIL_ALLOWLIST` for test recipients or `off` to disable these reminders by email. Configure APNs on the API for push reminders. Drain delayed weekly alerts and book cover retries before changing owners.

Upload cleanup records the original and variants in the durable storage erasure table. The storage handler deletes the objects after the 15-minute grace period. This replaces the immediate best-effort delete for expired meal images. Jobs only return counts and status to Redis.

The [exercise linker](../api/server/src/jobs/exercise_link.rs) consumes the database-backed fitness `link` action when `KAMILLE_RUST_JOBS=1`. It defers while Hevy template sync is incomplete, matches exact template IDs, names and reviewed aliases, and creates private exercises for unmatched titles. Each batch rechecks the owner, parent, current title and unlinked state. This runs on exercise reads. Hevy sync and Strava refresh have separate Rust handlers.

The [push consumer](../api/server/src/jobs/push.rs) handles both alerts and badge jobs on the existing `kamille-push` queue. At send time it checks registration, session, recipient preferences and visibility. The API signs APNs requests in memory. Tokens and notification text stay out of Redis results.

Apply [jobs.sql](../api/grants/jobs.sql) with a separate `push_role` alongside `jobs_role`. Configure `KAMILLE_PUSH_DATABASE_URL`, `REDIS_URL`, `APNS_TEAM_ID`, `APNS_BUNDLE_ID`, `APNS_KEY_ID` and `APNS_KEY` on the writable API. Supply both `APNS_SANDBOX_KEY_ID` and `APNS_SANDBOX_KEY` if using a separate sandbox key. Drain active sends before switching owners. Verify delivery on a test device.

### Pictures and catalogue maintenance

Standalone mode requires an explicit `KAMILLE_RUST_PICTURES=0` or `1`.
Compose defaults to `0`. The API skips the food picture schedule and worker,
does no automatic Open Food Facts lookups, and stops reporting pending picture
work to the diary. Product picture search and selection return 503. Existing
pictures, personal photo uploads, food searches and barcode scans remain
available. This switch leaves other schedules and worker health checks intact.

Set `KAMILLE_RUST_PICTURES=1` to allow automatic matching. This can send
logged food names and barcodes to Open Food Facts, including earlier entries
when the worker catches up. Apply the same setting to all replicas. Stop
previous consumers before disabling. BullMQ advances this schedule only when
a worker takes the current occurrence, so a previously scheduled tick stays
dormant until re-enabled. No queue cleanup is required.

The [food picture worker](../api/server/src/public/nutrition_routes/providers/pictures/worker.rs) runs on the existing `kamille-pictures` queue. Its global concurrency is one. The database shares provider cooldowns across replicas. Each tick keys up to 300 logs, looks up one food and attempts one copy. Timeout and repeated provider refusals count toward durable per-food backoff. New catalogue files and their planned thumbnail keys are registered for cleanup before upload. A changed selection or expired reservation prevents promotion.

Hardcover cover scans and retries go to `kamille`. The [cover consumer](../api/server/src/jobs/covers.rs) reads up to four live library entries, copies the original JPEG, PNG or WebP from a pinned HTTPS connection and attempts both thumbnails. It sets aside missing images until pagination finishes and caps retries at five total attempts. It reserves a new object key on each upload attempt and schedules cleanup of abandoned copies. The source URL must still match at promotion. Drain waiting and delayed cover jobs before switching owners in either direction.

The [Hardcover catalog consumer](../api/server/src/jobs/book_cache.rs) runs alongside shared catalogue enrichment. Drain pending catalog batches before changing owners. A batch accepts up to 100 records, preserves the cover file and handles invalid rows independently. Full records replace older details. Search results only fill missing fields.

Configure `MEDIA_CATALOG_TMDB_DAILY`, `MEDIA_CATALOG_HARDCOVER_DAILY` and `MEDIA_CATALOG_COVERS_DAILY` for `kamille-media`, together with the optional `HARDCOVER_CATALOG_TOKEN` and `TMDB_API_READ_ACCESS_TOKEN`. A missing or invalid limit disables its stream. The once-per-minute job runs one turn per enabled stream. These turns share PostgreSQL quota state across restarts. A crash spends the reserved turn. Hardcover preserves a 20% reserve and allows one batch every 30 minutes when quota headers are missing. Catalog covers use system-owned keys, reject redirects and pause for six hours after an unknown download or upload failure. The TMDB stream prioritizes renewal, preserves newer interactive reads and only accepts explicit non-adult titles for discovery.

When maintenance is enabled, opening the watchlist can request image configuration and show refreshes through the API. The Rust worker handles one title per lease and checks the requesting account still tracks it. Missing seasons and the latest numbered season are eligible. Airing shows use a one-day refresh threshold and other titles use thirty days. The daily sweep remains independent of these requests.

The [daily TMDB job](../api/server/src/jobs/tmdb/daily.rs) runs on `kamille` independently of discovery limits. It sweeps abandoned Letterboxd, StoryGraph and Goodreads imports, records inbox notifications and schedules eligible device alerts. The refresh selects up to 100 titles and up to 20 seasons per title. To avoid starving other maintenance, it stops starting new requests after three minutes or a rate or authorization refusal. The next sweep can pick up outstanding rows. A missing token permits local retention cleanup only. A malformed season response cannot replace the episode list with an empty one.

With APNs enabled the push worker moves badge delivery from the database to Redis. A one-minute lease protects the badge claim and only the claimed generation is acknowledged. If another device read arrives, the new generation stays queued.

### Provider retries and imports

The [GitHub poll](../api/server/src/jobs/github.rs) needs `GITHUB_APP_CLIENT_ID`, `GITHUB_APP_CLIENT_SECRET`, `GITHUB_APP_SLUG` and `INTEGRATIONS_KMS_KEY`. Rust also exchanges single-use GitHub grants, checks the authenticated viewer and prompts for installation when needed. It stores encrypted credentials and the first sync request atomically. A change of GitHub identity clears the old activity and cursor while preserving the sharing choice. The hourly poll skips busy accounts and submits both historical and incremental reads as `github-sync` jobs. The queued count includes accounts already waiting. A pending delay takes priority over the hourly tick. For a disconnect interrupted more than five minutes ago, it locks the revoked account, attempts remote revocation with a four-second timeout, then deletes local credentials, counts and feed interactions. Reconnection that already completed prevents this cleanup.

[GitHub synchronization](../api/server/src/jobs/github/sync.rs) accepts manual requests from PostgreSQL and runs scheduled, setup and continuation jobs on `kamille`. Never remove a delayed rate-limit retry to force a transfer.

Rust uses the existing GitHub cursor. A page and its resume position commit together under the current credential identity. The limits are 12 provider requests for a manual sync and 40 for a background job. The next job continues after two seconds or waits for the provider reset. Repository discovery saves the installation and page across budget interruptions. Only the latest 20 pull request titles are retained at run completion. The offline rehearsal forces a rejected access token, token rotation, a rate-limited private history page and a listing that spans multiple runs.

[Hardcover library sync](../api/server/src/jobs/hardcover/library/mod.rs) uses the connected account for every personal query. The worker handles manual and scheduled sync, including outbound writes after a pull and debounced edits. Drain pending Hardcover edits and retries before switching either way. The sync checks local revisions before writes and again before saving provider responses. It skips changed provider snapshots until the next pull. Confirm a private book, a reading session, an edit and a delete against a test account before allowing live writes.

[Goodreads and StoryGraph](../api/server/src/jobs/hardcover/imports.rs) use `KAMILLE_RUST_BOOK_IMPORTS=1` with `KAMILLE_RUST_JOBS=1`. Drain both import job types before changing ownership. Configure `HARDCOVER_CLIENT_ID`, `HARDCOVER_CLIENT_SECRET` and `INTEGRATIONS_KMS_KEY` for connected users and `HARDCOVER_CATALOG_TOKEN` for unconnected readers. Match 200 rows and import 250 rows per job, with only user and import IDs in Redis. The credential row stays locked through OAuth rotation. Preview and import batches commit their progress with their changes. Review any stranded running imports if Redis is unavailable during continuation dispatch.

[Letterboxd matching and imports](../api/server/src/jobs/tmdb/letterboxd.rs) use `KAMILLE_RUST_LETTERBOXD=1` alongside `KAMILLE_RUST_JOBS=1`. Configure `TMDB_API_READ_ACCESS_TOKEN`, pause producers and drain both Letterboxd job names before changing owners. Matching takes 25 films at most, checks the account's diary before the catalogue, and releases the database connection for TMDB. Imports commit at most 250 new logs per job. A generation check protects confirmations and a stored external ID prevents reimport, including after deletion.

The API downloads a claimed private upload into bounded memory. One file can be parsed at a time per replica. A transient failure releases the claim. A crash leaves a five-minute lease within the original 50-minute upload window. Successful saves and rejected files both schedule erasure before attempting immediate deletion. The delayed second deletion covers a late signed PUT.

Preview creation and confirmation save a dispatch record in the same transaction. A pump delivers the job to Redis and acknowledges only its own lease. Keep this pump running while draining imports and check for outstanding rows in `kamille_import_dispatch` before stopping the consumer.

[Hevy imports](../api/server/src/jobs/hevy/import/mod.rs) use `KAMILLE_RUST_JOBS=1` for the website key check and the manual sync queue. Configure `INTEGRATIONS_KMS_KEY` on the API before enabling it. The worker rechecks the account, running sync and credential before each page and save. Completed workout imports record previously failed IDs and reconcile ambiguous exports. The next day's full pass picks up older edits. Only complete template and folder reads can retire missing records. Review a synthetic import before testing with a connected account. Measurement sync can write to Hevy. It uses per-field changes since the last snapshot and gives the local record priority after manual weight tracking starts. Check that custom measurements and notes remain private.

[Hevy exports](../api/server/src/jobs/hevy.rs) require `INTEGRATIONS_KMS_KEY`. Stop producers and drain active, delayed and waiting exports before changing ownership. Each drain enqueues up to 20 individual workouts. The durable export row controls retries. A missing POST response triggers history lookup before another create. The isolated rehearsal covers custom exercises, uncertain replies, conflicting IDs, edits, revoked claims and deleted copies.

The API submits GitHub setup, Hardcover edits, pending Hevy exports and Todoist events to `kamille`. New GitHub setup requests replace the pending run and preserve one follow-up during an active sync. Hardcover edits extend the 15-second debounce. Page-open submissions check the latest provider retry window and coalesce by account. A lost Redis write leaves the database claim available for retry once the lease expires.

### Storage and administration

The [storage handler](../api/server/src/jobs/storage.rs) reserves the main and thumbnail keys before uploads. It promotes all three copies together, retries transient failures and queues superseded keys for erasure. A failed thumbnail upload leaves the old file in place for retry. Missing or unreadable sources release staged addresses for cleanup. The worker refuses a wrong bucket or a deletion that overlaps a live file.

Final failures are grouped by hour. Job names come from an allowlist and raw errors never enter the record. Set `PROBLEM_ALERTS_EMAIL=on` with `EMAIL_DELIVERY=live` and the existing Cloudflare mail configuration for production worker alerts. Only verified admins are eligible. The claim enforces a ten-alert hourly limit. An uncertain send keeps its claim to avoid duplicates.

Rust renders web and mobile notifications directly. The writer resolves visible subjects for at most 100 notifications owned by one viewer. Omitted items advance the cursor. For unread omissions, Rust marks the selected IDs read and requests a badge update in one transaction. Mobile excludes Calendar notices.

The [Apple Health upload handler](../api/server/src/public/app_connections/health.rs) validates each sample and passes a bounded batch to the restricted API writer. No sample goes through the operation queue. Existing stream keys and per-account storage accounting are preserved. The endpoint limits each account to 60 uploads per minute per API instance. The response lists rejected items and trimmed fields without echoing private sample values.

## Rehearsal

Run both commands from the repository root with the [local prerequisites](../api/README.md#local-verification). Use synthetic data and no live provider credentials.

```sh
bash api/parity/ci.sh --local
bash scripts/queue-maintenance.sh
```

The queue script creates disposable PostgreSQL and Redis instances. It exercises a fresh install, transaction rollback, concurrent retries and rejection of changed migration history.
