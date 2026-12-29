/**
 * Per-account limits, in one place. Each is set well above what a person
 * does by hand, so only a script or a runaway loop meets it. Limits kept in
 * memory count per web process (there is one); limits read from the
 * database hold across restarts and across the web and worker processes.
 */

const MINUTE_MS = 60 * 1000;
const HOUR_MS = 60 * MINUTE_MS;
const DAY_MS = 24 * HOUR_MS;
const MB = 1024 * 1024;
const GB = 1024 * MB;

export const LIMIT_WINDOWS = { MINUTE_MS, HOUR_MS, DAY_MS } as const;

/** Notification emails, decided from `notification_emails` (database). */
export const EMAIL_LIMITS = {
  /** Summaries someone can email themselves, on top of the 15 seconds (memory). */
  summariesOnDemandPerHour: 5,
  /**
   * Comment emails one person can cause another person, over the last hour
   * and the last day. The bell still shows every comment; only the email
   * stops. A lively thread rarely has more than a few comments an hour
   * from the same person.
   */
  commentEmailsPerPairPerHour: 5,
  commentEmailsPerPairPerDay: 20,
  /** Comment email rows are kept this long, then pruned daily. */
  commentEmailRowsKeptMs: 2 * DAY_MS,
  /**
   * Like emails one person can cause another, over the last hour and the
   * last day, on top of the rule of one email per liker and item, ever
   * (liking again after unliking rings the bell but never emails). An item
   * whose email the cap held back never emails later either. Someone
   * catching up on a friend's workouts likes a handful at a time.
   */
  likeEmailsPerPairPerHour: 10,
  likeEmailsPerPairPerDay: 30,
  /**
   * Friend request emails one account can cause, to everyone together: of the
   * people it asked in the last hour and the last day, this many are emailed.
   * The others find the request in Kamille. One pair gets at most one a day
   * (`FRIEND_REQUEST_EMAIL_INTERVAL_MS`).
   */
  friendRequestEmailsPerHour: 20,
  friendRequestEmailsPerDay: 40,
} as const;

/**
 * `/api/v1`, on top of the limits of single features (memory). Per account,
 * all of its devices together: an app that asks for changes every 5 seconds
 * uses 12 reads a minute, and opening a screen a handful. Without a valid
 * token it is per client address, which several people can share.
 */
export const API_V1_LIMITS = {
  readsPerMinute: 300,
  writesPerMinute: 120,
  signedOutPerMinute: 60,
  /**
   * How long a request waits for a service, also after "Sync now" on the
   * website. Bun closes a connection on which nothing was sent for 10 seconds
   * (`SERVER_IDLE_TIMEOUT_MS`), and a first sync takes minutes.
   */
  servicePatienceMs: 7000,
  /** Of that, how long Strava can take to hear that it is disconnected. */
  disconnectNoticeMs: 4500,
  /** After the patience, how long "Sync now" looks for the run to follow. */
  syncLookupMs: 1500,
  /**
   * How long one request waits for the private API to answer questions that
   * Bun can answer too, all of them together. It comes on top of the patience
   * with a service, and both have to fit in the 10 seconds.
   */
  privateQuestionsMs: 1500,
  /**
   * How long a photo request has for its changes in the private API, together
   * with finding out what became of one whose answer was lost.
   */
  privateWriteMs: 8500,
  windowMs: MINUTE_MS,
  /** Event streams an account has open at once. Opening one is one read. */
  openStreams: 10,
  /** What a refused stream is told to wait. */
  openStreamsRetrySeconds: 10,
  /**
   * How long a stream stays open. The client then opens it again, which
   * checks its token again. Railway's edge allows 15 minutes.
   */
  streamMs: 5 * MINUTE_MS,
} as const;

/**
 * Asking a connected service because someone pressed a button, per account
 * (memory). The website and the app count together.
 */
