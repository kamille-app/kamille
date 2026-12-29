import type { BookImportSource } from "@/lib/reading/import-source";

export const EMAIL_NOTIFICATION_KINDS = [
  "follows",
  "likes",
  "comments",
  "syncFailures",
  "checkInReady",
] as const;

export const IN_APP_NOTIFICATION_KINDS = [
  "follows",
  "likes",
  "comments",
  "syncFailures",
  "followRequests",
  "reconnectNeeded",
  "importFinished",
  "checkInReady",
] as const;

export type EmailNotificationKind = (typeof EMAIL_NOTIFICATION_KINDS)[number];

export type InAppNotificationKind = (typeof IN_APP_NOTIFICATION_KINDS)[number];

/**
 * An admin removed a comment of the recipient's, hid a post of theirs, or let
 * them share it again. Not
 * among the kinds above because it cannot be turned off, and has no email.
 * `writeModerationNotification` writes it.
 */
export const MODERATION_KIND = "moderation";

/** Every kind the bell can show. */
export type BellNotificationKind =
  InAppNotificationKind | typeof MODERATION_KIND;

export type ModerationOutcome =
  "comment_removed" | "post_hidden" | "post_unhidden";

export type ImportSource = BookImportSource | "letterboxd";

export type ImportOutcome = "succeeded" | "failed";

export type NotificationEvent =
  | {
      kind: "likes";
      actorId: string;
      recipientId: string;
      activityId: string;
      updateKey?: never;
    }
  | {
      /** A like on a book or Movies & TV update in the Feed. */
      kind: "likes";
      actorId: string;
      recipientId: string;
      updateKey: string;
      activityId?: never;
    }
  | {
      kind: "comments";
      actorId: string;
      recipientId: string;
      activityId: string;
      updateKey?: never;
      commentBody: string;
      commentId?: string;
    }
  | {
      /** A comment on a book or Movies & TV update in the Feed. */
      kind: "comments";
      actorId: string;
      recipientId: string;
      updateKey: string;
      activityId?: never;
      commentBody: string;
      commentId?: string;
    }
  | {
      /**
       * The actor accepted the recipient's friend request. Stored as
       * `follows`, the kind's name from before friends; rows written before
       * friends carry no `friend` code in their data.
       */
      kind: "follows";
      actorId: string;
      recipientId: string;
    }
  | {
      kind: "syncFailures";
      recipientId: string;
      providerName: string;
      provider?: string;
    }
  | {
      /**
       * The actor sent the recipient a friend request. `email` is false when
       * this pair's request already changed in the last day, so the request
       * shows in the app but is not emailed again.
       */
      kind: "followRequests";
      actorId: string;
      recipientId: string;
      followRequestId: string;
      email: boolean;
    }
  | {
      kind: "reconnectNeeded";
      recipientId: string;
      provider: string;
    }
  | {
      kind: "importFinished";
      recipientId: string;
      importId: string;
      source: ImportSource;
      outcome: ImportOutcome;
    }
  | {
      /**
       * A weekly nutrition check-in is waiting for a decision. Sent once per
       * scheduled week by the hourly check-in job.
       */
      kind: "checkInReady";
      recipientId: string;
      checkInId: string;
    };

const PROVIDER_SLUG = /^[a-z0-9][a-z0-9_-]{0,39}$/;

export function isEmailNotificationKind(
  kind: string
): kind is EmailNotificationKind {
  return (EMAIL_NOTIFICATION_KINDS as readonly string[]).includes(kind);
}

export function actorIdOf(event: NotificationEvent): string | null {
  if (
    event.kind === "syncFailures" ||
    event.kind === "reconnectNeeded" ||
    event.kind === "importFinished" ||
    event.kind === "checkInReady"
  ) {
    return null;
  }
  return event.actorId;
}

export function providerSlugOf(event: NotificationEvent): string | null {
  if (event.kind === "reconnectNeeded") {
    return PROVIDER_SLUG.test(event.provider) ? event.provider : null;
  }
  if (event.kind !== "syncFailures") {
    return null;
  }
  if (event.provider && PROVIDER_SLUG.test(event.provider)) {
    return event.provider;
  }
  const derived = event.providerName.trim().toLowerCase();
  return PROVIDER_SLUG.test(derived) ? derived : null;
}

/** Data code on a `follows` row written since friends: a request accepted. */
export const FRIEND_ACCEPTED = "accepted";

export function followRequestDedupeKey(actorId: string): string {
  return `request:${actorId}`;
}

export function reconnectDedupeKey(provider: string): string {
  return `reconnect:${provider}`;
}

/**
 * One bell row per check-in. When an undecided check-in moves to a new week,
 * the job announces it again and this row is refreshed and unread again.
 */
export function checkInDedupeKey(checkInId: string): string {
  return `check-in:${checkInId}`;
}

export type NotificationPayload = Record<string, string>;

/** Where a like or comment points: a workout, or a Feed update. */
function reactionTarget(
  event: { activityId: string; updateKey?: never } | { updateKey: string }
): NotificationPayload {
  return "activityId" in event && event.activityId !== undefined
    ? { activityId: event.activityId }
    : { updateKey: (event as { updateKey: string }).updateKey };
}

export function notificationPayload(
  event: NotificationEvent
): NotificationPayload | null {
  if (event.kind === "likes") {
    return reactionTarget(event);
  }
  if (event.kind === "comments") {
    const data = reactionTarget(event);
    if (event.commentId) {
      data.commentId = event.commentId;
    }
    return data;
  }
  if (event.kind === "follows") {
    return { friend: FRIEND_ACCEPTED };
  }
  if (event.kind === "syncFailures") {
    const provider = providerSlugOf(event);
    return provider ? { provider } : null;
  }
  if (event.kind === "followRequests") {
    return { followRequestId: event.followRequestId };
  }
  if (event.kind === "reconnectNeeded") {
    const provider = providerSlugOf(event);
    return provider ? { provider } : null;
  }
  if (event.kind === "checkInReady") {
    return { checkInId: event.checkInId };
  }
  return {
    importId: event.importId,
    source: event.source,
    outcome: event.outcome,
  };
}

/**
 * One row per recipient for a repeated event.
 * Likes: the same person on the same activity or Feed update.
 * Comments: one comment id (a missing id is not deduped).
 * Friend request accepted (`follows`): the same actor, so unfriending and
 *   becoming friends again does not pile up.
 * Sync failures: one provider.
 * Friend requests (`followRequests`): the same actor.
 * Reconnect: one provider.
 * Imports: one import.
 * Check-ins: one check-in, refreshed when it is announced for a new week.
 */
export function notificationDedupeKey(event: NotificationEvent): string | null {
  if (event.kind === "likes") {
    return event.updateKey
      ? `like-update:${event.updateKey}:${event.actorId}`
      : `like:${event.activityId}:${event.actorId}`;
  }
  if (event.kind === "comments") {
    return event.commentId ? `comment:${event.commentId}` : null;
  }
  if (event.kind === "follows") {
    return `follow:${event.actorId}`;
  }
  if (event.kind === "syncFailures") {
    const provider = providerSlugOf(event);
    return provider ? `sync:${provider}` : null;
  }
  if (event.kind === "followRequests") {
    return followRequestDedupeKey(event.actorId);
  }
  if (event.kind === "reconnectNeeded") {
    const provider = providerSlugOf(event);
    return provider ? reconnectDedupeKey(provider) : null;
  }
  if (event.kind === "checkInReady") {
    return checkInDedupeKey(event.checkInId);
  }
  return `import:${event.source}:${event.importId}`;
}
