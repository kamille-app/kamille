/**
 * Which requests keep the daily streak going. Used by the server, which
 * remembers the day, and by the page, which then looks again.
 *
 * Every change counts, unless it is listed here. So something new that a
 * person can do in Kamille counts without anyone having to think of it.
 */
const READS = new Set(["GET", "HEAD", "OPTIONS"]);

/**
 * What does not count, after `/api/` or `/api/v1/`: signing in, settings and
 * connections, what an app or a service sends by itself, reports about
 * people, and the steps before a change (an upload, a lookup, a draft).
 */
export const NOT_ACTIONS: readonly RegExp[] = [
  // The account, its settings and its connections.
  /^(account|admin|auth|internal|me|muse|oauth|profile|settings)\//,
  /^me$/,
  /^(ai-apps|connections|connector-tokens|integrations|push)\//,
  /^apple-health$/,
  /^fitness\/(connections\/.+|preferences)$/,
  /^music\/feed-sharing$/,
  /^(recipes|travel|watching)\/sharing$/,
  /^tasks\/view-options$/,
  // Reading notifications.
  /^notifications\//,
  // Blocking and reporting people.
  /^(blocked-people\/.+|reports|social\/(blocks|reports))$/,
  // Syncing, and sending something again.
  /^(books|music)\/sync$/,
  /^fitness\/workouts\/[^/]+\/(hevy|refresh|retry-hevy-export)$/,
  // Before a change is made. What follows it counts.
  /^(files|uploads)\//,
  /^nutrition\/(food-pictures\/own-upload|photo-uploads|photos\/uploads)$/,
  /^recipes\/(import|match|[^/]+\/photo-upload)$/,
  /^(books|reading|watching)\/imports(?!\/[^/]+\/confirm$)/,
];

export function keepsStreak(method: string, pathname: string): boolean {
  if (READS.has(method.toUpperCase())) {
    return false;
  }
  const [, path] = /^\/api\/(?:v1\/)?(.+?)\/*$/.exec(pathname) ?? [];
  return path !== undefined && !NOT_ACTIONS.some((other) => other.test(path));
}

/** The AI connector's tools that change something, but only prepare. */
export const PREPARING_TOOLS: ReadonlySet<string> = new Set([
  "request_food_photo_upload",
]);
