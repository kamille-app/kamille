import type { QueryClient } from "@tanstack/react-query";
import type {
  FeedCacheItem,
  FeedInfiniteCache,
  FeedPageCache,
} from "@/lib/feed/feed-cache";

/**
 * Cache keys under `["profile", …]`: a username for the profile page, the
 * account's id for its own Settings, which has no username at first. The two
 * keep different shapes, so each has its own key. Invalidating `["profile"]`
 * refreshes both.
 */
export function profileActivitiesKey(username: string) {
  return ["profile", username, "activities"] as const;
}

export function profileSettingsKey(userId: string | undefined) {
  return ["profile", userId, "settings"] as const;
}

/** What `/api/social/profile/$username` answers: the profile and a page. */
export type ProfileBody<P, A extends FeedCacheItem> = P & {
  /** Missing when the viewer may not see this profile's activities. */
  activities?: A[];
  nextCursor?: string;
  hasMore?: boolean;
};

/**
 * One loaded page, in the Feed's cache shape so the Feed's helpers work on
 * it. Only the first page keeps the profile: the header has one source, and
 * a later page cannot change it.
 */
export type ProfilePage<P, A extends FeedCacheItem> = FeedPageCache<A> & {
  profile: P | null;
  /** A profile lists activities only. */
  updates?: never;
  nextCursor: string | null;
  /** The server refused this page's cursor, so the list stops here. */
  refused?: boolean;
};

export function toProfilePage<P, A extends FeedCacheItem>(
  body: ProfileBody<P, A>,
  cursor: string | null
): ProfilePage<P, A> {
  const { activities, nextCursor, hasMore, ...profile } = body;
  return {
    profile: cursor === null ? (profile as P) : null,
    items: activities ?? [],
    nextCursor: hasMore && nextCursor ? nextCursor : null,
  };
}

export async function fetchProfilePage<P, A extends FeedCacheItem>(
  username: string,
  cursor: string | null
): Promise<ProfilePage<P, A>> {
  const query = cursor ? `?${new URLSearchParams({ cursor })}` : "";
  const response = await fetch(`/api/social/profile/${username}${query}`);
  if (cursor && response.status === 400) {
    // Asking again with this cursor cannot work. End the list instead.
    return { profile: null, items: [], nextCursor: null, refused: true };
  }
  if (!response.ok) {
    throw new Error("Failed to fetch profile");
  }
  return toProfilePage<P, A>(await response.json(), cursor);
}

/**
 * Change activities on every loaded profile page. A page still loading is
 * cancelled first, because it would put back the pages it started from. The
 * list asks for it again.
 */
export async function updateProfilePages(
  queryClient: QueryClient,
  update: (
    old: FeedInfiniteCache<FeedCacheItem>
  ) => FeedInfiniteCache<FeedCacheItem> | undefined
): Promise<void> {
  const loadedPages = {
    predicate: ({ queryKey }: { queryKey: readonly unknown[] }) =>
      queryKey[0] === "profile" && queryKey[2] === "activities",
  };
  await queryClient.cancelQueries(loadedPages);
  queryClient.setQueriesData<FeedInfiniteCache<FeedCacheItem>>(
    loadedPages,
    (old) => old && update(old)
  );
}
