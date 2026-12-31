# Books, films and TV in Kamille

Film and TV search needs a [TMDB key](integrations.md#films-and-tv-tmdb). Book search needs a connected [Hardcover account](integrations.md#hardcover) or the [shared token](integrations.md#shared-book-search). Without them, search finds only titles that are already stored, and a new installation has none. **Background enrichment starts off.** The existing shelf syncs, import jobs, search-hit caching and daily TMDB maintenance continue independently.

## What people see

The website checks access as before. A verified ISBN can answer a search locally. For text searches it takes at least three distinct matching title prefixes of three or more characters to skip the provider. An author, a single exact title or several same-name remakes alone cannot tell us how complete the local results are. Short queries use an indexed title prefix first. If Hardcover is down, Kamille also checks authors and individual words in the cache.

- **Search Hardcover** and **Search TMDB** widen a local result. The website sends `source=provider` to the same signed-in search endpoint. Empty and weak local results widen automatically. The existing rate limits and short-lived Hardcover result cache still apply.
- The response identifies `local`, `provider` or `fallback`. If the provider fails and there are usable matches, the page keeps them and offers a retry. A fresh local result starts no provider search or TMDB configuration request. An image load in the browser can still contact an image host.
- TMDB names count toward a local answer for 150 days, which is when the worker fetches the title again. Opening a title still refreshes details after a day for airing series or 30 days otherwise. Older results can help during an outage until the 180-day cutoff. Cleared rows stay hidden until TMDB returns the title again on a new search.
- App clients, imports and [AI assistants](assistants.md) keep their existing search order. The Goodreads and Letterboxd review screens explicitly request the provider. Letterboxd manual search includes both films and shows so a miniseries can be matched by hand. The same provider keys, title IDs and book rows are used throughout. Searching or warming the catalogue never adds a title to a person's library.

## Movie credits and filmographies

Open a film on the web and select a director or actor to see their other movies, newest first. **Full cast** includes character names. A film appears once even when the same person acted in it and directed it. Shelf labels come from the signed-in viewer’s entries. Choosing a saved film opens its details. For another film, the log form opens with the title selected. Browsing never saves a watch or changes a shelf.


- A movie detail already includes [TMDB credits](https://developer.themoviedb.org/reference/movie-credits). It now stores all identified actors and directors in the same transaction. The optional catalogue worker alternates between incomplete titles and older films missing cast IDs. Both share the existing TMDB budget with discovery. It does not request every cast member’s filmography.
- Opening the credits panel reads local data. On older films, choosing **Cast & directors** can request one movie detail to fill in missing IDs. Selecting a verified person can request [their movie credits](https://developer.themoviedb.org/reference/person-movie-credits) once. These are interactive requests subject to the existing search limits, separate from the daily background setting.
- A successful filmography, including an empty one, is reused across viewers and movies for 30 days. A per-person reservation prevents duplicate requests across workers. New movie summaries become searchable without a detail request for every result. They enter the background queue behind unattempted searches and first qualify after one day. Opening a film can still fetch its details immediately. The response omits the current title, TV credits, videos, adult results and other crew jobs. Poster images use the usual TMDB image URLs.
- If TMDB is unavailable or throttles a request, the viewer can still browse known titles and retry later. Cleared titles and credits at least 180 days old are excluded. Daily maintenance removes names and links at 180 days. Refreshing a list of movies does not renew a name. If cleanup or a provider withdrawal removes a movie from a cached career, the next visit can refresh the affected filmography.

## Where the identifiers come from

Use only exports covered by the operator's permissions. The importer consumes local files so it can run independently of the web server and queue. It does not download exports, scrape websites, walk sequential provider IDs or read anyone's account export.

| Source flag             | Authorized input                                                                                                   | What happens                                                                                                                                                                                                                                                                                                                                                                                                              |
| ----------------------- | ------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `open-library-editions` | [Open Library monthly editions dump](https://openlibrary.org/developers/dumps), tab-separated, plain or gzip       | Use one checked ISBN-13 or ISBN-10 per edition. Rank editions by the optional work rating count, with a cover as a tiebreaker. A [Hardcover edition lookup](https://github.com/hardcoverapp/hardcover-docs/blob/main/src/content/docs/api/GraphQL/Schemas/Editions.mdx#get-edition-details-by-isbn) must confirm the parent book. An alternate edition's ISBN can then find the same book. Ambiguous results are skipped. |
| `tmdb-movies`           | `movie_ids_MM_DD_YYYY.json.gz` from the [daily ID exports](https://developer.themoviedb.org/docs/daily-id-exports) | Rank movie IDs by the export's popularity. Exclude adult and video entries.                                                                                                                                                                                                                                                                                                                                               |
| `tmdb-tv`               | `tv_series_ids_MM_DD_YYYY.json.gz` from the same exports                                                           | Keep series IDs separate from movie IDs. Verify each new title with the corresponding detail endpoint before publishing it.                                                                                                                                                                                                                                                                                               |

An export is a source of candidates. Only resolved titles appear in search. The importer discards titles, descriptions and unrelated fields in the dump. It stores no personal reading logs, ratings, lists or reviews. No cover is taken from the Open Library cover API.

Confirm the [TMDB terms, commercial licence where applicable and attribution](https://developer.themoviedb.org/docs/faq) for the deployment. Kamille stores TMDB poster, backdrop and season paths and uses the [TMDB image service](https://developer.themoviedb.org/docs/image-basics) to display them. Check the [Hardcover public-data and image guidance](https://github.com/hardcoverapp/hardcover-docs/blob/main/src/content/docs/api/Getting-Started.mdx#commercial-api-use) and the site's takedown process before enabling cover copies. The presence of API credits does not by itself grant redistribution rights.

## Enable and stop the worker

The worker runs inside the API. Set only the desired limits in `.env.integrations` and run `docker compose up -d --force-recreate api`. Each accepts whole numbers 1–720. Zero, unset or invalid values disable that stream. All disabled means no media worker queue is opened. The shared catalogue can still answer web searches.

| Setting                         | Example starting cap per UTC day | Unit and prerequisites                                                                                                                                                                                                                                                                   |
| ------------------------------- | -------------------------------: | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `MEDIA_CATALOG_HARDCOVER_DAILY` |                              480 | One GraphQL query for up to ten IDs or ISBNs. Needs Kamille's `HARDCOVER_CATALOG_TOKEN` with `read:catalog`. Personal access granted by a connected reader is never used for this job.                                                                                                   |
| `MEDIA_CATALOG_TMDB_DAILY`      |                              480 | One film or show detail call with credits and external IDs. Needs `TMDB_API_READ_ACCESS_TOKEN`; `TMDB_API_KEY` is not enough. A show saves season summaries without fetching individual episodes.                                                                                                                      |
| `MEDIA_CATALOG_COVERS_DAILY`    |                                0 | One image-copy attempt from `https://assets.hardcover.app`. Requires configured file storage. Enable separately, for example at 12 per day. Copies use the existing size and type checks, pinned fetch and public file registry. Redirects are refused. Variants can add storage writes. |

These are suggested ceilings. The defaults are zero. At 480 per stream each can run at most once every three minutes. That permits up to 4,800 book lookups and 480 film or TV lookups combined per day. Updates, empty matches, provider issues, missing work and queue delays can lower the yield. Check actual traffic, quotas, storage and licensing before enabling.

BullMQ uses `kamille-media`, separate from the shared worker slot. It wakes every minute at second 23 and can reserve at most one request per enabled stream. A PostgreSQL reservation spreads the allowance across the day and survives restarts and overlapping workers. There is no catch-up burst. Failed attempts still consume their slot. A provider refusal pauses its own stream, including longer `Retry-After` delays up to 30 days.

### Stored films and shows are fetched again, not deleted

TMDB's terms allow nothing from them to be kept longer than six months without reading it again. Kamille keeps to 180 days. A title used to be deleted at 150 days unless it was on a shelf. Now the worker fetches it again from day 150, with one detail request that also renews a show's season summaries and a film's credits.

- **Order when more are due than the allowance covers.** Titles on a shelf or in an import first, then the ones a current export ranks highest, then the oldest. A title whose attempt failed waits a day.
- **Share of the allowance.** While titles are due, seven TMDB turns in eight renew them. The eighth goes to new candidates and missing details, on their own slower rotation, and renews as well when they have nothing to do. With nothing due, every turn goes to new work as before.
- **What is still removed.** A title on no shelf and in no import that was not fetched again within 180 days is deleted by the daily maintenance job. That happens when the worker is off, TMDB is unreachable for a month, or more titles are stored than the allowance can renew. At 480 a day the worker can keep about 63,000 titles (420 renewals a day for 150 days), at 720 about 94,000.
- **Titles on a shelf do not depend on the worker.** The daily maintenance job refreshes them as before, whatever the limits are set to. One it cannot refresh past 180 days loses its TMDB details but keeps its name and TMDB id, and the job keeps trying.
- **Episode lists.** The detail request does not bring episodes. For a show on no shelf, an episode list older than 180 days is dropped and read again when someone opens the show. A show on a shelf keeps its lists, which the daily job refreshes.
- **Candidates** from an export still expire after 150 days. Their rank is what orders renewals, so load a newer export every few months.

Existing partial records alternate with bulk candidates when both have work. Screen discovery rotates between movies and TV. Books already on a shelf are eligible for a refresh after 30 days. Known TMDB IDs are retired before making the next request.

A failed candidate moves behind new work. One in four discovery windows gives retries priority. Failed ISBN batches are retried one at a time to isolate bad records. Priority `-1` or `-2` records the number of failed attempts. A third failure marks the candidate processed at `-3` until a new eligible snapshot. Credential refusals and throttling pause the stream without demoting IDs.

### How Hardcover adapts

Kamille reads the [daily quota headers](https://github.com/hardcoverapp/hardcover-docs/blob/main/src/content/docs/api/Getting-Started.mdx#rate-limit-headers) on responses to its shared token. It prefers the daily entries in `RateLimit-Policy` and `RateLimit` and also understands the legacy daily pair. It makes no balance probes. A connected reader's credentials and quota are never used for enrichment.

- The worker sets aside 20% of the reported daily limit, rounding up. It spreads the spare requests over the time left until midnight UTC and always respects the configured cap. For example, with a 5,000 limit and 1,000 requests left, enrichment waits until the next UTC day. When just one request is spare it waits halfway to midnight.
- Shared searches and imports report low balances and throttling to the worker asynchronously. A delayed response cannot replenish today's estimate or shorten a cooldown. Individual web requests can already be in flight when a batch starts, so this is a conservative estimate. The existing process limiter also holds back a fifth of its own allowance and two burst tokens.
- With no reading yet, the first eligible batch supplies the sample. Missing or unusable headers slow the next attempt to at most one per 30 minutes. A stricter limit, previously observed reserve or longer provider cooldown still wins.
- [TMDB](https://developer.themoviedb.org/docs/rate-limiting) uses one fixed ceiling across films and shows and observes provider throttling independently. There is no assumed daily provider balance. Raising either stream to 720 permits at most one attempt every two minutes.

To stop requests, set the corresponding limits to `0` and recreate the API. An in-flight request may finish. Existing catalogue results, checkpoints and provider fallback remain available.

## Check progress

The following read-only queries show reserved slots and inventory. Reservations are an upper bound on attempted calls, not billing records. The second query scans the inventory and is intended for occasional checks.

```sql
SELECT stream, day, spent, status, next_at, quota_day, quota_spare
FROM media_catalog_progress ORDER BY stream;

SELECT kind, count(*) AS candidates,
       count(*) FILTER (WHERE processed_at IS NULL) AS waiting,
       count(*) FILTER (WHERE processed_at IS NULL AND priority < 0) AS deferred,
       count(*) FILTER (WHERE priority = -3) AS exhausted,
       count(book_id) AS confirmed_book_links
FROM media_catalog_seeds GROUP BY kind ORDER BY kind;
```

A shared search can record pressure before the first batch. `quota_spare` is the estimated number of requests above the reserve for `quota_day`, after deducting local reservations. Ignore previous days. Null means no reading. A stream with neither a reservation nor a pressure signal has no progress row. Check worker settings, credentials, Redis, the presence of candidates and the job's return value. `disabled`, `idle` and `waiting` are expected when there is no work to do. Repeated `paused` results warrant checking the provider and credentials before raising any limit. The catalogue job logs the stream and error category without queries, response bodies or tokens.
