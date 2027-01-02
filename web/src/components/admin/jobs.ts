/** A name for each background job, by its name in the API's registry. */
const JOBS: Record<string, string> = {
  "apple-health-erasure": "Apple Health clean-up",
  "check-in-alert": "Weekly check-in reminder",
  "check-in-notify": "Weekly check-in search",
  "expired-row-prune": "Expired data clean-up",
  "food-pictures": "Food picture search",
  "github-poll": "GitHub check",
  "github-sync": "GitHub sync",
  "goodreads-import": "Goodreads import",
  "goodreads-match": "Goodreads matching",
  "google-calendar-poll": "Google Calendar sync",
  "hardcover-catalog": "Book details update",
  "hardcover-covers": "Book cover copy",
  "hardcover-poll": "Hardcover sync",
  "hardcover-push": "Book changes to Hardcover",
  "hevy-export": "Workouts to Hevy",
  "hevy-poll": "Hevy sync",
  "idempotency-key-prune": "Request receipt clean-up",
  "letterboxd-import": "Letterboxd import",
  "letterboxd-match": "Letterboxd matching",
  "media-catalog-warm": "Film and book catalogue update",
  "notification-prune": "Old notification clean-up",
  "push-alert": "Phone notification",
  "push-badge": "App icon number",
  "spotify-cleanup": "Spotify clean-up",
  "spotify-poll": "Spotify sync",
  "storage-erasure": "Unused file clean-up",
  "strava-poll": "Strava sync",
  "summary-emails": "Summary emails",
  "sync-run-prune": "Old sync history clean-up",
  "tmdb-catalog-refresh": "Film and TV refresh",
  "todoist-poll": "Todoist sync",
  "todoist-push": "Task changes to Todoist",
  "weather-finalize": "Weather history",
  "whoop-poll": "Whoop sync",
};

const QUEUES: Record<string, string> = {
  kamille: "Syncs, emails and clean-up",
  "kamille-media": "Film and book catalogue",
  "kamille-pictures": "Food pictures",
  "kamille-push": "Phone notifications",
};

export function jobLabel(name: string): string {
  return Object.hasOwn(JOBS, name) ? JOBS[name]! : name;
}

export function queueLabel(name: string): string {
  return Object.hasOwn(QUEUES, name) ? QUEUES[name]! : name;
}