export const SERVICE_LIMITS = {
  /**
   * Workouts one account can load again from Strava. Each takes about five
   * requests, and all accounts share what Strava allows Kamille.
   */
  stravaRefreshesPer15Minutes: 10,
  /** Hevy keys checked with Hevy. */
  hevyKeyChecksPerTenMinutes: 10,
  /** Google Calendar read at once, because a calendar was chosen. */
  calendarReadsPerTenMinutes: 10,
  /** Todoist's karma read again although the last read is fresh. */
  karmaRefreshesPerTenMinutes: 10,
  fifteenMinutesMs: 15 * MINUTE_MS,
  tenMinutesMs: 10 * MINUTE_MS,
} as const;

/** Posting on workouts and Feed updates, per account (memory). */
export const SOCIAL_LIMITS = {
  /** New comments per hour, workouts and Feed updates together. */
  commentsPerHour: 120,
  /** Likes and unlikes per hour: workouts, updates and comments together. */
  likesPerHour: 300,
  /** Reports of people, posts and comments per hour. */
  reportsPerHour: 20,
  /** Blocking and unblocking people per hour. */
  blocksPerHour: 100,
  windowMs: HOUR_MS,
} as const;

/**
 * Posts to Strava's webhook from one address (memory). It is not signed, so
 * anyone can post. One is at most one lookup, and never a request to Strava.
 */
export const STRAVA_WEBHOOK_POSTS_PER_MINUTE = 120;

/**
 * A reported revocation that Strava can't prove: it refuses to renew the
 * access, but Kamille may have replaced that token itself. Both count from the
 * report. See `strava-revocations.server.ts`.
 */
export const STRAVA_UNPROVEN_REVOCATION = {
  /** The person is asked to connect Strava again, and told what happens. */
  warnAfterHours: 24,
  /** Then what was copied from Strava is erased. */
  eraseAfterHours: 7 * 24,
} as const;

/**
 * After the same athlete signed in from another Kamille account, a refused
 * access token proves nothing for this long. Strava's documentation does not
 * say whether a second sign-in ends the token of the first. A token lasts six
 * hours, so by then every one from before that sign-in has run out.
 */
export const STRAVA_NO_PROOF_AFTER_SIGN_IN_HOURS = 7;

/** Push notifications to an account's iPhones (`src/lib/push`). */
export const PUSH_LIMITS = {
  /**
   * Alerts an account can get in a row. One more comes free every
   * `secondsPerAlert`, so ten an hour after that. The bell still shows every
   * notification. An alert on several phones counts once (database). The
   * weekly check-in, a service to reconnect and an admin's decision are never
   * held back.
   */
  alertsAtOnce: 20,
  secondsPerAlert: 360,
  /** The phones that registered last. */
  devicesPerAccount: 10,
  /**
   * Later than this, an alert is not sent, and Apple does not keep it for a
   * phone that is off. The bell has it. What another person did is old sooner.
   */
  alertMaxAgeMs: DAY_MS,
  socialAlertMaxAgeMs: 2 * HOUR_MS,
  /** The number on the app's icon follows what was read this often (Redis). */
  badgeEveryMs: 15_000,
} as const;

/** What the iPhone app sends from Apple Health (`src/lib/apple-health`). */
export const APPLE_HEALTH_LIMITS = {
  /**
   * Batches a minute for each account (memory), half of what `/api/v1` allows
   * in all, so that a first copy does not stop the rest of the app. That is
   * 60,000 samples a minute: a year of an Apple Watch in about 20 minutes.
   */
  batchesPerMinute: 60,
  samplesPerBatch: 1000,
  deletedPerBatch: 5000,
  sourcesPerBatch: 200,
  /**
   * What one account can store (database), samples and streams together. An
   * Apple Watch fills about a tenth of it in a year.
   */
  bytesPerAccount: 2 * GB,
  /**
   * A stream is one type from one version of one app or device. A hundred types
   * and two hundred versions, which is ten years of a phone and a watch with
   * ten updates a year each, make this many if every version had every type.
   */
  streamsPerAccount: 20_000,
  windowMs: MINUTE_MS,
} as const;

/**
 * People one account can ask to be friends (database). Someone who joins and
 * looks up everyone they know asks a few dozen at most.
 */
