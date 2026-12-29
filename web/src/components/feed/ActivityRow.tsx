import { Link } from "@tanstack/react-router";
import type { ReactNode } from "react";
import { AuthorAvatar, AuthorName } from "@/components/feed/FeedAuthor";
import { ReactionButtons } from "@/components/feed/ReactionButtons";
import { RoutePreview } from "@/components/feed/RoutePreview";
import { WhoopDayBadge } from "@/components/health/WhoopDayBadge";
import { Collapse } from "@/components/motion/Collapse";
import { Badge } from "@/components/ui/badge";
import { activityStats } from "@/lib/feed/activity-stats";
import { formatFeedTime } from "@/lib/feed/group-by-day";
import { sportLabel } from "@/lib/fitness/sport-label";
import { useFitnessPreferences } from "@/lib/fitness/use-fitness-preferences";

function providerLabel(providerSlug: string | null | undefined): string | null {
  if (providerSlug === "strava") {
    return "Strava";
  }
  if (providerSlug === "hevy") {
    return "Hevy";
  }
  return null;
}

export type FeedActivity = {
  id: string;
  sport: string;
  title: string | null;
  startTime: string | null;
  distanceM: number | null;
  durationSec: number | null;
  elevationGainM: number | null;
  likesCount: number;
  commentsCount: number;
  didUserLike: boolean;
  providerSlug?: string | null;
  /** Summary polyline when available (already visibility-filtered by feed API). */
  routePolyline?: string | null;
  /** Present only for the viewer's own activity, and only when that day has a Whoop cycle. */
  whoop?: {
    recoveryScore: number | null;
    strain: number | null;
  } | null;
  authorName: string | null;
  authorUsername: string | null;
  authorAvatarUrl: string | null;
};

type ActivityRowProps = {
  activity: FeedActivity;
  canInteract: boolean;
  likePending: boolean;
  commentsOpen: boolean;
  onLike: () => void;
  onToggleComments: () => void;
  comments?: ReactNode;
  /** Report and block, for someone else's post. */
  menu?: ReactNode;
  /** Whoop is private. Only the signed-in owner's own rows may show it. */
  showWhoop?: boolean;
};

/**
 * One activity inside a day of the Feed: who and when on top, the title,
 * then the numbers large enough to read at a glance.
 */
export function ActivityRow({
  activity,
  canInteract,
  likePending,
  commentsOpen,
  onLike,
  onToggleComments,
  comments,
  menu,
  showWhoop = false,
}: ActivityRowProps) {
  const { data: preferences } = useFitnessPreferences();
  const distanceUnit = preferences?.fitnessDistanceUnit ?? "km";
  const elevationUnit = preferences?.fitnessElevationUnit ?? "m";
  const source = providerLabel(activity.providerSlug);
  const time = formatFeedTime(activity.startTime);
  const stats = activityStats(activity, distanceUnit, elevationUnit);
  const whoop = showWhoop && activity.whoop ? activity.whoop : null;
  const sport = sportLabel(activity.sport);

  return (
    <article
      aria-label={
        activity.title ?? `${sport} by ${activity.authorName ?? "someone"}`
      }
      className="flex gap-3 px-4 py-4 sm:px-5"
      data-testid="feed-activity"
    >
      <div className="hidden sm:block">
        <AuthorAvatar author={activity} />
      </div>
      <div className="min-w-0 flex-1">
        <div className="flex min-w-0 items-center gap-1.5 text-sm">
          <div className="sm:hidden">
            <AuthorAvatar author={activity} size="sm" />
          </div>
          <AuthorName author={activity} />
          {time ? (
            <span className="shrink-0 text-muted-foreground">· {time}</span>
          ) : null}
          <span className="ml-auto flex shrink-0 items-center gap-1.5">
            <Badge className="text-xs" variant="outline">
              {sport}
            </Badge>
            {menu}
          </span>
        </div>

        {activity.title ? (
          <h3 className="mt-0.5 font-semibold text-base leading-snug">
            <Link
              className="hover:underline"
              params={{ id: activity.id }}
              to="/dashboard/fitness/workouts/$id"
            >
              {activity.title}
            </Link>
          </h3>
        ) : null}

        <div className="mt-3 flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
          {stats.length > 0 ? (
            <dl className="grid grid-cols-4 gap-x-3 gap-y-2 sm:flex sm:flex-wrap sm:gap-x-6">
              {stats.map((stat) => (
                <div className="min-w-0" data-stat={stat.key} key={stat.key}>
                  <dt className="text-muted-foreground text-xs">
                    {stat.label}
                  </dt>
                  <dd className="metric whitespace-nowrap font-semibold text-base leading-tight sm:text-lg">
                    {stat.parts.map((part, index) => (
                      <span key={index}>
                        {index > 0 ? " " : null}
                        {part.value}
                        {part.unit ? (
                          <span className="ml-0.5 font-normal text-muted-foreground text-xs sm:text-sm">
                            {part.unit}
                          </span>
                        ) : null}
                      </span>
                    ))}
                  </dd>
                </div>
              ))}
            </dl>
          ) : null}
          {activity.routePolyline ? (
            <RoutePreview
              className="w-full sm:w-44 sm:shrink-0"
              label={
                activity.title
                  ? `Route preview for ${activity.title}`
                  : "Route preview"
              }
              polyline={activity.routePolyline}
            />
          ) : null}
        </div>

        <ReactionButtons
          canInteract={canInteract}
          commentsCount={activity.commentsCount}
          commentsOpen={comments ? commentsOpen : undefined}
          likePending={likePending}
          liked={activity.didUserLike}
          likesCount={activity.likesCount}
          noun="activities"
          onLike={onLike}
          onToggleComments={onToggleComments}
          trailing={
            whoop || source ? (
              <>
                {whoop ? (
                  <WhoopDayBadge
                    recoveryScore={whoop.recoveryScore}
                    strain={whoop.strain}
                  />
                ) : null}
                {source ? (
                  <span className="text-muted-foreground text-xs">
                    via {source}
                  </span>
                ) : null}
              </>
            ) : null
          }
        />
        {comments ? (
          <Collapse isOpen={commentsOpen}>{comments}</Collapse>
        ) : null}
      </div>
    </article>
  );
}
