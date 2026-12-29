import type { FeedUpdateView } from "@/lib/feed/media-updates";

export type FeedEntry<A> =
  | {
      type: "activity";
      key: string;
      startTime: string | null;
      day?: undefined;
      sortAt: string | null;
      activity: A;
    }
  | {
      type: "update";
      key: string;
      /** Set for an update that is an instant: placed like an activity. */
      startTime?: string;
      /** Set for an update that names a calendar day. */
      day?: string;
      sortAt: string;
      update: FeedUpdateView;
    };

function instant(value: string | null): number {
  if (!value) {
    return Number.NEGATIVE_INFINITY;
  }
  const time = new Date(value).getTime();
  return Number.isFinite(time) ? time : Number.NEGATIVE_INFINITY;
}

/**
 * One list of activities and book, Movies & TV, or playlist updates, newest
 * first.
 * `groupFeedByDay` then splits it into days.
 */
export function mergeFeedEntries<
  A extends { id: string; startTime: string | null },
>(
  activities: readonly A[],
  updates: readonly FeedUpdateView[] = []
): FeedEntry<A>[] {
  const entries: FeedEntry<A>[] = [
    ...activities.map((activity) => ({
      type: "activity" as const,
      key: `activity:${activity.id}`,
      startTime: activity.startTime,
      sortAt: activity.startTime,
      activity,
    })),
    ...updates.map((update) =>
      // Songs added to a playlist happen at an instant, so the row goes on
      // the viewer's own day for it, as an activity does, not on a day the
      // server picked.
      update.type === "playlist"
        ? {
            type: "update" as const,
            key: update.id,
            startTime: update.sortAt,
            sortAt: update.sortAt,
            update,
          }
        : {
            type: "update" as const,
            key: update.id,
            day: update.day,
            sortAt: update.sortAt,
            update,
          }
    ),
  ];
  // Array.prototype.sort is stable, so equal times keep the API's order.
  return entries.sort((a, b) => instant(b.sortAt) - instant(a.sortAt));
}

function plural(count: number, one: string, many: string): string {
  return `${count} ${count === 1 ? one : many}`;
}

/** "3 activities", "2 updates", or "1 activity · 2 updates". */
export function feedDaySummary(
  entries: ReadonlyArray<{ type: "activity" | "update" }>
): string {
  const activities = entries.filter(
    (entry) => entry.type === "activity"
  ).length;
  const updates = entries.length - activities;
  const parts: string[] = [];
  if (activities > 0) {
    parts.push(plural(activities, "activity", "activities"));
  }
  if (updates > 0) {
    parts.push(plural(updates, "update", "updates"));
  }
  return parts.join(" · ");
}
