import type { InfiniteData } from "@tanstack/react-query";
import type { FeedUpdateView } from "@/lib/feed/media-updates";

export type FeedCacheItem = {
  id: string;
  didUserLike?: boolean;
  likesCount?: number;
  commentsCount: number;
};

export type FeedCacheUpdate = {
  id: string;
  didUserLike?: boolean;
  likesCount?: number;
  commentsCount: number;
};

export type FeedPageCache<
  I extends FeedCacheItem = FeedCacheItem,
  U extends FeedCacheUpdate = FeedCacheUpdate,
> = {
  items: I[];
  updates?: U[];
  nextCursor?: string | null;
  hasMore?: boolean;
};

export type FeedInfiniteCache<
  I extends FeedCacheItem = FeedCacheItem,
  U extends FeedCacheUpdate = FeedCacheUpdate,
> = InfiniteData<FeedPageCache<I, U>, string | null>;

export type FeedCache<
  I extends FeedCacheItem = FeedCacheItem,
  U extends FeedCacheUpdate = FeedCacheUpdate,
> = FeedPageCache<I, U> | FeedInfiniteCache<I, U>;

export type FeedLikeTarget =
  { type: "activity"; id: string } | { type: "update"; key: string };

function isInfiniteFeed<I extends FeedCacheItem, U extends FeedCacheUpdate>(
  data: FeedCache<I, U>
): data is FeedInfiniteCache<I, U> {
  return "pages" in data && Array.isArray(data.pages);
}

function mapFeedPages<I extends FeedCacheItem, U extends FeedCacheUpdate>(
  old: FeedInfiniteCache<I, U> | undefined,
  mapPage: (page: FeedPageCache<I, U>) => FeedPageCache<I, U>
): FeedInfiniteCache<I, U> | undefined;
function mapFeedPages<I extends FeedCacheItem, U extends FeedCacheUpdate>(
  old: FeedCache<I, U> | undefined,
  mapPage: (page: FeedPageCache<I, U>) => FeedPageCache<I, U>
): FeedCache<I, U> | undefined;
function mapFeedPages<I extends FeedCacheItem, U extends FeedCacheUpdate>(
  old: FeedCache<I, U> | undefined,
  mapPage: (page: FeedPageCache<I, U>) => FeedPageCache<I, U>
): FeedCache<I, U> | undefined {
  if (!old) {
    return old;
  }
  if (isInfiniteFeed(old)) {
    return { ...old, pages: old.pages.map(mapPage) };
  }
  return mapPage(old);
}

function withLikeOnPage<I extends FeedCacheItem, U extends FeedCacheUpdate>(
  page: FeedPageCache<I, U>,
  target: FeedLikeTarget,
  next: (row: { didUserLike: boolean; likesCount: number }) => {
    didUserLike: boolean;
    likesCount: number;
  }
): FeedPageCache<I, U> {
  if (target.type === "activity") {
    return {
      ...page,
      items: page.items.map((item) =>
        item.id === target.id
          ? {
              ...item,
              ...next({
                didUserLike: Boolean(item.didUserLike),
                likesCount: item.likesCount ?? 0,
              }),
            }
          : item
      ),
    };
  }
  return {
    ...page,
    updates: page.updates?.map((update) =>
      update.id === target.key
        ? {
            ...update,
            ...next({
              didUserLike: Boolean(update.didUserLike),
              likesCount: update.likesCount ?? 0,
            }),
          }
        : update
    ),
  };
}

/** Like state changed on whichever loaded page holds the row. */
export function withFeedLike<
  I extends FeedCacheItem,
  U extends FeedCacheUpdate,
>(
  old: FeedInfiniteCache<I, U> | undefined,
  target: FeedLikeTarget,
  next: (row: { didUserLike: boolean; likesCount: number }) => {
    didUserLike: boolean;
    likesCount: number;
  }
): FeedInfiniteCache<I, U> | undefined;
export function withFeedLike<
  I extends FeedCacheItem,
  U extends FeedCacheUpdate,
>(
  old: FeedCache<I, U> | undefined,
  target: FeedLikeTarget,
  next: (row: { didUserLike: boolean; likesCount: number }) => {
    didUserLike: boolean;
    likesCount: number;
  }
): FeedCache<I, U> | undefined;
export function withFeedLike<
  I extends FeedCacheItem,
  U extends FeedCacheUpdate,
>(
  old: FeedCache<I, U> | undefined,
  target: FeedLikeTarget,
  next: (row: { didUserLike: boolean; likesCount: number }) => {
    didUserLike: boolean;
    likesCount: number;
  }
): FeedCache<I, U> | undefined {
  return mapFeedPages(old, (page) => withLikeOnPage(page, target, next));
}

function withCommentsCountOnPage<
  I extends FeedCacheItem,
  U extends FeedCacheUpdate,
>(
  page: FeedPageCache<I, U>,
  target: FeedLikeTarget,
  next: (count: number) => number
): FeedPageCache<I, U> {
  const id = target.type === "activity" ? target.id : target.key;
  if (target.type === "activity") {
    return {
      ...page,
      items: page.items.map((row) =>
        row.id === id ? { ...row, commentsCount: next(row.commentsCount) } : row
      ),
    };
  }
  const updates = page.updates;
  if (!updates) {
    return page;
  }
  return {
    ...page,
    updates: updates.map((row) =>
      row.id === id ? { ...row, commentsCount: next(row.commentsCount) } : row
    ),
  };
}

/** Comment count changed on whichever loaded page holds the row. */
export function withFeedCommentsCount<
  I extends FeedCacheItem,
  U extends FeedCacheUpdate,
>(
  old: FeedInfiniteCache<I, U> | undefined,
  target: FeedLikeTarget,
  next: (count: number) => number
): FeedInfiniteCache<I, U> | undefined;
export function withFeedCommentsCount<
  I extends FeedCacheItem,
  U extends FeedCacheUpdate,
>(
  old: FeedCache<I, U> | undefined,
  target: FeedLikeTarget,
  next: (count: number) => number
): FeedCache<I, U> | undefined;
export function withFeedCommentsCount<
  I extends FeedCacheItem,
  U extends FeedCacheUpdate,
>(
  old: FeedCache<I, U> | undefined,
  target: FeedLikeTarget,
  next: (count: number) => number
): FeedCache<I, U> | undefined {
  return mapFeedPages(old, (page) =>
    withCommentsCountOnPage(page, target, next)
  );
}

export function flattenFeedPages<A, U extends FeedUpdateView>(
  pages: ReadonlyArray<{ items: A[]; updates?: U[] }>
): { items: A[]; updates: U[] } {
  const items: A[] = [];
  const updates: U[] = [];
  const seenItems = new Set<string>();
  const seenUpdates = new Set<string>();
  for (const page of pages) {
    for (const item of page.items) {
      const id = (item as { id: string }).id;
      if (seenItems.has(id)) {
        continue;
      }
      seenItems.add(id);
      items.push(item);
    }
    for (const update of page.updates ?? []) {
      if (seenUpdates.has(update.id)) {
        continue;
      }
      seenUpdates.add(update.id);
      updates.push(update);
    }
  }
  return { items, updates };
}
