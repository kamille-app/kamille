const TIME_ZONE_NAME = /^[A-Za-z0-9_+\-/]+$/;

const GRANULARITY_UNITS = {
  day: "day",
  week: "week",
  month: "month",
} as const;

type BucketGranularity = keyof typeof GRANULARITY_UNITS;

/**
 * activities.start_time is timestamp without time zone. Stored values are the
 * UTC clock time of the workout, so read them as UTC and shift into the
 * viewer's zone before truncating. 8:15 PM in New York is the next UTC day.
 */
export function activityBucketSql(
  columnName: string,
  granularity: BucketGranularity,
  timeZone: string
): string {
  const unit = GRANULARITY_UNITS[granularity];
  const zone = resolveAnalyticsTimeZone({ requested: timeZone });
  return `DATE_TRUNC('${unit}', ("${columnName}" AT TIME ZONE 'UTC') AT TIME ZONE '${zone}')::text`;
}

/**
 * The zone a page counts days in: the browser's own zone when the request
 * sent one, then the account's stored zone, then the server's. The browser
 * wins so a zone stored before a trip never shows a different day than the
 * person's clock; the stored zone covers server renders and old clients.
 */
export function resolveViewerZone(options: {
  browser?: string | null;
  stored?: string | null;
}): string {
  return resolveAnalyticsTimeZone({
    preferred: options.browser,
    requested: options.stored,
    server: process.env.TZ,
  });
}

export function resolveAnalyticsTimeZone(options: {
  preferred?: string | null;
  requested?: string | null;
  server?: string | null;
}): string {
  const candidates = [
    options.preferred,
    options.requested,
    options.server,
    "UTC",
  ];
  for (const candidate of candidates) {
    if (candidate && isValidTimeZone(candidate)) {
      return candidate;
    }
  }
  return "UTC";
}

export function isValidTimeZone(timeZone: string): boolean {
  if (!TIME_ZONE_NAME.test(timeZone)) {
    return false;
  }
  try {
    Intl.DateTimeFormat("en-US", { timeZone });
    return true;
  } catch {
    return false;
  }
}
