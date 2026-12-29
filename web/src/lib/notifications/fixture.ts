import type { NotificationItem } from "@/lib/notifications/view";

/**
 * Sample rows for the bell UI. Dev-only. Not real accounts.
 * `GET /api/notifications/fixture` returns this list when `NODE_ENV` is not
 * `production`, with no session. After a weekly check-in, the next three
 * rows are a long activity name, a short one, and a workout with no name.
 */
export const notificationFixture: NotificationItem[] = [
  {
    id: "00000000-0000-4000-8000-000000000009",
    kind: "checkInReady",
    createdAt: "2026-12-14T15:13:00.000Z",
    readAt: null,
    actor: null,
    title: "Your weekly check-in is ready",
    body: "Suggested 2,150 kcal a day, now 2,300 kcal.",
    href: "/dashboard/health?tab=strategy",
  },
  {
    id: "00000000-0000-4000-8000-000000000008",
    kind: "likes",
    createdAt: "2026-12-14T15:12:00.000Z",
    readAt: null,
    actor: {
      name: "Alex Rivera",
      username: "alex",
      avatarUrl: "/api/files/00000000-0000-4000-8000-0000000000a1/view",
    },
    title:
      "Alex Rivera liked your Long easy run along the river path before breakfast today!!!",
    href: "/dashboard/fitness/workouts/00000000-0000-4000-8000-0000000000b2",
  },
  {
    id: "00000000-0000-4000-8000-000000000001",
    kind: "likes",
    createdAt: "2026-12-14T15:04:00.000Z",
    readAt: null,
    actor: {
      name: "Alex Rivera",
      username: "alex",
      avatarUrl: "/api/files/00000000-0000-4000-8000-0000000000a1/view",
    },
    title: "Alex Rivera liked your Morning run",
    href: "/dashboard/fitness/workouts/00000000-0000-4000-8000-0000000000b1",
  },
  {
    id: "00000000-0000-4000-8000-000000000002",
    kind: "comments",
    createdAt: "2026-12-14T14:40:00.000Z",
    readAt: null,
    actor: {
      name: "Sam Lee",
      username: "sam",
      avatarUrl: "/api/files/00000000-0000-4000-8000-0000000000a2/view",
    },
    title: "Sam Lee commented on your workout",
    body: "That last set looked strong.",
    href: "/dashboard/fitness/workouts/00000000-0000-4000-8000-0000000000b1",
  },
  {
    id: "00000000-0000-4000-8000-000000000003",
    kind: "follows",
    createdAt: "2026-12-14T12:10:00.000Z",
    readAt: "2026-12-14T13:00:00.000Z",
    actor: {
      name: "Jordan Blake",
      username: "jordan",
      avatarUrl: null,
    },
    title: "Jordan Blake accepted your friend request",
    href: "/u/jordan",
  },
  {
    id: "00000000-0000-4000-8000-000000000004",
    kind: "syncFailures",
    createdAt: "2026-12-13T09:15:00.000Z",
    readAt: null,
    actor: null,
    title: "Strava sync failed",
    href: "/dashboard/integrations",
    action: { type: "retrySync", provider: "strava" },
  },
  {
    id: "00000000-0000-4000-8000-000000000005",
    kind: "followRequests",
    createdAt: "2026-12-14T11:02:00.000Z",
    readAt: null,
    actor: {
      name: "Riley Chen",
      username: "riley",
      avatarUrl: "/api/files/00000000-0000-4000-8000-0000000000a5/view",
    },
    title: "Riley Chen sent you a friend request",
    href: "/dashboard/settings/social#friend-requests",
    action: {
      type: "friendRequest",
      userId: "user_riley",
      pending: true,
    },
  },
  {
    id: "00000000-0000-4000-8000-000000000006",
    kind: "reconnectNeeded",
    createdAt: "2026-12-12T18:22:00.000Z",
    readAt: null,
    actor: null,
    title: "Whoop needs to be reconnected",
    href: "/dashboard/integrations#whoop",
    action: {
      type: "reconnect",
      provider: "whoop",
      href: "/dashboard/integrations#whoop",
    },
  },
  {
    id: "00000000-0000-4000-8000-000000000007",
    kind: "importFinished",
    createdAt: "2026-12-11T08:05:00.000Z",
    readAt: "2026-12-11T08:40:00.000Z",
    actor: null,
    title: "Your Goodreads import finished",
    body: "Imported 12 books.",
    href: "/dashboard/books",
  },
];

export type NotificationFixtureResponse = {
  items: NotificationItem[];
};
