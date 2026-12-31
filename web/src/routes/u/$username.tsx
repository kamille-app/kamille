import { createFileRoute, Link, useNavigate } from "@tanstack/react-router";
import {
  useInfiniteQuery,
  useMutation,
  useQueryClient,
  type InfiniteData,
} from "@tanstack/react-query";
import { Card, CardContent, CardHeader } from "@/components/ui/card";
import { Button } from "@/components/ui/button";
import { AvatarImageComponent } from "@/components/AvatarImage";
import { ActivityRow } from "@/components/feed/ActivityRow";
import { FeedDaySection } from "@/components/feed/FeedDaySection";
import { LoadOlder } from "@/components/feed/LoadOlder";
import { flattenFeedPages, withFeedLike } from "@/lib/feed/feed-cache";
import { groupFeedByDay, UNDATED_DAY } from "@/lib/feed/group-by-day";
import { FadeIn } from "@/components/motion/FadeIn";
import { FadeStagger } from "@/components/motion/FadeStagger";
import { Share2 } from "lucide-react";
import { PostMenu } from "@/components/feed/PostMenu";
import { PersonMenu } from "@/components/social/PersonMenu";
import { FriendButton } from "@/components/social/FriendButton";
import {
  dropFriendsList,
  friendsListAccess,
  ProfileFriends,
} from "@/components/social/ProfileFriends";
import type { Relationship } from "@/lib/social/friend-client";
import { lazy, Suspense, useEffect, useMemo, useState } from "react";
import { toast } from "sonner";
import { useLoadedForOtherAccount } from "@/lib/auth/account-switch";
import { useAuth } from "@/lib/auth/use-auth";
import { CommentsPanel } from "@/components/feed/CommentsPanel";
import { AppShell } from "@/components/layout/AppShell";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { formatDocumentTitle } from "@/lib/document-title";
import { log } from "@/lib/logger";
import {
  fetchProfilePage,
  profileActivitiesKey,
  toProfilePage,
  updateProfilePages,
  type ProfileBody,
  type ProfilePage as LoadedPage,
} from "@/lib/social/profile-cache";
import { loadProfilePage } from "@/lib/social/profile-page-loader";
import {
  profileGithubLine,
  type ProfileGithubTotals,
} from "@/integrations/github/friend-view";
import { cn } from "@/lib/utils";

/** With the map library, which most profiles don't need. */
const ProfileTravelMap = lazy(
  () => import("@/components/travel/ProfileTravelMap")
);

export const Route = createFileRoute("/u/$username")({
  loader: ({ params }) => loadProfilePage(params),
  component: ProfilePage,
  head: ({ loaderData, params }) => {
    const data = loaderData as ProfileData | undefined;
    if (!data?.user) {
      return {
        title: "Profile | Kamille",
      };
    }
    const siteUrl = globalThis.location?.origin ?? "";
    const profileUrl = `${siteUrl}/u/${params.username}`;
    const displayName = data.user.displayName || data.user.username || "User";
    const description =
      data.settings.bio || `${displayName}'s profile on Kamille`;

    const meta = [
      {
        name: "description",
        content: description,
      },
      {
        property: "og:type",
        content: "profile",
      },
      {
        property: "og:title",
        content: `${displayName} (@${data.user.username})`,
      },
      {
        property: "og:description",
        content: description,
      },
      {
        property: "og:url",
        content: profileUrl,
      },
      ...(data.user.avatarUrl
        ? [
            {
              property: "og:image",
              content: data.user.avatarUrl,
            },
          ]
        : []),
      {
        property: "og:site_name",
        content: "Kamille",
      },
      {
        name: "twitter:card",
        content: "summary",
      },
      {
        name: "twitter:title",
        content: `${displayName} (@${data.user.username})`,
      },
      {
        name: "twitter:description",
        content: description,
      },
      ...(data.user.avatarUrl
        ? [
            {
              name: "twitter:image",
              content: data.user.avatarUrl,
            },
          ]
        : []),
    ];

    const links = [
      {
        rel: "canonical",
        href: profileUrl,
      },
    ];

    return {
      meta,
      links,
    };
  },
});

function profileTabTitle(
  user: { displayName: string; username: string | null } | undefined
): string {
  if (!user) {
    return formatDocumentTitle(["Profile"]);
  }
  const displayName = user.displayName || user.username || "User";
  const label = user.username
    ? `${displayName} (@${user.username})`
    : displayName;
  return formatDocumentTitle([label]);
}

