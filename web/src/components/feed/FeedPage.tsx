import {
  useInfiniteQuery,
  useMutation,
  useQuery,
  useQueryClient,
  type InfiniteData,
} from "@tanstack/react-query";
import { LoadFailure } from "@/components/LoadFailure";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { PageHeader } from "@/components/layout/PageHeader";
import { Card, CardContent } from "@/components/ui/card";
import { Skeleton } from "@/components/ui/skeleton";
import { useEffect, useMemo, useRef, useState } from "react";
import { toast } from "sonner";
import { useAuth } from "@/lib/auth/use-auth";
import { useLastUser } from "@/lib/auth/use-other-account";
import { ActivityRow } from "@/components/feed/ActivityRow";
import { FeedDaySection } from "@/components/feed/FeedDaySection";
import { LoadOlder } from "@/components/feed/LoadOlder";
import { MediaUpdateRow, updateAnchor } from "@/components/feed/MediaUpdateRow";
import { feedDaySummary, mergeFeedEntries } from "@/lib/feed/feed-entries";
import {
  flattenFeedPages,
  withFeedLike,
  type FeedInfiniteCache,
} from "@/lib/feed/feed-cache";
import { foldLikedSongs } from "@/lib/feed/fold-liked-songs";
import { groupFeedByDay } from "@/lib/feed/group-by-day";
import type { FeedUpdateView } from "@/lib/feed/media-updates";
import { updateKeyPath } from "@/lib/feed/update-key";
import { readBrowserTimeZone } from "@/lib/training-week/assemble";
import {
  CommentsPanel,
  type CommentTarget,
} from "@/components/feed/CommentsPanel";
import { PostMenu } from "@/components/feed/PostMenu";
import { FadeStagger } from "@/components/motion/FadeStagger";
import { FadeIn } from "@/components/motion/FadeIn";
import { FindPeopleCard } from "@/components/feed/FindPeopleCard";

/** One id per row for open comments and pending likes. */
function rowId(target: CommentTarget): string {
  return target.type === "activity"
    ? `activity:${target.id}`
    : `update:${target.key}`;
}

function likeUrl(target: CommentTarget): string {
  return target.type === "activity"
    ? `/api/activities/${target.id}/likes`
    : `${updateKeyPath(target.key)}/likes`;
}

type FeedItem = {
  id: string;
  userId: string;
  providerSlug: string | null;
  sport: string;
  title: string | null;
  startTime: string | null;
  distanceM: number | null;
  durationSec: number | null;
  elevationGainM: number | null;
  likesCount: number;
  commentsCount: number;
  visibility: string;
  /** Summary polyline; Strava rows are owner-only via feed visibility filter. */
  routePolyline: string | null;
  authorName: string | null;
  authorUsername: string | null;
  authorImage: string | null;
  authorAvatarUrl: string | null;
  didUserLike: boolean;
  whoop?: {
    recoveryScore: number | null;
    strain: number | null;
  } | null;
};

type FeedResponse = {
  items: FeedItem[];
  /** Book and Movies & TV updates for the same days. */
  updates?: FeedUpdateView[];
  nextCursor: string | null;
  hasMore: boolean;
};

type LikeResponse = {
  liked: boolean;
  likesCount: number;
};

