/**
 * Browser side of friends: the viewer's relationship with someone, and the
 * calls that change it. No server imports, so components can use it.
 */

/** How the viewer stands with another person. */
export type Relationship =
  /** The viewer's own profile. */
  | "self"
  | "friends"
  /** The viewer sent a friend request that is still pending. */
  | "requested"
  /** The other person sent the viewer a friend request that is pending. */
  | "incoming"
  | "none";

export type FriendAction = "add" | "cancel" | "accept" | "decline" | "unfriend";

const ENDPOINTS: Record<FriendAction, { url: string; method: string }> = {
  add: { url: "/api/social/friends", method: "POST" },
  unfriend: { url: "/api/social/friends", method: "DELETE" },
  cancel: { url: "/api/social/friend-requests/cancel", method: "POST" },
  accept: { url: "/api/social/friend-requests/accept", method: "POST" },
  decline: { url: "/api/social/friend-requests/decline", method: "POST" },
};

const FAILURES: Record<FriendAction, string> = {
  add: "Couldn't send the friend request",
  cancel: "Couldn't cancel the friend request",
  accept: "Couldn't accept the friend request",
  decline: "Couldn't decline the friend request",
  unfriend: "Couldn't remove this friend",
};

/** Runs one action for the signed-in person and returns the new relationship. */
export async function runFriendAction(
  action: FriendAction,
  userId: string
): Promise<Relationship> {
  const { url, method } = ENDPOINTS[action];
  const response = await fetch(url, {
    method,
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ userId }),
  });
  if (!response.ok) {
    const body = await response.json().catch(() => ({}));
    throw new Error(
      response.status < 500 && typeof body.error === "string"
        ? body.error
        : FAILURES[action]
    );
  }
  const body: { relationship: Relationship } = await response.json();
  return body.relationship;
}

/** Query keys that show friends or requests, refreshed after any action. */
export const FRIEND_QUERY_KEYS = [
  ["social", "friends"],
  ["social", "friend-requests"],
  ["people-search"],
  ["feed"],
  ["profile"],
  ["notifications"],
] as const;