export const FRIEND_REQUEST_LIMITS = {
  perHour: 40,
  perDay: 100,
  /** Someone who declined can be asked again after this. */
  afterDeclineMs: 7 * DAY_MS,
  /** Asking again so soon after taking a request back tells nobody. */
  quietAfterCancelMs: DAY_MS,
} as const;

/** Looking for people by name, per account (memory). Every pause in typing. */
export const PEOPLE_SEARCH_RATE = {
  perWindow: 100,
  windowMs: 10 * MINUTE_MS,
} as const;

/**
 * General uploads (`/api/uploads/presign`): profile, progress and the other
 * categories it takes. Counted from `storage_files` (database). Meal,
 * recipe and food photos and Goodreads exports have their own hourly limits
 * and are not counted against the hourly and daily numbers here, but every
 * one of them is held to `storedBytes`, checked under the same per-account
 * lock. The busiest real day so far was 56 files for one account,
 * integrations included.
 */
export const UPLOAD_LIMITS = {
  /** Upload links handed out in the last hour. */
  filesPerHour: 60,
  /** Upload links handed out in the last day. */
  filesPerDay: 200,
  /** Declared bytes of those uploads in the last day. */
  bytesPerDay: 1 * GB,
  /**
   * Everything the account has uploaded itself and not deleted: general
   * uploads, meal photos (app and connector link), recipe photos (app and
   * connector), food photos and Goodreads exports. Integration copies are
   * not counted. An original waiting to be processed is not counted next to
   * the photo made from it, so one upload is never counted twice.
   */
  storedBytes: 5 * GB,
  /** `/api/uploads/complete` calls per hour (memory). Two per link. */
  completesPerHour: 120,
  /**
   * An upload still pending (or failed) this long after its link was
   * handed out is erased, and so is a recipe, food or Goodreads upload that
   * was never used. The link itself lasts 10 minutes.
   */
  abandonedAfterMs: HOUR_MS,
  /** A progress photo from the app that is on no check-in this long after. */
  unusedProgressPhotoAfterMs: 7 * DAY_MS,
} as const;

/**
 * Fetching one food from USDA or Open Food Facts when it is logged and not
 * stored yet (memory). Search and barcode lookups keep their own limit.
 * Foods already stored never count.
 */
export const FOOD_LOOKUP_LIMITS = {
  perTenMinutes: 30,
  perDay: 200,
  tenMinutesMs: 10 * MINUTE_MS,
  dayMs: DAY_MS,
} as const;

/**
 * Film and show searches that ask TMDB, per account (memory): the website,
 * the app and the AI connector together, as many as book searches. The
 * process has 4 requests to TMDB open at once, which everyone shares.
 */
export const TITLE_SEARCH_LIMITS = {
  perMinute: 20,
  /** On top of those while a Letterboxd import waits for its films. */
  morePerMinuteInImport: 40,
  windowMs: MINUTE_MS,
  /**
   * How long a search waits for its turn, and then for TMDB.
   */
  queueMs: 3000,
  answerMs: 6000,
} as const;

/** Whole minutes to wait, at least one, for a "try again in" message. */
export function waitMinutes(retryAfterSeconds: number): number {
  return Math.max(1, Math.ceil(retryAfterSeconds / 60));
}

/** "1 minute", "5 minutes". */
export function minutesText(retryAfterSeconds: number): string {
  const minutes = waitMinutes(retryAfterSeconds);
  return minutes === 1 ? "1 minute" : `${minutes} minutes`;
}

/** "1 minute", "40 minutes", "3 hours": rounded up, for longer waits. */
export function waitText(retryAfterSeconds: number): string {
  if (retryAfterSeconds <= 90 * 60) {
    return minutesText(retryAfterSeconds);
  }
  const hours = Math.ceil(retryAfterSeconds / 3600);
  return hours === 1 ? "1 hour" : `${hours} hours`;
}

/** A 429 JSON answer with a short message and Retry-After. */
export function tooManyResponse(
  message: string,
  retryAfterSeconds: number
): Response {
  return new Response(JSON.stringify({ error: message }), {
    status: 429,
    headers: {
      "Content-Type": "application/json",
      "Retry-After": String(Math.max(1, Math.ceil(retryAfterSeconds))),
    },
  });
}
