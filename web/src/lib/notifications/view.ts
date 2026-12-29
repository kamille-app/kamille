import type { BellNotificationKind } from "./events";

export type NotificationActor = {
  name: string;
  username: string | null;
  avatarUrl: string | null;
};

/**
 * Providers with `POST /api/integrations/${provider}/sync` (no body).
 * The UI uses `provider` as that path segment. Hevy, Strava, Whoop, Spotify,
 * Todoist, Hardcover, GitHub, and Google Calendar each have this route.
 */
export const MANUAL_SYNC_PROVIDERS = [
  "hevy",
  "strava",
  "whoop",
  "spotify",
  "todoist",
  "hardcover",
  "github",
  "google-calendar",
] as const;

export type ManualSyncProvider = (typeof MANUAL_SYNC_PROVIDERS)[number];

export function isManualSyncProvider(
  provider: string
): provider is ManualSyncProvider {
  return (MANUAL_SYNC_PROVIDERS as readonly string[]).includes(provider);
}

/** Row on the integrations page for this provider. */
export function reconnectHref(provider: string): string {
  return `/dashboard/integrations#${provider}`;
}

/**
 * Optional buttons on a row. Omitted when the row has none.
 *
 * `friendRequest`: Accept is `POST /api/social/friend-requests/accept` and
 * Decline is `POST /api/social/friend-requests/decline`. Both bodies are
 * `{ userId }`, the id of the person who sent the request. Neither route
 * takes the request uuid. `pending` is read from `follow_requests.status`
 * when the list is built. It is not stored on the notification. Hide the
 * buttons when it is false (accepted, declined, or cancelled, including from
 * the social settings page).
 *
 * `retrySync`: `POST /api/integrations/${provider}/sync` with no body.
 * Only a provider in `MANUAL_SYNC_PROVIDERS` gets this action.
 *
 * `reconnect`: open `href`. That hash is the provider row on
 * `/dashboard/integrations` (`id` is the provider slug).
 */
export type NotificationAction =
  | {
      type: "friendRequest";
      userId: string;
      pending: boolean;
    }
  | {
      type: "retrySync";
      provider: ManualSyncProvider;
    }
  | {
      type: "reconnect";
      provider: string;
      href: string;
    };

/**
 * One notification as the bell renders it. `href` is null when the subject
 * is gone and there is nothing to open. Items whose subject is gone are
 * omitted instead (see `listNotifications`).
 */
export type NotificationItem = {
  id: string;
  kind: BellNotificationKind;
  createdAt: string;
  readAt: string | null;
  actor: NotificationActor | null;
  title: string;
  body?: string;
  href: string | null;
  action?: NotificationAction;
};

export type NotificationListResponse = {
  items: NotificationItem[];
  nextCursor: string | null;
  unreadCount: number;
};

export type UnreadCountResponse = {
  unreadCount: number;
};

export type MarkReadResponse = {
  unreadCount: number;
};
