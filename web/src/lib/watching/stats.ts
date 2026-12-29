import {
  MAX_RATING,
  MIN_RATING,
  type WatchStatus,
} from "@/lib/watching/constants";

export const RATING_BUCKETS = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10] as const;

export type RatingBucket = (typeof RATING_BUCKETS)[number];

export type RatingDistribution = Record<RatingBucket, number>;

export type StatusCounts = Record<WatchStatus, number>;

export function emptyDistribution(): RatingDistribution {
  return {
    1: 0,
    2: 0,
    3: 0,
    4: 0,
    5: 0,
    6: 0,
    7: 0,
    8: 0,
    9: 0,
    10: 0,
  };
}

export function emptyStatusCounts(): StatusCounts {
  return {
    watchlist: 0,
    watched: 0,
    watching: 0,
    finished: 0,
    paused: 0,
    dropped: 0,
  };
}

export function addRating(
  distribution: RatingDistribution,
  rating: number
): void {
  if (!Number.isInteger(rating) || rating < MIN_RATING || rating > MAX_RATING) {
    return;
  }
  const bucket = rating as RatingBucket;
  distribution[bucket] += 1;
}

/** Null when nothing was rated. Otherwise the mean on the 1 to 10 scale. */
export function averageRating(ratings: readonly number[]): number | null {
  if (ratings.length === 0) {
    return null;
  }
  const sum = ratings.reduce((total, rating) => total + rating, 0);
  return Math.round((sum / ratings.length) * 100) / 100;
}

/** Hours from whole minutes, rounded to two decimal places. */
export function hoursFromMinutes(minutes: number): number {
  return Math.round((minutes / 60) * 100) / 100;
}