type ProfileData = {
  user: {
    id: string;
    username: string | null;
    displayName: string;
    avatarUrl: string | null;
  };
  settings: {
    visibility: "public" | "private";
    bio?: string | null;
    location?: string | null;
    website?: string | null;
  };
  counts: {
    friends: number;
  };
  github?: ProfileGithubTotals;
  /** There when their friends may see their travel map. */
  travel?: true;
  viewerState: {
    isOwner: boolean;
    /** Null when signed out. */
    relationship: Relationship | null;
    canViewActivities: boolean;
  };
};

type ActivityItem = {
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
  didUserLike: boolean;
  createdAt: string;
};

type ProfileActivitiesPage = LoadedPage<ProfileData, ActivityItem>;

type LoadedProfile = ProfileBody<ProfileData, ActivityItem>;

function ProfilePage() {
  const { user } = useAuth();
  const loaded = Route.useLoaderData() as LoadedProfile;
  // What one account may see here, another may not.
  if (useLoadedForOtherAccount(loaded, user?.id ?? null)) {
    return <AppShell pageName="Profile">{null}</AppShell>;
  }
  return <Profile initialData={loaded} />;
}

function Profile({ initialData }: { initialData: LoadedProfile }) {
  const { user: currentUser } = useAuth();
  const queryClient = useQueryClient();
  const { username } = Route.useParams();
  const [expandedComments, setExpandedComments] = useState<Set<string>>(
    new Set()
  );
  const [pendingLikeActivityIds, setPendingLikeActivityIds] = useState<
    Set<string>
  >(new Set());
  const [listRevoked, setListRevoked] = useState(false);
  const navigate = useNavigate();

  /** To the viewer there is no such profile any more, so leave the page. */
  const leaveBlocked = async () => {
    await navigate({ to: "/dashboard/feed" });
    queryClient.removeQueries({ queryKey: ["profile", username] });
  };

  useEffect(() => {
    setListRevoked(false);
  }, [username]);

  const setLike = (
    id: string,
    {
      didUserLike,
      likesCount,
    }: Pick<ActivityItem, "didUserLike" | "likesCount">
  ) =>
    updateProfilePages(queryClient, (old) =>
      withFeedLike(old, { type: "activity", id }, () => ({
        didUserLike,
        likesCount,
      }))
    );

  // Like/Unlike activity mutation
  const likeActivityMutation = useMutation<
    { liked: boolean; likesCount: number },
    Error,
    { item: ActivityItem }
  >({
    mutationFn: async ({ item }) => {
      const method = item.didUserLike ? "DELETE" : "POST";
      const response = await fetch(`/api/activities/${item.id}/likes`, {
        method,
      });

      if (!response.ok) {
        const error = await response.json().catch(() => ({}));
        throw new Error(error.error || "Failed to toggle like");
      }

      return response.json();
    },
    onMutate: async ({ item }) => {
      setPendingLikeActivityIds((prev) => new Set(prev).add(item.id));
      await setLike(item.id, {
        didUserLike: !item.didUserLike,
        likesCount: item.likesCount + (item.didUserLike ? -1 : 1),
      });
    },
    onError: async (error, { item }) => {
      // Only this row goes back: pages loaded since the click stay.
      await setLike(item.id, item);
      toast.error(error.message || "Failed to toggle like");
    },
    onSuccess: async (data, { item }) => {
      await setLike(item.id, {
        didUserLike: data.liked,
        likesCount: data.likesCount,
      });
    },
    onSettled: (_data, _error, variables) => {
      setPendingLikeActivityIds((prev) => {
        const next = new Set(prev);
        next.delete(variables.item.id);
        return next;
      });
    },
  });

  // The profile with its newest activities, then a page of older ones each.
  const profileQuery = useInfiniteQuery<
    ProfileActivitiesPage,
    Error,
    InfiniteData<ProfileActivitiesPage, string | null>,
    ReturnType<typeof profileActivitiesKey>,
    string | null
  >({
    queryKey: profileActivitiesKey(username),
    initialPageParam: null,
    queryFn: ({ pageParam }) => fetchProfilePage(username, pageParam),
    getNextPageParam: (lastPage) => lastPage.nextCursor,
    initialData: () => ({
      pages: [toProfilePage<ProfileData, ActivityItem>(initialData, null)],
      pageParams: [null],
    }),
  });

  const pages = profileQuery.data.pages;
  const profileData = pages[0]?.profile ?? initialData;
  const { hasNextPage } = profileQuery;
  const days = useMemo(() => {
    const all = groupFeedByDay(flattenFeedPages(pages).items);
    // Rows with no date go last, so they wait for the end of the list. Older
    // days would otherwise appear above them while someone reads.
    return hasNextPage ? all.filter((day) => day.key !== UNDATED_DAY) : all;
  }, [pages, hasNextPage]);
  const tabTitle = profileTabTitle(profileData?.user);
  const githubLine = profileData?.github
    ? profileGithubLine(profileData.github)
    : null;

  // Defensive check - ensure profileData has required structure
  if (!profileData?.user) {
    return (
      <div className="flex flex-1 flex-col gap-6">
        <DocumentTitle title={tabTitle} />
        <Card>
          <CardContent>
            <p className="text-center text-destructive text-sm">
              Failed to load profile data.
            </p>
          </CardContent>
        </Card>
      </div>
    );
  }

  const handleShare = async () => {
    const url = `${window.location.origin}/u/${username}`;
    const title = `${profileData.user.displayName} (@${username}) | Kamille`;

    if (navigator.share) {
      try {
        await navigator.share({
          title,
          url,
        });
      } catch (error) {
        // User cancelled or error
        if ((error as Error).name !== "AbortError") {
          log.error("err");
        }
      }
    } else {
      // Fallback to clipboard
      try {
        await navigator.clipboard.writeText(url);
        toast.success("Link copied to clipboard");
      } catch (_error) {
        toast.error("Failed to copy link");
      }
    }
  };

  const toggleComments = (activityId: string) => {
    setExpandedComments((prev) => {
      const next = new Set(prev);
      if (next.has(activityId)) {
        next.delete(activityId);
      } else {
        next.add(activityId);
      }
      return next;
    });
  };

  const renderFriendButton = () => {
    if (profileData.viewerState.isOwner) {
      return (
        <Button asChild variant="outline">
          <Link to="/dashboard/settings/social">Edit Profile</Link>
        </Button>
      );
    }
    if (!profileData.viewerState.relationship) {
      return null;
    }
    return (
      <FriendButton
        displayName={profileData.user.displayName}
        onChange={(next) => {
          if (dropFriendsList(queryClient, username, next)) {
            setListRevoked(true);
          } else {
            setListRevoked(false);
          }
        }}
        relationship={profileData.viewerState.relationship}
        userId={profileData.user.id}
      />
    );
  };

  const content = (
    <div
      className={cn(
        "flex min-w-0 flex-1 flex-col gap-6",
        !currentUser && "p-3 sm:p-6"
      )}
    >
      <DocumentTitle title={tabTitle} />
      {/* Header */}
      <Card>
        <CardHeader className="px-4 sm:px-6">
          <div className="flex flex-col gap-4 sm:flex-row sm:items-start sm:justify-between">
            <div className="flex min-w-0 items-center gap-4">
              <AvatarImageComponent
                className="h-16 w-16 sm:h-20 sm:w-20"
                name={profileData.user.displayName}
                src={profileData.user.avatarUrl}
              />
              <div className="min-w-0">
                <h1 className="break-words font-bold text-2xl">
                  {profileData.user.displayName}
                </h1>
                {profileData.user.username && (
                  <p className="text-muted-foreground">
                    @{profileData.user.username}
                  </p>
                )}
                <div className="mt-2 flex flex-wrap gap-4 text-sm">
                  <ProfileFriends
                    access={friendsListAccess(
                      profileData.viewerState,
                      listRevoked
                    )}
                    count={profileData.counts.friends}
                    displayName={profileData.user.displayName}
                    username={username}
                  />
                </div>
                {githubLine ? (
                  <p className="mt-2 text-muted-foreground text-sm">
                    {githubLine}
                  </p>
                ) : null}
                {/* Bio, location, website */}
                {(profileData.settings.bio ||
                  profileData.settings.location ||
                  profileData.settings.website) && (
                  <div className="mt-3 space-y-1">
                    {profileData.settings.bio && (
                      <p className="text-muted-foreground text-sm">
                        {profileData.settings.bio}
                      </p>
                    )}
                    {(profileData.settings.location ||
                      profileData.settings.website) && (
                      <div className="flex flex-wrap gap-2 text-muted-foreground text-sm">
                        {profileData.settings.location && (
                          <span>{profileData.settings.location}</span>
                        )}
                        {profileData.settings.location &&
                          profileData.settings.website && (
                            <span className="hidden sm:inline">•</span>
                          )}
                        {profileData.settings.website && (
                          <a
                            className="break-all text-primary hover:underline"
                            href={profileData.settings.website}
                            rel="noopener noreferrer"
                            target="_blank"
                          >
                            {profileData.settings.website.replace(
                              /^https?:\/\//,
                              ""
                            )}
                          </a>
                        )}
                      </div>
                    )}
                  </div>
                )}
              </div>
            </div>
            <div className="flex w-full items-center justify-end gap-2 sm:w-auto">
              <Button
                aria-label="Share profile"
                onClick={handleShare}
                size="icon"
                variant="ghost"
              >
                <Share2 className="h-4 w-4" />
              </Button>
              {renderFriendButton()}
              {currentUser && !profileData.viewerState.isOwner ? (
                <PersonMenu
                  displayName={profileData.user.displayName}
                  onBlocked={leaveBlocked}
                  target={{ type: "person", userId: profileData.user.id }}
                  userId={profileData.user.id}
                />
              ) : null}
            </div>
          </div>
        </CardHeader>
      </Card>

      {/* Private profile message */}
      {!profileData.viewerState.canViewActivities && (
        <Card>
          <CardContent>
            <p className="text-center text-muted-foreground">
              Only friends can see this profile's activity.
            </p>
          </CardContent>
        </Card>
      )}

      {profileData.travel ? (
        <Suspense>
          <ProfileTravelMap
            displayName={profileData.user.displayName}
            key={username}
            username={username}
          />
        </Suspense>
      ) : null}

      {/* Activities */}
      {profileData.viewerState.canViewActivities &&
        (days.length > 0 || hasNextPage ? (
          <>
            <FadeStagger className="flex flex-col gap-6">
              {days.map((day) => (
                <FadeIn key={day.key}>
                  <FeedDaySection
                    count={day.items.length}
                    dayKey={day.key}
                    detail={day.detail}
                    label={day.label}
                  >
                    {day.items.map((item) => (
                      <ActivityRow
                        activity={{
                          ...item,
                          authorName: profileData.user.displayName,
                          authorUsername: profileData.user.username,
                          authorAvatarUrl: profileData.user.avatarUrl,
                        }}
                        canInteract={Boolean(currentUser)}
                        comments={
                          currentUser ? (
                            <CommentsPanel
                              currentUserId={currentUser.id}
                              target={{ type: "activity", id: item.id }}
                            />
                          ) : null
                        }
                        commentsOpen={expandedComments.has(item.id)}
                        key={item.id}
                        likePending={pendingLikeActivityIds.has(item.id)}
                        menu={
                          <PostMenu
                            authorId={item.userId}
                            authorName={profileData.user.displayName}
                            onBlocked={leaveBlocked}
                            target={{ type: "activity", id: item.id }}
                            viewerId={currentUser?.id}
                          />
                        }
                        onLike={() => {
                          if (pendingLikeActivityIds.has(item.id)) {
                            return;
                          }
                          likeActivityMutation.mutate({ item });
                        }}
                        onToggleComments={() => toggleComments(item.id)}
                      />
                    ))}
                  </FeedDaySection>
                </FadeIn>
              ))}
            </FadeStagger>
            <LoadOlder
              failedMessage="Couldn't load older activities. Please try again."
              query={profileQuery}
            />
            {pages.at(-1)?.refused ? (
              <p className="px-1 text-muted-foreground text-sm" role="status">
                Couldn't load older activities. Reload the page to see them.
              </p>
            ) : null}
          </>
        ) : (
          <Card>
            <CardContent>
              <p className="text-center text-muted-foreground text-sm">
                No activities yet.
              </p>
            </CardContent>
          </Card>
        ))}
    </div>
  );

  // Wrap with dashboard layout if authenticated
  if (currentUser) {
    return (
      <AppShell pageName={profileData.user.displayName}>{content}</AppShell>
    );
  }

  return content;
}