export function FeedPage({ linkedUpdate }: { linkedUpdate?: string }) {
  const { user } = useAuth();
  // A comment being written stays open while nobody seems signed in.
  const person = useLastUser();
  const queryClient = useQueryClient();
  const [expandedComments, setExpandedComments] = useState<Set<string>>(
    new Set()
  );
  const [pendingLikeRowIds, setPendingLikeRowIds] = useState<Set<string>>(
    new Set()
  );

  const feedQuery = useInfiniteQuery<
    FeedResponse,
    Error,
    InfiniteData<FeedResponse, string | null>,
    ["feed"],
    string | null
  >({
    queryKey: ["feed"],
    initialPageParam: null,
    queryFn: async ({ pageParam }) => {
      const params = new URLSearchParams({
        tz: readBrowserTimeZone(),
      });
      if (pageParam) {
        params.set("cursor", pageParam);
      }
      const response = await fetch(`/api/feed?${params}`);
      if (!response.ok) {
        throw new Error("Failed to fetch feed");
      }
      return response.json();
    },
    getNextPageParam: (lastPage) =>
      lastPage.hasMore && lastPage.nextCursor ? lastPage.nextCursor : undefined,
  });

  // Your friends: while you have none, the Feed suggests finding some.
  const friendsQuery = useQuery<{ friends: { userId: string }[] }>({
    queryKey: ["social", "friends"],
    queryFn: async () => {
      const response = await fetch("/api/social/friends");
      if (!response.ok) {
        throw new Error("Failed to fetch friends");
      }
      return response.json();
    },
    enabled: Boolean(user),
    // Only "none yet" matters here, so an answer with friends can be kept.
    // Adding and removing friends in this tab refreshes it.
    staleTime: (query) => (query.state.data?.friends.length ? 5 * 60_000 : 0),
  });
  const hasNoFriends = friendsQuery.data?.friends.length === 0;

  const { items: activities, updates } = useMemo(
    () => flattenFeedPages(feedQuery.data?.pages ?? []),
    [feedQuery.data]
  );
  const days = useMemo(() => {
    // Over all loaded pages, so a like and a playlist add meet when the page
    // that holds the second one loads.
    const shown = foldLikedSongs(
      updates,
      (id) =>
        id === linkedUpdate ||
        expandedComments.has(rowId({ type: "update", key: id }))
    );
    return groupFeedByDay(mergeFeedEntries(activities, shown));
  }, [activities, updates, linkedUpdate, expandedComments]);

  // Like/Unlike a workout or a book or Movies & TV update
  const likeMutation = useMutation<
    LikeResponse,
    Error,
    { target: CommentTarget; currentlyLiked: boolean }
  >({
    mutationFn: async ({ target, currentlyLiked }) => {
      const method = currentlyLiked ? "DELETE" : "POST";
      const response = await fetch(likeUrl(target), { method });

      if (!response.ok) {
        const error = await response.json().catch(() => ({}));
        throw new Error(error.error || "Failed to toggle like");
      }

      return response.json();
    },
    onMutate: async ({ target, currentlyLiked }) => {
      setPendingLikeRowIds((prev) => new Set(prev).add(rowId(target)));

      // Cancel outgoing refetches
      await queryClient.cancelQueries({ queryKey: ["feed"] });

      // Snapshot previous value
      const previousFeed = queryClient.getQueryData<
        FeedInfiniteCache<FeedItem, FeedUpdateView>
      >(["feed"]);

      // Optimistically update the loaded pages in place
      queryClient.setQueryData<FeedInfiniteCache<FeedItem, FeedUpdateView>>(
        ["feed"],
        (old) =>
          withFeedLike(old, target, (row) => ({
            didUserLike: !currentlyLiked,
            likesCount: currentlyLiked
              ? row.likesCount - 1
              : row.likesCount + 1,
          }))
      );

      return { previousFeed };
    },
    onError: (error, _variables, context) => {
      // Rollback on error
      if (
        context &&
        typeof context === "object" &&
        "previousFeed" in context &&
        context.previousFeed
      ) {
        queryClient.setQueryData(["feed"], context.previousFeed);
      }
      toast.error(error.message || "Failed to toggle like");
    },
    onSuccess: (data, variables) => {
      // Update with server response
      queryClient.setQueryData<FeedInfiniteCache<FeedItem, FeedUpdateView>>(
        ["feed"],
        (old) =>
          withFeedLike(old, variables.target, () => ({
            didUserLike: data.liked,
            likesCount: data.likesCount,
          }))
      );
    },
    onSettled: (_data, _error, variables) => {
      setPendingLikeRowIds((prev) => {
        const next = new Set(prev);
        next.delete(rowId(variables.target));
        return next;
      });
    },
  });

  const toggleComments = (id: string) => {
    setExpandedComments((prev) => {
      const next = new Set(prev);
      if (next.has(id)) {
        next.delete(id);
      } else {
        next.add(id);
      }
      return next;
    });
  };

  // A like or comment notification links here with `?update=`: open that
  // update's comments once and bring it into view. Load at most five extra
  // pages looking for it, so a deleted or hidden update cannot walk the
  // whole Feed.
  const openedFromLink = useRef<string | null>(null);
  const extraPagesForLink = useRef(0);
  const linkedUpdateLoaded = updates.some(
    (update) => update.id === linkedUpdate
  );
  useEffect(() => {
    extraPagesForLink.current = 0;
  }, [linkedUpdate]);
  useEffect(() => {
    if (!linkedUpdate || openedFromLink.current === linkedUpdate) {
      return;
    }
    if (!linkedUpdateLoaded) {
      if (
        extraPagesForLink.current < 5 &&
        feedQuery.hasNextPage &&
        !feedQuery.isFetchingNextPage &&
        !feedQuery.isFetchNextPageError
      ) {
        extraPagesForLink.current += 1;
        void feedQuery.fetchNextPage();
      }
      return;
    }
    openedFromLink.current = linkedUpdate;
    setExpandedComments((prev) =>
      new Set(prev).add(rowId({ type: "update", key: linkedUpdate }))
    );
    requestAnimationFrame(() => {
      document
        .getElementById(updateAnchor(linkedUpdate))
        ?.scrollIntoView({ block: "start", behavior: "smooth" });
    });
  }, [
    linkedUpdate,
    linkedUpdateLoaded,
    feedQuery.hasNextPage,
    feedQuery.isFetchingNextPage,
    feedQuery.isFetchNextPageError,
    feedQuery.fetchNextPage,
  ]);

  if (feedQuery.isLoading) {
    return (
      <div className="flex flex-1 flex-col gap-6">
        <DocumentTitle parts={["Activity Feed"]} />
        <PageHeader
          subtitle="Workouts and updates from you and your friends"
          title="Activity Feed"
        />
        <div aria-busy="true" className="flex flex-col gap-2">
          <Skeleton className="mx-1 h-5 w-32" />
          <Card className="gap-0 divide-y divide-border/70 py-0">
            {[...new Array(3)].map((_, i) => (
              <div className="flex gap-3 px-4 py-4 sm:px-5" key={i}>
                <Skeleton className="h-9 w-9 shrink-0 rounded-full" />
                <div className="flex flex-1 flex-col gap-2">
                  <Skeleton className="h-4 w-40" />
                  <Skeleton className="h-4 w-28" />
                  <Skeleton className="h-8 w-56" />
                </div>
              </div>
            ))}
          </Card>
        </div>
      </div>
    );
  }

  if (feedQuery.error && !feedQuery.data) {
    return (
      <div className="flex flex-1 flex-col gap-6">
        <DocumentTitle parts={["Activity Feed"]} />
        <PageHeader
          subtitle="Workouts and updates from you and your friends"
          title="Activity Feed"
        />
        <Card>
          <CardContent>
            <LoadFailure onRetry={feedQuery.refetch}>
              Couldn't load your Feed.
            </LoadFailure>
          </CardContent>
        </Card>
      </div>
    );
  }

  return (
    <div className="flex min-w-0 flex-1 flex-col gap-6">
      <DocumentTitle parts={["Activity Feed"]} />
      <PageHeader
        subtitle="Workouts and updates from you and your friends"
        title="Activity Feed"
      />

      {hasNoFriends && <FindPeopleCard currentUsername={user?.username} />}

      {activities.length === 0 && updates.length === 0 && (
        <Card>
          <CardContent>
            <p className="text-muted-foreground text-sm">
              Nothing here yet. Log a workout, a book, or something you watched,
              and it shows up here with your friends' updates.
            </p>
          </CardContent>
        </Card>
      )}

      <FadeStagger className="flex flex-col gap-6">
        {days.map((day) => (
          <FadeIn key={day.key}>
            <FeedDaySection
              count={day.items.length}
              dayKey={day.key}
              detail={day.detail}
              label={day.label}
              summary={feedDaySummary(day.items)}
            >
              {day.items.map((entry) => {
                if (entry.type === "update") {
                  const update = entry.update;
                  const target: CommentTarget = {
                    type: "update",
                    key: update.id,
                  };
                  return (
                    <MediaUpdateRow
                      canInteract={Boolean(user)}
                      comments={
                        person ? (
                          <CommentsPanel
                            currentUserId={person.id}
                            target={target}
                          />
                        ) : null
                      }
                      commentsOpen={expandedComments.has(rowId(target))}
                      isOwn={update.userId === user?.id}
                      key={entry.key}
                      likePending={pendingLikeRowIds.has(rowId(target))}
                      menu={
                        <PostMenu
                          authorId={update.userId}
                          authorName={update.authorName}
                          target={target}
                          viewerId={user?.id}
                        />
                      }
                      onLike={() => {
                        likeMutation.mutate({
                          target,
                          currentlyLiked: update.didUserLike,
                        });
                      }}
                      onToggleComments={() => toggleComments(rowId(target))}
                      update={update}
                    />
                  );
                }
                const item = entry.activity;
                const target: CommentTarget = { type: "activity", id: item.id };
                return (
                  <ActivityRow
                    activity={item}
                    canInteract={Boolean(user)}
                    comments={
                      person ? (
                        <CommentsPanel
                          currentUserId={person.id}
                          target={target}
                        />
                      ) : null
                    }
                    commentsOpen={expandedComments.has(rowId(target))}
                    key={entry.key}
                    likePending={pendingLikeRowIds.has(rowId(target))}
                    menu={
                      <PostMenu
                        authorId={item.userId}
                        authorName={item.authorName}
                        target={target}
                        viewerId={user?.id}
                      />
                    }
                    onLike={() => {
                      likeMutation.mutate({
                        target,
                        currentlyLiked: item.didUserLike,
                      });
                    }}
                    onToggleComments={() => toggleComments(rowId(target))}
                    showWhoop={item.userId === user?.id}
                  />
                );
              })}
            </FeedDaySection>
          </FadeIn>
        ))}
      </FadeStagger>

      <LoadOlder
        failedMessage="Couldn't load older posts. Please try again."
        query={feedQuery}
      />
    </div>
  );
}
