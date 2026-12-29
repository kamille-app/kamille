/** Kamille's shelf. Ids match Hardcover's `user_books.status_id`. */
export const READING_STATUSES = [
  "want_to_read",
  "currently_reading",
  "read",
  "paused",
  "did_not_finish",
  "ignored",
] as const;

export type ReadingStatus = (typeof READING_STATUSES)[number];

export const READING_STATUS_IDS: Record<ReadingStatus, number> = {
  want_to_read: 1,
  currently_reading: 2,
  read: 3,
  paused: 4,
  did_not_finish: 5,
  ignored: 6,
};

export const READING_VISIBILITIES = ["public", "followers", "private"] as const;

export type ReadingVisibility = (typeof READING_VISIBILITIES)[number];

/** How exact a finished date is. Matches Hardcover's `finished_at_precision`. */
export const FINISH_PRECISIONS = [0, 1, 2, 3] as const;

export type FinishPrecision = (typeof FINISH_PRECISIONS)[number];
